use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;

use crate::chapter::{
    archive_image_bytes, archive_image_entries, extract_images_in_one_pass, image_entries_in_dir,
    is_rar_archive, natural_compare,
};
use crate::{PagePixels, PagePixelsRequest, RenderPageTilePayload, RenderedPage, TilePixels};

const PAGE_SOURCE_CACHE_CAP: usize = 2;
// Tiles are small (<=2048x2048 decoded); the cap counts tile entries.
const PAGE_BYTES_CACHE_CAP: usize = 16;
/// Maximum tile height in pixels. Safe on 8192-limited GPUs
/// (2048x2048x4 = 16MB decoded per tile max).

#[derive(Clone)]
pub(crate) enum PageSource {
    Folder(Arc<Vec<PathBuf>>),
    Archive {
        source_path: PathBuf,
        pages: Arc<Vec<String>>,
    },
    /// Rar/cbr chapter extracted once into a session dir (see below).
    /// Reads and dimension probes serve from disk; no per-request unrar
    /// scan. Zip/cbz keep the `Archive` variant (cheap header probes).
    RarSession {
        files: Arc<Vec<PathBuf>>,
    },
}

/// A page source with the path it was read from. The chapter id alone does not
/// say which files are meant: the library folder can change, a chapter can be
/// renamed, and an imported database numbers its chapters its own way. A
/// request that worked out its path before such a change may still store what
/// it read after the caches were cleared.
struct CachedSource {
    path: String,
    source: PageSource,
}

#[derive(Clone)]
struct CachedPageBytes {
    bytes: Arc<Vec<u8>>,
    mime: &'static str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub page_source_loads: usize,
    pub page_bytes_loads: usize,
    pub page_source_cache_hits: usize,
    pub page_bytes_cache_hits: usize,
    /// Page lists read from the chapter's source (archive or folder).
    pub page_list_loads: usize,
    /// Page lists served from the database instead.
    pub page_list_cache_hits: usize,
}

#[derive(Default)]
pub(crate) struct PageCache {
    state: Mutex<PageCacheState>,
    rar_session_base: PathBuf,
    /// Pages being decoded right now, so overlapping requests share one
    /// decode (see `page_work`).
    inflight: Mutex<HashMap<(i64, usize), PageWorkSlot>>,
    /// Chapters the reader has open, once it has said so (`None` until then).
    /// Tile work for any other chapter is dropped (see `is_chapter_open`).
    open_chapters: Mutex<Option<std::collections::HashSet<i64>>>,
    /// Chapters being extracted into a session dir right now, so a chapter
    /// is only ever extracted by one request (see `ensure_rar_session`).
    session_setup: Mutex<HashMap<i64, Arc<Mutex<()>>>>,
}

/// One page's raw bytes and the tile plan derived from them, shared by every
/// tile request that overlaps in time.
struct PageWork {
    bytes: Vec<u8>,
    mime: &'static str,
    plan: PagePlan,
}

type PageWorkSlot = Arc<Mutex<Option<Arc<PageWork>>>>;

/// One extracted rar/cbr chapter: `entries` (archive names, list order)
/// and `files` (extracted paths) are parallel. Served from disk until the
/// page source is evicted or the reader closes.
#[derive(Clone)]
pub(crate) struct RarSession {
    /// The archive the pages came from (see [`CachedSource`]).
    source_path: String,
    dir: PathBuf,
    pub(crate) entries: Arc<Vec<String>>,
    pub(crate) files: Arc<Vec<PathBuf>>,
}

#[derive(Default)]
struct PageCacheState {
    sources: HashMap<i64, CachedSource>,
    source_order: VecDeque<i64>,
    bytes: HashMap<(i64, usize, usize), CachedPageBytes>,
    bytes_order: VecDeque<(i64, usize, usize)>,
    /// Live rar sessions by chapter. Bounded by the page-source LRU
    /// below: a session dies with its source (plus reader-close evict
    /// and the startup sweep in `ComicRdCore::open`).
    rar_sessions: HashMap<i64, std::sync::Arc<RarSession>>,
    pub(crate) stats: CacheStats,
}

impl PageCacheState {
    fn touch_source(&mut self, chapter_id: i64) {
        self.source_order.retain(|key| *key != chapter_id);
        self.source_order.push_back(chapter_id);
    }

    fn touch_bytes(&mut self, key: (i64, usize, usize)) {
        self.bytes_order.retain(|existing| *existing != key);
        self.bytes_order.push_back(key);
    }

    /// The source of a chapter, if it was read from `path`.
    fn cached_source(&mut self, chapter_id: i64, path: &str) -> Option<PageSource> {
        let cached = self.sources.get(&chapter_id)?;
        if cached.path != path {
            return None;
        }
        let source = cached.source.clone();
        self.stats.page_source_cache_hits += 1;
        self.touch_source(chapter_id);
        Some(source)
    }

    fn remember_source(&mut self, chapter_id: i64, source: CachedSource) -> Vec<(i64, PathBuf)> {
        self.sources.insert(chapter_id, source);
        self.touch_source(chapter_id);
        let mut evicted_sessions = Vec::new();
        while self.source_order.len() > PAGE_SOURCE_CACHE_CAP {
            let Some(old_key) = self.source_order.pop_front() else {
                break;
            };
            self.sources.remove(&old_key);
            // Sessions follow their source through the same LRU: at most
            // PAGE_SOURCE_CACHE_CAP live session dirs. The caller deletes
            // the dirs after dropping this lock (no IO under the mutex).
            if let Some(session) = self.rar_sessions.remove(&old_key) {
                evicted_sessions.push((old_key, session.dir.clone()));
            }
        }
        evicted_sessions
    }

    fn remember_bytes(&mut self, key: (i64, usize, usize), bytes: CachedPageBytes) {
        self.bytes.insert(key, bytes);
        self.touch_bytes(key);
        while self.bytes_order.len() > PAGE_BYTES_CACHE_CAP {
            let Some(old_key) = self.bytes_order.pop_front() else {
                break;
            };
            self.bytes.remove(&old_key);
        }
    }
}

impl PageCache {
    pub(crate) fn with_rar_session_base(base: PathBuf) -> Self {
        Self {
            state: Mutex::new(PageCacheState::default()),
            rar_session_base: base,
            inflight: Mutex::new(HashMap::new()),
            open_chapters: Mutex::new(None),
            session_setup: Mutex::new(HashMap::new()),
        }
    }

    /// The extracted session of a chapter, if it has one.
    fn live_session(&self, chapter_id: i64) -> Result<Option<Arc<RarSession>>, String> {
        Ok(self.lock_state()?.rar_sessions.get(&chapter_id).cloned())
    }

    /// The lock that keeps extracting a chapter and removing its extracted
    /// pages apart, and the extraction itself to one request.
    fn session_setup(&self, chapter_id: i64) -> Result<Arc<Mutex<()>>, String> {
        let mut setups = self
            .session_setup
            .lock()
            .map_err(|_| "session setup lock poisoned".to_string())?;
        Ok(Arc::clone(setups.entry(chapter_id).or_default()))
    }

    /// Forgets a chapter's setup lock once nobody else is using it.
    fn release_session_setup(&self, chapter_id: i64, setup: &Arc<Mutex<()>>) {
        if let Ok(mut setups) = self.session_setup.lock() {
            // Only the table and the caller hold it: nobody is waiting.
            if Arc::strong_count(setup) <= 2 {
                setups.remove(&chapter_id);
            }
        }
    }

    /// Deletes the extracted pages of a session that was just dropped from
    /// the cache, unless the chapter has a session again by now.
    ///
    /// The session leaves the cache under the cache lock but its dir is
    /// deleted afterwards (no IO under that lock), and a chapter trimmed from
    /// the reader's strip may be chained back in right then. This waits for
    /// such an extraction instead of deleting under it, and leaves the fresh
    /// pages alone: the extraction cleared the dir before it wrote them.
    fn remove_session_dir(&self, chapter_id: i64, dir: &Path) {
        let Ok(setup) = self.session_setup(chapter_id) else {
            return;
        };
        if let Ok(_removing) = setup.lock() {
            if matches!(self.live_session(chapter_id), Ok(None)) {
                let _ = fs::remove_dir_all(dir);
            }
        }
        self.release_session_setup(chapter_id, &setup);
    }

    /// Replaces the set of chapters the reader has open.
    pub(crate) fn set_open_chapters(&self, chapter_ids: &[i64]) {
        if let Ok(mut open) = self.open_chapters.lock() {
            *open = Some(chapter_ids.iter().copied().collect());
        }
    }

    /// Whether tile work for [chapter_id] is still wanted.
    ///
    /// A fast scroll through the strip queues a render for every tile it
    /// passes, and the bridge runs them one after another on a fixed pool. On
    /// a dozen chapters that was ~600 renders and ~5.5 s of work still running
    /// after the reader closed, which every later call (the comic page's
    /// chapter list, the progress save) had to wait behind. Work for a chapter
    /// the reader no longer has open returns straight away instead.
    pub(crate) fn is_chapter_open(&self, chapter_id: i64) -> bool {
        match self.open_chapters.lock() {
            Ok(open) => open.as_ref().is_none_or(|ids| ids.contains(&chapter_id)),
            Err(_) => true,
        }
    }

    /// The decoded work for one page, shared between requests in flight.
    ///
    /// Several tile widgets (and a prefetch racing them) ask for different
    /// tiles of one tall page within milliseconds; each used to decode the
    /// whole page on its own. The first request here decodes, the others
    /// wait and reuse the result. Nothing is kept afterwards: the last
    /// request out frees the decoded page, and the finished tiles live in
    /// the bounded byte cache.
    fn page_work(
        &self,
        key: (i64, usize),
        load: impl FnOnce() -> Result<PageWork, String>,
    ) -> Result<Arc<PageWork>, String> {
        let slot = {
            let mut inflight = self
                .inflight
                .lock()
                .map_err(|_| "page work lock poisoned".to_string())?;
            Arc::clone(inflight.entry(key).or_default())
        };
        let result = {
            let mut shared = slot
                .lock()
                .map_err(|_| "page work lock poisoned".to_string())?;
            match shared.as_ref() {
                Some(work) => Ok(Arc::clone(work)),
                None => load().map(|work| {
                    let work = Arc::new(work);
                    *shared = Some(Arc::clone(&work));
                    work
                }),
            }
        };
        if let Ok(mut inflight) = self.inflight.lock() {
            // Only the table and this call hold the slot: nobody is waiting.
            if Arc::strong_count(&slot) <= 2 {
                inflight.remove(&key);
            }
        }
        result
    }

    fn lock_state(&self) -> Result<MutexGuard<'_, PageCacheState>, String> {
        self.state
            .lock()
            .map_err(|_| "page cache lock poisoned".to_string())
    }

    pub(crate) fn stats(&self) -> CacheStats {
        self.state
            .lock()
            .map(|state| state.stats)
            .unwrap_or_default()
    }

    /// Counts one page listing: served from the database, or read from the
    /// chapter's source.
    pub(crate) fn count_page_list(&self, from_database: bool) {
        if let Ok(mut state) = self.state.lock() {
            if from_database {
                state.stats.page_list_cache_hits += 1;
            } else {
                state.stats.page_list_loads += 1;
            }
        }
    }

    /// Drop cached raw bytes for all pages except `keep_pages`.
    /// The key is (chapter, page, tile); every tile of an evicted page goes.
    /// An empty keep list also drops the page source and its rar session
    /// dir (reader close/switch path).
    pub(crate) fn evict_except(&self, chapter_id: i64, keep_pages: &[usize]) {
        let session_dir = if let Ok(mut state) = self.state.lock() {
            let keys_to_remove: Vec<(i64, usize, usize)> = state
                .bytes
                .keys()
                .filter(|(cid, idx, _)| *cid == chapter_id && !keep_pages.contains(idx))
                .copied()
                .collect();
            for key in keys_to_remove {
                state.bytes.remove(&key);
                state.bytes_order.retain(|k| *k != key);
            }
            if keep_pages.is_empty() {
                state.sources.remove(&chapter_id);
                state.source_order.retain(|key| *key != chapter_id);
                state
                    .rar_sessions
                    .remove(&chapter_id)
                    .map(|session| session.dir.clone())
            } else {
                None
            }
        } else {
            None
        };
        if let Some(dir) = session_dir {
            self.remove_session_dir(chapter_id, &dir);
        }
    }

    /// Forgets every source, tile and extracted session: the chapter ids they
    /// are kept under mean other files from now on.
    pub(crate) fn clear(&self) {
        let sessions = if let Ok(mut state) = self.state.lock() {
            state.sources.clear();
            state.source_order.clear();
            state.bytes.clear();
            state.bytes_order.clear();
            std::mem::take(&mut state.rar_sessions)
        } else {
            HashMap::new()
        };
        for (chapter_id, session) in sessions {
            self.remove_session_dir(chapter_id, &session.dir);
        }
    }
}

pub(crate) fn mime_for_path(path: &Path) -> &'static str {
    let Some(ext) = path.extension().and_then(|v| v.to_str()) else {
        return "application/octet-stream";
    };
    if ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg") {
        "image/jpeg"
    } else if ext.eq_ignore_ascii_case("png") {
        "image/png"
    } else if ext.eq_ignore_ascii_case("webp") {
        "image/webp"
    } else if ext.eq_ignore_ascii_case("gif") {
        "image/gif"
    } else if ext.eq_ignore_ascii_case("bmp") {
        "image/bmp"
    } else if ext.eq_ignore_ascii_case("avif") {
        "image/avif"
    } else {
        "application/octet-stream"
    }
}

/// Disk file name for one extracted session entry. The index prefix keeps
/// entries unique (archives may repeat bare names across folders) and
/// preserves list order under natural sort; the original extension is kept
/// so mime probing agrees with the archive entry.
fn session_file_name(index: usize, entry: &str) -> String {
    // Split by hand: entries are archive names, not paths of this system, and
    // on Windows `Path` would drop a leading "a:" as a drive.
    let base = entry.rsplit(['/', '\\']).next().unwrap_or("");
    let base = if base.is_empty() {
        "page".to_string()
    } else {
        base.replace(
            ['/', '\\', ':', '*', '?', '"', '<', '>', '|'],
            "_",
        )
    };
    format!("{index:05}-{base}")
}

/// Extract every entry into `dir`, returning paths in entry order.
/// A failed entry removes the half-written dir so retries start clean.
/// `extract_one` is a parameter (not hardcoded to unrar) so the lifecycle
/// is unit-testable with a fake extractor; production passes
/// `archive_image_bytes`.
fn extract_rar_session(
    entries: &[String],
    extract_one: impl Fn(&str) -> Result<Vec<u8>, String>,
    dir: &Path,
) -> Result<Vec<PathBuf>, String> {
    if let Err(e) = fs::create_dir_all(dir) {
        return Err(format!("failed creating rar session dir: {e}"));
    }
    let mut files = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let bytes = extract_one(entry).map_err(|e| {
            let _ = fs::remove_dir_all(dir);
            e
        })?;
        let path = dir.join(session_file_name(index, entry));
        if let Err(e) = fs::write(&path, &bytes) {
            let _ = fs::remove_dir_all(dir);
            return Err(format!("failed writing rar session file: {e}"));
        }
        files.push(path);
    }
    Ok(files)
}

/// Extracts a 7z/cb7 or tar/cbt chapter into `dir` in one pass (solid 7z
/// blocks and tar only read front to back), then renames the files into
/// page order. Returns the natural-sorted entry names and their files; a
/// failure removes the half-written dir so retries start clean.
fn extract_session_in_one_pass(
    source_path: &Path,
    dir: &Path,
) -> Result<(Vec<String>, Vec<PathBuf>), String> {
    if let Err(e) = fs::create_dir_all(dir) {
        return Err(format!("failed creating session dir: {e}"));
    }
    let result = (|| {
        let mut written = extract_images_in_one_pass(source_path, dir)?;
        written.sort_by(|a, b| natural_compare(&a.0, &b.0));
        let mut entries = Vec::with_capacity(written.len());
        let mut files = Vec::with_capacity(written.len());
        for (index, (name, temp)) in written.into_iter().enumerate() {
            let path = dir.join(session_file_name(index, &name));
            fs::rename(&temp, &path).map_err(|e| format!("failed naming session file: {e}"))?;
            entries.push(name);
            files.push(path);
        }
        Ok((entries, files))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(dir);
    }
    result
}

/// Session for one rar/cbr, 7z/cb7 or tar/cbt chapter, extracted once and
/// served from disk.
/// Slow work (listing, decompress, file writes) runs outside the cache lock,
/// which only guards the map check/insert; a lock of the chapter's own keeps
/// the extraction to one request. Never call under the DB mutex.
pub(crate) fn ensure_rar_session(
    cache: &PageCache,
    chapter_id: i64,
    source_path: &str,
) -> Result<Arc<RarSession>, String> {
    let is_ours = |session: &Arc<RarSession>| session.source_path == source_path;
    if let Some(session) = cache.live_session(chapter_id)?.filter(is_ours) {
        return Ok(session);
    }
    // One extraction per chapter at a time. Requests for two pages of a
    // chapter without a session (its page list came from the database, or
    // the LRU dropped its session) used to extract side by side into the same
    // dir, and the one that finished second deleted it, the first one's
    // files included.
    let setup = cache.session_setup(chapter_id)?;
    let session = match setup.lock() {
        Ok(_extracting) => match cache.live_session(chapter_id) {
            // Whoever held the lock before us left the session behind.
            Ok(Some(session)) if is_ours(&session) => Ok(session),
            Ok(_) => extract_session(cache, chapter_id, source_path),
            Err(error) => Err(error),
        },
        Err(_) => Err("session setup lock poisoned".to_string()),
    };
    cache.release_session_setup(chapter_id, &setup);
    session
}

/// Extracts a chapter into its session dir and registers the session. Only
/// called with the chapter's setup lock held (see `ensure_rar_session`).
fn extract_session(
    cache: &PageCache,
    chapter_id: i64,
    source_path: &str,
) -> Result<Arc<RarSession>, String> {
    let base = cache.rar_session_base.clone();
    let _ = fs::create_dir_all(&base);
    let dir = base.join(format!("chapter-{chapter_id}"));
    // Stale leftovers (crash between extract and evict, or an evicted
    // session re-opened) must not mix with fresh files.
    let _ = fs::remove_dir_all(&dir);
    let (entries, files) = if is_rar_archive(Path::new(source_path)) {
        let entries = archive_image_entries(Path::new(source_path))?;
        let files = extract_rar_session(
            &entries,
            |name| archive_image_bytes(Path::new(source_path), name),
            &dir,
        )?;
        (entries, files)
    } else {
        extract_session_in_one_pass(Path::new(source_path), &dir)?
    };
    let session = Arc::new(RarSession {
        source_path: source_path.to_string(),
        dir,
        entries: Arc::new(entries),
        files: Arc::new(files),
    });
    cache
        .lock_state()?
        .rar_sessions
        .insert(chapter_id, Arc::clone(&session));
    Ok(session)
}

fn compute_page_source(
    cache: &PageCache,
    chapter_id: i64,
    source_path: &str,
    source_type: &str,
) -> Result<PageSource, String> {
    match source_type {
        "folder" => Ok(PageSource::Folder(Arc::new(image_entries_in_dir(
            Path::new(source_path),
        )))),
        "zip" | "cbz" => Ok(PageSource::Archive {
            source_path: PathBuf::from(source_path),
            pages: Arc::new(archive_image_entries(Path::new(source_path))?),
        }),
        // Rar/cbr cannot probe headers without full extraction, so the
        // first access extracts once into a session dir; reads and
        // dimension probes serve from disk afterwards.
        "cbr" | "rar" | "cb7" | "7z" | "cbt" | "tar" => {
            let session = ensure_rar_session(cache, chapter_id, source_path)?;
            Ok(PageSource::RarSession {
                files: Arc::clone(&session.files),
            })
        }
        other => Err(format!("unsupported source type: {other}")),
    }
}

/// Resolve a page source without holding the DB mutex: the caller reads
/// `(source_path, source_type)` under a short scoped lock first. Archive
/// listing and directory walks must never run under the DB lock.
fn get_or_load_page_source(
    cache: &PageCache,
    chapter_id: i64,
    source_path: &str,
    source_type: &str,
) -> Result<PageSource, String> {
    {
        let mut state = cache.lock_state()?;
        if let Some(source) = state.cached_source(chapter_id, source_path) {
            return Ok(source);
        }
    }
    let source = compute_page_source(cache, chapter_id, source_path, source_type)?;
    let mut state = cache.lock_state()?;
    if let Some(source) = state.cached_source(chapter_id, source_path) {
        return Ok(source);
    }
    state.stats.page_source_loads += 1;
    let evicted_sessions = state.remember_source(
        chapter_id,
        CachedSource {
            path: source_path.to_string(),
            source: source.clone(),
        },
    );
    drop(state);
    // Session dirs die outside the cache lock (plain IO, best effort).
    for (evicted, dir) in evicted_sessions {
        cache.remove_session_dir(evicted, &dir);
    }
    Ok(source)
}

pub(crate) fn read_page_bytes(
    source: &PageSource,
    page_index: usize,
) -> Result<(Vec<u8>, &'static str), String> {
    match source {
        PageSource::Folder(pages) | PageSource::RarSession { files: pages } => {
            let page_path = pages
                .get(page_index)
                .ok_or_else(|| "page index out of range".to_string())?;
            let bytes =
                fs::read(page_path).map_err(|e| format!("failed reading image file: {e}"))?;
            Ok((bytes, mime_for_path(page_path)))
        }
        PageSource::Archive { source_path, pages } => {
            let name = pages
                .get(page_index)
                .ok_or_else(|| "page index out of range".to_string())?;
            let mime = mime_for_path(Path::new(name));
            let bytes = archive_image_bytes(source_path, name)?;
            Ok((bytes, mime))
        }
    }
}

pub(crate) fn page_dimensions_from_bytes(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// Width cap for reader page variants, in pixels.
///
/// Width is what maps to screen pixels in the vertical reader, so it alone
/// decides on-screen sharpness. A long-side cap would crush tall webtoon
/// strips (e.g. 1600x20000, whose width already fits the display) into
/// unreadable slivers, so height is deliberately left untouched.
/// Display targets are 1000px (portrait) / 1500px (landscape) wide at up to
/// 1.5x zoom; 2048px keeps full sharpness there while cutting width
/// monsters (3000px+) down to a fraction of the decoded GPU texture size
/// (decoded RGBA costs width x height x 4 bytes per page).
const MAX_VARIANT_WIDTH: u32 = 2048;
const VARIANT_JPEG_QUALITY: u8 = 92;
const TILE_MAX_HEIGHT: u32 = 2048;

/// Tile layout for a page: (fitted width, fitted tile heights top-to-bottom).
///
/// Sole source of truth for tiling; the layout is shipped to Flutter in
/// `PageInfo.tile_heights` so Dart never recomputes splits (Rust uses `f32`
/// rounding that Dart `double` math could disagree on by a row).
/// GIFs and zero-size inputs always yield a single tile.
pub(crate) fn tile_layout_for_dimensions(
    width: u32,
    height: u32,
    is_gif: bool,
) -> (u32, Vec<u32>) {
    let fitted_width = width.min(MAX_VARIANT_WIDTH);
    let fitted_height = if width > MAX_VARIANT_WIDTH {
        let scale = MAX_VARIANT_WIDTH as f32 / width as f32;
        ((height as f32 * scale).round() as u32).max(1)
    } else {
        height
    };
    if is_gif || fitted_height == 0 {
        return (fitted_width, vec![fitted_height]);
    }
    let mut tiles = Vec::new();
    let mut remaining = fitted_height;
    while remaining > 0 {
        let tile = remaining.min(TILE_MAX_HEIGHT);
        tiles.push(tile);
        remaining -= tile;
    }
    (fitted_width, tiles)
}

/// Width-fit; None when already within cap (caller passes bytes through).
fn resize_to_width(img: &image::DynamicImage) -> Option<image::DynamicImage> {
    let (width, height) = (img.width(), img.height());
    if width <= MAX_VARIANT_WIDTH || width == 0 {
        return None;
    }
    let scale = MAX_VARIANT_WIDTH as f32 / width as f32;
    let new_height = ((height as f32 * scale).round() as u32).max(1);
    // SIMD fast path; exotic pixel types fall back to the image crate.
    if let Some(resized) = fir_resize(img, MAX_VARIANT_WIDTH, new_height) {
        return Some(resized);
    }
    Some(img.resize(MAX_VARIANT_WIDTH, new_height, FilterType::CatmullRom))
}

/// SIMD downscale via fast_image_resize (CatmullRom, same kernel family as
/// before; `use_alpha` keeps straight-alpha correctness for RGBA PNGs).
/// Shared by the reader width-fit and cover thumbnails.
/// Returns None for non-8-bit pixel types (caller falls back) or on any
/// internal error (dimensions are pre-validated, so errors are unreachable
/// in practice but must never panic the reader).
pub(crate) fn fir_resize(
    img: &image::DynamicImage,
    new_width: u32,
    new_height: u32,
) -> Option<image::DynamicImage> {
    use fast_image_resize::images::Image as FirImage;
    use fast_image_resize::{
        FilterType as FirFilter, PixelType, ResizeAlg, ResizeOptions, Resizer,
    };
    // 8-bit only; 16-bit sources keep the image-crate fallback below.
    // (`img` serves as the source view directly: zero-copy, no alignment
    // pitfalls from borrowed slices.)
    let pixel_type = match img.color() {
        image::ColorType::L8 => PixelType::U8,
        image::ColorType::La8 => PixelType::U8x2,
        image::ColorType::Rgb8 => PixelType::U8x3,
        image::ColorType::Rgba8 => PixelType::U8x4,
        _ => return None,
    };
    let mut dst = FirImage::new(new_width, new_height, pixel_type);
    let mut resizer = Resizer::new();
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FirFilter::CatmullRom))
        .use_alpha(true);
    resizer.resize(img, &mut dst, &options).ok()?;
    let buffer = dst.buffer().to_vec();
    match pixel_type {
        PixelType::U8 => image::ImageBuffer::from_raw(new_width, new_height, buffer)
            .map(image::DynamicImage::ImageLuma8),
        PixelType::U8x2 => image::ImageBuffer::from_raw(new_width, new_height, buffer)
            .map(image::DynamicImage::ImageLumaA8),
        PixelType::U8x3 => image::ImageBuffer::from_raw(new_width, new_height, buffer)
            .map(image::DynamicImage::ImageRgb8),
        _ => image::ImageBuffer::from_raw(new_width, new_height, buffer)
            .map(image::DynamicImage::ImageRgba8),
    }
}

/// Encode with the variant rule shared by whole-page and tile paths:
/// lossless PNG for PNG inputs, JPEG q92 otherwise.
fn encode_variant_image(
    img: &image::DynamicImage,
    mime: &'static str,
) -> Option<(Vec<u8>, &'static str)> {
    if mime == "image/png" {
        let mut output = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut output);
        img.write_with_encoder(encoder).ok()?;
        return Some((output, "image/png"));
    }
    let rgb = img.to_rgb8();
    let mut output = Vec::new();
    JpegEncoder::new_with_quality(&mut output, VARIANT_JPEG_QUALITY)
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            image::ColorType::Rgb8.into(),
        )
        .ok()?;
    Some((output, "image/jpeg"))
}

/// Downscale an over-wide page to the variant cap, returning
/// (bytes, mime, width, height).
///
/// Cost/quality balance: CatmullRom resampling (sharper than Triangle, far
/// cheaper than Lanczos3) and lossless PNG output for PNG inputs so line
/// art and text gain no encoding artifacts beyond the resolution change.
/// Other formats are re-encoded as JPEG q92. Images that already fit and
/// GIFs (animation) are returned untouched.
/// Decoded page with width-fit applied at most once. Decoded once per
/// page-miss no matter how many tiles are served from it.
struct DecodedPage {
    /// Pixels after width-fit (original pixels when already fitting).
    image: image::DynamicImage,
    /// Whether the width cap was applied.
    resized: bool,
}

/// Decode + width-fit in one step. `Err` for GIFs (animation) and
/// undecodable bytes; callers pass those through untouched.
fn decode_and_fit(bytes: &[u8], mime: &'static str) -> Result<DecodedPage, ()> {
    if mime == "image/gif" {
        return Err(());
    }
    let img = image::load_from_memory(bytes).map_err(|_| ())?;
    match resize_to_width(&img) {
        Some(resized) => Ok(DecodedPage {
            image: resized,
            resized: true,
        }),
        None => Ok(DecodedPage {
            image: img,
            resized: false,
        }),
    }
}

/// Cache-hit-or-insert for a single tile: concurrent duplicate work
/// collapses into a hit instead of double-counting a load.
fn remember_tile_bytes(
    cache: &PageCache,
    key: (i64, usize, usize),
    bytes: Vec<u8>,
    mime: &'static str,
) -> Result<(Arc<Vec<u8>>, &'static str), String> {
    let shared = Arc::new(bytes);
    let mut state = cache.lock_state()?;
    if let Some(cached) = state.bytes.get(&key) {
        let result = (Arc::clone(&cached.bytes), cached.mime);
        state.stats.page_bytes_cache_hits += 1;
        state.touch_bytes(key);
        return Ok(result);
    }
    state.stats.page_bytes_loads += 1;
    state.remember_bytes(
        key,
        CachedPageBytes {
            bytes: Arc::clone(&shared),
            mime,
        },
    );
    Ok((shared, mime))
}

/// Tile work plan for one page, shared by the single render and the
/// batched prefetch so both agree on layout and output bytes.
enum PageBody {
    /// Serve the original file bytes untouched: fits without resize or
    /// tiling (fast header path), GIF animation, or undecodable file.
    /// No full decode is performed (or needed).
    Raw,
    /// One decoded image to crop/encode tiles from.
    Decoded(image::DynamicImage),
}

struct PagePlan {
    body: PageBody,
    /// Fitted width + tile heights (from headers for the Raw fast path,
    /// from pixels for Decoded; a single whole-file tile otherwise).
    fitted_width: u32,
    tiles: Vec<u32>,
    /// For single-tile Decoded pages: whether the width cap was applied
    /// (false serves the original bytes, byte-identical to the old output).
    resized: bool,
}

fn plan_page_tiles(bytes: &[u8], mime: &'static str) -> PagePlan {
    // Fast path: the header probe is ~1000x cheaper than a full decode.
    // When the headers already prove the page needs neither resize nor
    // tiling, the original bytes serve as-is (byte-identical to the old
    // decode-then-discard pass-through). GIFs and undecodable files keep
    // the slow path: GIFs preserve the animation rule and corrupt files
    // must survive as whole-file single tiles (matching list-time layout).
    if mime != "image/gif" {
        if let Some((width, height)) = page_dimensions_from_bytes(bytes) {
            let (fitted_width, tiles) = tile_layout_for_dimensions(width, height, false);
            if fitted_width == width && tiles.len() == 1 {
                return PagePlan {
                    body: PageBody::Raw,
                    fitted_width,
                    tiles,
                    resized: false,
                };
            }
        }
    }
    match decode_and_fit(bytes, mime) {
        Err(()) => PagePlan {
            body: PageBody::Raw,
            fitted_width: 0,
            tiles: vec![0],
            resized: false,
        },
        Ok(page) => {
            let (fitted_width, fitted_height) = (page.image.width(), page.image.height());
            let (_, tiles) = tile_layout_for_dimensions(fitted_width, fitted_height, false);
            if page.resized {
                debug_assert_eq!(fitted_width, MAX_VARIANT_WIDTH);
            }
            PagePlan {
                body: PageBody::Decoded(page.image),
                fitted_width,
                tiles,
                resized: page.resized,
            }
        }
    }
}

/// Encode one tile from a plan. Callers validate `tile_index` first.
fn encode_planned_tile(
    plan: &PagePlan,
    bytes: &[u8],
    mime: &'static str,
    tile_index: usize,
) -> Result<(Vec<u8>, &'static str), String> {
    match &plan.body {
        PageBody::Raw => Ok((bytes.to_vec(), mime)),
        PageBody::Decoded(image) => {
            if plan.tiles.len() == 1 {
                if !plan.resized {
                    return Ok((bytes.to_vec(), mime));
                }
                return encode_variant_image(image, mime)
                    .ok_or_else(|| "failed encoding page tile".to_string());
            }
            let y = tile_index as u32 * TILE_MAX_HEIGHT;
            let crop = image.crop_imm(0, y, plan.fitted_width, plan.tiles[tile_index]);
            encode_variant_image(&crop, mime)
                .ok_or_else(|| "failed encoding page tile".to_string())
        }
    }
}

/// Encode several tiles of one decoded page. Tiles are independent, so on a
/// multi-core machine they are encoded side by side; a single tile stays on
/// the calling thread.
fn encode_tiles(
    work: &PageWork,
    tiles: &[usize],
) -> Result<Vec<(usize, Vec<u8>, &'static str)>, String> {
    let encode = |tile_index: usize| {
        encode_planned_tile(&work.plan, &work.bytes, work.mime, tile_index)
            .map(|(out, out_mime)| (tile_index, out, out_mime))
    };
    if tiles.len() < 2 {
        return tiles.iter().map(|&tile_index| encode(tile_index)).collect();
    }
    std::thread::scope(|scope| {
        let workers: Vec<_> = tiles
            .iter()
            .map(|&tile_index| scope.spawn(move || encode(tile_index)))
            .collect();
        workers
            .into_iter()
            .map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|_| Err("tile encode panicked".to_string()))
            })
            .collect()
    })
}

/// Batched prefetch for one page: hit-filter under a short lock, then a
/// single decode serves every missed tile of the page. Tiles are handled
/// in payload order and fail fast on the first out-of-range tile, like
/// the old per-tile loop. Stats: +1 `page_bytes_loads` per decoded page,
/// per-tile hits as usual.
pub(crate) fn prefetch_page_tiles_conn(
    cache: &PageCache,
    source_path: &str,
    source_type: &str,
    chapter_id: i64,
    page_index: usize,
    tile_indices: &[usize],
) -> Result<(), String> {
    let mut need = Vec::new();
    {
        let state = cache.lock_state()?;
        for &tile_index in tile_indices {
            if !state.bytes.contains_key(&(chapter_id, page_index, tile_index))
                && !need.contains(&tile_index)
            {
                need.push(tile_index);
            }
        }
    }
    if need.is_empty() {
        return Ok(());
    }
    let work = cache.page_work((chapter_id, page_index), || {
        let source = get_or_load_page_source(cache, chapter_id, source_path, source_type)?;
        let (bytes, mime) = read_page_bytes(&source, page_index)?;
        let plan = plan_page_tiles(&bytes, mime);
        Ok(PageWork { bytes, mime, plan })
    })?;
    // Fail fast on the first out-of-range tile, before any encoding.
    if need.iter().any(|&tile_index| tile_index >= work.plan.tiles.len()) {
        return Err("tile index out of range".to_string());
    }
    let encoded = encode_tiles(&work, &need)?;
    // One decode served the whole batch: +1 load no matter how many tiles
    // were encoded (a lost race counts as a hit instead).
    {
        let mut state = cache.lock_state()?;
        let mut fresh = 0;
        for (tile_index, out, out_mime) in encoded {
            let key = (chapter_id, page_index, tile_index);
            if state.bytes.contains_key(&key) {
                state.stats.page_bytes_cache_hits += 1;
                state.touch_bytes(key);
            } else {
                state.remember_bytes(
                    key,
                    CachedPageBytes {
                        bytes: Arc::new(out),
                        mime: out_mime,
                    },
                );
                fresh += 1;
            }
        }
        if fresh > 0 {
            state.stats.page_bytes_loads += 1;
        }
    }
    Ok(())
}

fn get_or_load_tile_bytes(
    cache: &PageCache,
    source_path: &str,
    source_type: &str,
    chapter_id: i64,
    page_index: usize,
    tile_index: usize,
) -> Result<(Arc<Vec<u8>>, &'static str), String> {
    let key = (chapter_id, page_index, tile_index);
    {
        let mut state = cache.lock_state()?;
        if let Some(cached) = state.bytes.get(&key) {
            let result = (Arc::clone(&cached.bytes), cached.mime);
            state.stats.page_bytes_cache_hits += 1;
            state.touch_bytes(key);
            return Ok(result);
        }
    }
    // Shared layout/output plan: the fast header path, GIF/corrupt
    // whole-file fallback, and decode+tile math agree here so the single
    // render and the batched prefetch below serve identical bytes. The
    // decode itself is shared with any other request for this page in flight.
    let work = cache.page_work((chapter_id, page_index), || {
        let source = get_or_load_page_source(cache, chapter_id, source_path, source_type)?;
        let (bytes, mime) = read_page_bytes(&source, page_index)?;
        let plan = plan_page_tiles(&bytes, mime);
        Ok(PageWork { bytes, mime, plan })
    })?;
    if tile_index >= work.plan.tiles.len() {
        return Err("tile index out of range".to_string());
    }
    // A request we waited behind may already have produced this tile.
    {
        let mut state = cache.lock_state()?;
        if let Some(cached) = state.bytes.get(&key) {
            let result = (Arc::clone(&cached.bytes), cached.mime);
            state.stats.page_bytes_cache_hits += 1;
            state.touch_bytes(key);
            return Ok(result);
        }
    }
    // Lazy siblings: only the requested tile is encoded here, so first
    // paint pays one decode + one encode. The batched prefetch above
    // decodes once per page for its whole window (no per-tile re-decode).
    let (out, out_mime) = encode_planned_tile(&work.plan, &work.bytes, work.mime, tile_index)?;
    remember_tile_bytes(cache, key, out, out_mime)
}

pub(crate) fn render_page_tile_conn(
    cache: &PageCache,
    source_path: &str,
    source_type: &str,
    payload: RenderPageTilePayload,
) -> Result<RenderedPage, String> {
    let (bytes, mime) = get_or_load_tile_bytes(
        cache,
        source_path,
        source_type,
        payload.chapter_id,
        payload.page_index,
        payload.tile_index,
    )?;
    let (width, height) = page_dimensions_from_bytes(&bytes).unwrap_or((0, 0));
    Ok(RenderedPage {
        bytes: Arc::clone(&bytes),
        mime: mime.to_string(),
        width,
        height,
    })
}

/// The file of one page, unchanged.
pub(crate) fn read_page_conn(
    cache: &PageCache,
    source_path: &str,
    source_type: &str,
    chapter_id: i64,
    page_index: usize,
) -> Result<Vec<u8>, String> {
    let source = get_or_load_page_source(cache, chapter_id, source_path, source_type)?;
    Ok(read_page_bytes(&source, page_index)?.0)
}

/// Most pixels one page may be asked for (1 GiB as BGRA): a request far off
/// fails here, not in the allocator.
const MAX_PAGE_PIXELS: u64 = 1 << 28;

/// One page as pixels for its size on screen, cut into tiles: read once,
/// decoded once, resized at most once.
///
/// A picture larger than asked for (on both sides) is scaled down to exactly
/// that size, before it is cut: tiles cut from one resized page meet without
/// a seam, while tiles resized one by one each end at their own edge. A
/// picture that is not larger goes out as it is and the GPU scales it:
/// scaling up here costs about as much as the decode and gains nothing.
/// Nothing is cached, the caller keeps what it shows. `Ok(None)` when
/// `cancel` was set before the work was done. An animated GIF yields its
/// first frame.
pub(crate) fn render_page_pixels_conn(
    cache: &PageCache,
    source_path: &str,
    source_type: &str,
    request: &PagePixelsRequest,
    cancel: &AtomicBool,
) -> Result<Option<PagePixels>, String> {
    check_page_pixels_request(request)?;
    let cancelled = || cancel.load(Ordering::Relaxed);
    if cancelled() {
        return Ok(None);
    }
    let source = get_or_load_page_source(cache, request.chapter_id, source_path, source_type)?;
    let (bytes, _mime) = read_page_bytes(&source, request.page_index)?;
    if cancelled() {
        return Ok(None);
    }
    if let Some(page) = jpeg_page_into_tiles(&bytes, request) {
        return Ok((!cancelled()).then_some(page));
    }
    let page = {
        let decoded =
            image::load_from_memory(&bytes).map_err(|e| format!("failed decoding page: {e}"))?;
        drop(bytes);
        let own = (decoded.width(), decoded.height());
        if own.0 == 0 || own.1 == 0 {
            return Err("page has no pixels".to_string());
        }
        if cancelled() {
            return Ok(None);
        }
        let (width, height) = outgoing_size(request, own);
        // SIMD (AVX2 or SSE4.1, picked at run time) for 8-bit pages; the
        // image crate for the rest. The decoded page is freed with this block.
        if (width, height) == own {
            decoded
        } else {
            fir_resize(&decoded, width, height)
                .unwrap_or_else(|| decoded.resize_exact(width, height, FilterType::CatmullRom))
        }
    };
    if cancelled() {
        return Ok(None);
    }
    let (width, height) = (page.width(), page.height());
    let tile_heights = outgoing_tiles(request, height)?;
    Ok(Some(PagePixels {
        width,
        height,
        tiles: cut_bgra_tiles(&page, &tile_heights),
    }))
}

/// The size a picture of `own` size goes out at: scaled down to what was
/// asked for when it is larger on both sides, else as it is.
fn outgoing_size(request: &PagePixelsRequest, own: (u32, u32)) -> (u32, u32) {
    if request.contain {
        contained_size(own.0, own.1, request.width, request.height)
    } else if request.width < own.0 && request.height < own.1 {
        (request.width, request.height)
    } else {
        own
    }
}

/// The tiles asked for are rows on screen; what is cut are rows of the page
/// as it goes out, `height` in all.
fn outgoing_tiles(request: &PagePixelsRequest, height: u32) -> Result<Vec<u32>, String> {
    if request.contain {
        Ok(vec![height])
    } else {
        rows_for_tiles(&request.tile_heights, height)
    }
}

/// The most bytes the image crate decodes a page into (its default limit).
const MAX_DECODED_BYTES: u64 = 512 * 1024 * 1024;

/// A colour JPEG that goes out at its own size, decoded as BGRA straight into
/// its tiles. The pixels are those of the general path (the same decoder with
/// the same options), without its RGB copy of the whole page and the pass
/// that turns it into BGRA, about a quarter of the work.
///
/// `None` for everything else: another format, a page to scale down, a
/// grayscale or CMYK JPEG (zune-jpeg does not turn those into BGRA), a
/// progressive one, a damaged file. The general path then does the work, or
/// says what is wrong.
fn jpeg_page_into_tiles(bytes: &[u8], request: &PagePixelsRequest) -> Option<PagePixels> {
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    use zune_jpeg::{JpegDecoder, ScanlineReadStatus, ScanlineStatus};

    if !bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return None;
    }
    let options = DecoderOptions::default()
        .set_strict_mode(false)
        .set_max_width(usize::MAX)
        .set_max_height(usize::MAX)
        .jpeg_set_out_colorspace(ColorSpace::BGRA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().ok()?;
    // Row by row a progressive file takes longer than in one go (measured, up
    // to 13%).
    if decoder.input_colorspace() != Some(ColorSpace::YCbCr)
        || decoder.info()?.sof.is_progressive()
    {
        return None;
    }
    let (width, height) = decoder.dimensions()?;
    let own = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    let decoded_bytes = u64::from(own.0) * u64::from(own.1) * 3;
    if decoded_bytes == 0
        || decoded_bytes > MAX_DECODED_BYTES
        || outgoing_size(request, own) != own
    {
        return None;
    }

    let stride = width * 4;
    let tile_heights = outgoing_tiles(request, own.1).ok()?;
    let mut tiles = Vec::with_capacity(tile_heights.len());
    let mut rows = decoder.scanline_output();
    for height in tile_heights {
        let mut bgra = vec![0_u8; stride * height as usize];
        let mut filled = 0;
        while filled < bgra.len() {
            // A file that ends early asks for more input here.
            match rows.read_scanlines(&mut bgra[filled..], stride).ok()? {
                ScanlineReadStatus::RowsProcessed { rows } if rows > 0 => filled += rows * stride,
                _ => return None,
            }
        }
        tiles.push(TilePixels {
            width: own.0,
            height,
            bgra,
        });
    }
    matches!(rows.finish(), Ok(ScanlineStatus::Complete)).then_some(PagePixels {
        width: own.0,
        height: own.1,
        tiles,
    })
}

/// Spreads `rows` over tiles in the proportions of `tile_heights`: each cut
/// lands on the nearest row, every tile keeps at least one row and together
/// they are exactly `rows`. Heights that already add up to `rows` come back
/// as they are.
fn rows_for_tiles(tile_heights: &[u32], rows: u32) -> Result<Vec<u32>, String> {
    let asked: u64 = tile_heights.iter().copied().map(u64::from).sum();
    if asked == u64::from(rows) {
        return Ok(tile_heights.to_vec());
    }
    let tiles = tile_heights.len() as u64;
    if u64::from(rows) < tiles {
        return Err("page has fewer rows than tiles".to_string());
    }
    let mut cut = 0_u64;
    let mut below = 0_u64;
    let mut out = Vec::with_capacity(tile_heights.len());
    for (index, &height) in tile_heights.iter().enumerate() {
        below += u64::from(height);
        let left = tiles - 1 - index as u64;
        // Nearest row, after the previous cut and with a row left for every
        // tile still to come; the last cut is the page's last row.
        let nearest = (below * u64::from(rows) + asked / 2) / asked;
        let next = nearest.clamp(cut + 1, u64::from(rows) - left);
        out.push((next - cut) as u32);
        cut = next;
    }
    Ok(out)
}

fn check_page_pixels_request(request: &PagePixelsRequest) -> Result<(), String> {
    if request.width == 0 || request.height == 0 {
        return Err("page size must not be empty".to_string());
    }
    if u64::from(request.width) * u64::from(request.height) > MAX_PAGE_PIXELS {
        return Err("page is too large to render at this size".to_string());
    }
    let total: u64 = request.tile_heights.iter().copied().map(u64::from).sum();
    if request.tile_heights.contains(&0) || total != u64::from(request.height) {
        return Err("tile heights do not add up to the page height".to_string());
    }
    if request.contain && request.tile_heights.len() != 1 {
        return Err("a contained page is a single tile".to_string());
    }
    Ok(())
}

/// The size of a `width` x `height` picture inside a box: its own shape, and
/// never larger than it is. The side that binds is exact, the other rounded.
fn contained_size(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    if width <= max_width && height <= max_height {
        return (width, height);
    }
    let (w, h) = (u64::from(width), u64::from(height));
    let (max_w, max_h) = (u64::from(max_width), u64::from(max_height));
    if w * max_h >= h * max_w {
        (max_width, ((h * max_w + w / 2) / w).max(1) as u32)
    } else {
        (((w * max_h + h / 2) / h).max(1) as u32, max_height)
    }
}

/// Cuts a page into tiles of the given heights (they add up to its height)
/// as BGRA with straight alpha: one pass from the page's own pixel layout,
/// with no RGBA copy of the whole page in between.
fn cut_bgra_tiles(page: &image::DynamicImage, tile_heights: &[u32]) -> Vec<TilePixels> {
    use image::DynamicImage::{ImageLuma8, ImageLumaA8, ImageRgb8, ImageRgba8};

    let width = page.width();
    // 8-bit pages are read as they are; 16-bit and float ones go through RGBA.
    let converted;
    let (samples, channels): (&[u8], usize) = match page {
        ImageLuma8(image) => (image.as_raw(), 1),
        ImageLumaA8(image) => (image.as_raw(), 2),
        ImageRgb8(image) => (image.as_raw(), 3),
        ImageRgba8(image) => (image.as_raw(), 4),
        other => {
            converted = other.to_rgba8();
            (converted.as_raw(), 4)
        }
    };
    let row = width as usize * channels;
    let mut rest = samples;
    tile_heights
        .iter()
        .map(|&height| {
            // Rows are packed, so a tile is one run of samples.
            let (tile, below) = rest.split_at(row * height as usize);
            rest = below;
            let mut bgra = vec![0_u8; tile.len() / channels * 4];
            let (pixels, _) = bgra.as_chunks_mut::<4>();
            match channels {
                1 => {
                    for (pixel, &l) in pixels.iter_mut().zip(tile) {
                        *pixel = [l, l, l, 255];
                    }
                }
                2 => {
                    for (pixel, &[l, a]) in pixels.iter_mut().zip(tile.as_chunks::<2>().0) {
                        *pixel = [l, l, l, a];
                    }
                }
                3 => {
                    for (pixel, &[r, g, b]) in pixels.iter_mut().zip(tile.as_chunks::<3>().0) {
                        *pixel = [b, g, r, 255];
                    }
                }
                _ => {
                    for (pixel, &[r, g, b, a]) in pixels.iter_mut().zip(tile.as_chunks::<4>().0) {
                        *pixel = [b, g, r, a];
                    }
                }
            }
            TilePixels {
                width,
                height,
                bgra,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn mime_for_path_recognizes_extensions() {
        assert_eq!(mime_for_path(Path::new("image.jpg")), "image/jpeg");
        assert_eq!(mime_for_path(Path::new("image.jpeg")), "image/jpeg");
        assert_eq!(mime_for_path(Path::new("image.JPG")), "image/jpeg");
        assert_eq!(mime_for_path(Path::new("image.png")), "image/png");
        assert_eq!(mime_for_path(Path::new("image.PNG")), "image/png");
        assert_eq!(mime_for_path(Path::new("image.webp")), "image/webp");
        assert_eq!(mime_for_path(Path::new("image.gif")), "image/gif");
        assert_eq!(mime_for_path(Path::new("image.bmp")), "image/bmp");
        assert_eq!(mime_for_path(Path::new("image.avif")), "image/avif");
        assert_eq!(
            mime_for_path(Path::new("file.txt")),
            "application/octet-stream"
        );
        assert_eq!(
            mime_for_path(Path::new("noext")),
            "application/octet-stream"
        );
    }

    #[test]
    fn page_dimensions_returns_none_for_invalid_bytes() {
        assert!(page_dimensions_from_bytes(&[]).is_none());
        assert!(page_dimensions_from_bytes(&[0x00, 0x01, 0x02]).is_none());
    }

    #[test]
    fn decode_and_fit_passes_through_small_images() {
        let bytes = png_bytes(800, 400);
        let page = decode_and_fit(&bytes, "image/png").expect("decode");
        assert!(!page.resized);
        assert_eq!((page.image.width(), page.image.height()), (800, 400));
    }

    #[test]
    fn decode_and_fit_downscales_oversized_pages() {
        let bytes = jpeg_bytes(3000, 4000);
        let page = decode_and_fit(&bytes, "image/jpeg").expect("decode");
        assert!(page.resized);
        assert_eq!((page.image.width(), page.image.height()), (2048, 2731));
        let png = png_bytes(3000, 4000);
        let page = decode_and_fit(&png, "image/png").expect("decode");
        assert!(page.resized);
        assert_eq!((page.image.width(), page.image.height()), (2048, 2731));
    }

    #[test]
    fn decode_and_fit_keeps_tall_strips_at_full_width() {
        // A webtoon strip whose width already fits the display must not be
        // shrunk: capping the long side would crush it into a sliver.
        let bytes = png_bytes(1600, 8000);
        let page = decode_and_fit(&bytes, "image/png").expect("decode");
        assert!(!page.resized);
        assert_eq!((page.image.width(), page.image.height()), (1600, 8000));
    }

    #[test]
    fn tile_layout_keeps_short_pages_whole() {
        assert_eq!(tile_layout_for_dimensions(800, 400, false), (800, vec![400]));
        assert_eq!(
            tile_layout_for_dimensions(1600, 2048, false),
            (1600, vec![2048])
        );
        assert_eq!(
            tile_layout_for_dimensions(3000, 4000, false),
            (2048, vec![2048, 683])
        );
    }

    #[test]
    fn tile_layout_splits_tall_strips_on_exact_boundaries() {
        let (w, tiles) = tile_layout_for_dimensions(1600, 20000, false);
        assert_eq!(w, 1600);
        assert_eq!(tiles.len(), 10);
        assert!(tiles[..9].iter().all(|&t| t == 2048));
        assert_eq!(tiles[9], 20000 - 9 * 2048);
        assert_eq!(tiles.iter().sum::<u32>(), 20000);
    }

    #[test]
    fn tile_layout_splits_fitted_wide_pages() {
        // 3000x4000 JPEG -> fitted 2048x2731 -> tiles [2048, 683].
        // (Crop/encode interplay for fitted pages shares the loop proven
        // pixel-exact by the strip reassembly test.)
        assert_eq!(
            tile_layout_for_dimensions(3000, 4000, false),
            (2048, vec![2048, 683])
        );
    }

    #[test]
    fn tile_layout_splits_exact_multiples_without_empty_trailing_tile() {
        assert_eq!(
            tile_layout_for_dimensions(100, 4096, false),
            (100, vec![2048, 2048])
        );
        assert_eq!(
            tile_layout_for_dimensions(100, 2049, false),
            (100, vec![2048, 1])
        );
    }

    #[test]
    fn tile_layout_never_tiles_gifs_or_empty_pages() {
        assert_eq!(
            tile_layout_for_dimensions(1600, 20000, true),
            (1600, vec![20000])
        );
        assert_eq!(tile_layout_for_dimensions(0, 0, false), (0, vec![0]));
    }

    #[test]
    fn fir_resize_matches_image_crate_within_tolerance() {
        // Small-but-wide patterned fixtures: FIR CatmullRom must agree with
        // the image crate's CatmullRom reference (encoders differ, so no
        // exact-bytes assert — only perceptual closeness + exact dims).
        // 2600x100 RGB -> 2048x79.
        let rgb = image::ImageBuffer::from_fn(2600, 100, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x * y) % 256) as u8])
        });
        let src = image::DynamicImage::ImageRgb8(rgb);
        let fir = fir_resize(&src, 2048, 79).expect("fir resize");
        assert_eq!((fir.width(), fir.height()), (2048, 79));
        let reference = src.resize(2048, 79, FilterType::CatmullRom);
        let (mean, max) = mean_max_abs_diff(fir.to_rgb8().as_raw(), reference.to_rgb8().as_raw());
        assert!(mean < 2.0, "mean abs diff too large: {mean}");
        assert!(max < 30, "max abs diff too large: {max}");

        // Fully-opaque RGBA (the common comic case) must match tightly:
        // with alpha == 255 everywhere, premultiplied and straight-alpha
        // convolution are the same math up to float rounding.
        let rgba = image::ImageBuffer::from_fn(2600, 100, |x, y| {
            image::Rgba([
                (x % 256) as u8,
                (y % 256) as u8,
                ((x + y) % 256) as u8,
                255,
            ])
        });
        let src = image::DynamicImage::ImageRgba8(rgba);
        let fir = fir_resize(&src, 2048, 79).expect("fir resize rgba");
        assert_eq!((fir.width(), fir.height()), (2048, 79));
        let reference = src.resize(2048, 79, FilterType::CatmullRom);
        let (mean, max) = mean_max_abs_diff(
            fir.to_rgba8().as_raw(),
            reference.to_rgba8().as_raw(),
        );
        assert!(mean < 2.0, "rgba mean abs diff too large: {mean}");
        assert!(max < 30, "rgba max abs diff too large: {max}");

        // Varying alpha exercises the use_alpha path. FIR premultiplies
        // before convolution (the compositing-correct choice; the image
        // crate convolves straight alpha), so color channels may differ
        // where the alpha gradient is steep while alpha itself stays
        // close. This pins "sane", not "identical".
        let rgba = image::ImageBuffer::from_fn(2600, 100, |x, y| {
            image::Rgba([
                (x % 256) as u8,
                (y % 256) as u8,
                ((x + y) % 256) as u8,
                (x % 200 + 55) as u8,
            ])
        });
        let src = image::DynamicImage::ImageRgba8(rgba);
        let fir = fir_resize(&src, 2048, 79).expect("fir varying alpha");
        assert_eq!((fir.width(), fir.height()), (2048, 79));
        let reference = src.resize(2048, 79, FilterType::CatmullRom);
        let (color_mean, color_max, alpha_mean, alpha_max) =
            rgba_channel_diffs(&fir.to_rgba8(), &reference.to_rgba8());
        assert!(alpha_mean < 5.0, "alpha mean diff too large: {alpha_mean}");
        assert!(alpha_max < 16, "alpha max diff too large: {alpha_max}");
        assert!(color_mean < 10.0, "color mean diff too large: {color_mean}");
        assert!(color_max < 90, "color max diff too large: {color_max}");
    }

    #[test]
    fn fir_resize_falls_back_for_non_8bit_pixels() {
        let rgb16 = image::ImageBuffer::from_pixel(2600, 100, image::Rgb([1000u16, 2000, 3000]));
        let src = image::DynamicImage::ImageRgb16(rgb16);
        assert!(fir_resize(&src, 2048, 79).is_none());
        // The public path still serves 16-bit PNGs via the image fallback.
        let page = decode_and_fit_png16(&src);
        assert_eq!((page.0, page.1), (2048, 79));
    }

    fn mean_max_abs_diff(a: &[u8], b: &[u8]) -> (f64, u8) {
        assert_eq!(a.len(), b.len());
        let mut sum: u64 = 0;
        let mut max: u8 = 0;
        for (&x, &y) in a.iter().zip(b.iter()) {
            let d = x.abs_diff(y);
            sum += d as u64;
            max = max.max(d);
        }
        (sum as f64 / a.len() as f64, max)
    }

    fn rgba_channel_diffs(
        a: &image::RgbaImage,
        b: &image::RgbaImage,
    ) -> (f64, u8, f64, u8) {
        assert_eq!(a.dimensions(), b.dimensions());
        let (mut color_sum, mut alpha_sum): (u64, u64) = (0, 0);
        let (mut color_max, mut alpha_max): (u8, u8) = (0, 0);
        for (x, y) in a.pixels().zip(b.pixels()) {
            for c in 0..3 {
                let d = x[c].abs_diff(y[c]);
                color_sum += d as u64;
                color_max = color_max.max(d);
            }
            let d = x[3].abs_diff(y[3]);
            alpha_sum += d as u64;
            alpha_max = alpha_max.max(d);
        }
        let n = a.pixels().len() as f64;
        (
            color_sum as f64 / (3.0 * n),
            color_max,
            alpha_sum as f64 / n,
            alpha_max,
        )
    }

    fn decode_and_fit_png16(src: &image::DynamicImage) -> (u32, u32) {
        let resized = resize_to_width(src).expect("fallback resize");
        (resized.width(), resized.height())
    }

    #[test]
    fn decode_and_fit_rejects_gifs_and_garbage() {
        // Minimal 1x1 transparent GIF.
        let bytes = vec![
            0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00,
            0x00, 0x00, 0xFF, 0xFF, 0xFF, 0x21, 0xF9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2C,
            0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x02, 0x44, 0x01, 0x00,
            0x3B,
        ];
        assert!(decode_and_fit(&bytes, "image/gif").is_err());
        assert!(decode_and_fit(&[0x00, 0x01, 0x02, 0x03], "image/png").is_err());
    }

    #[test]
    fn session_file_name_is_indexed_and_safe() {
        // Index prefix keeps entries unique and list-ordered; extension
        // survives for mime probing; separators and Windows-illegal chars
        // are neutralized.
        assert_eq!(session_file_name(0, "2.png"), "00000-2.png");
        assert_eq!(session_file_name(12, "sub/dir/10.JPG"), "00012-10.JPG");
        assert_eq!(session_file_name(12, r"sub\dir\10.JPG"), "00012-10.JPG");
        assert_eq!(session_file_name(3, "a:b*c?.png"), "00003-a_b_c_.png");
        assert_eq!(session_file_name(0, ""), "00000-page");
    }

    #[test]
    fn extract_rar_session_writes_entries_in_order() {
        let temp = tempfile::tempdir().expect("tempdir");
        let dir = temp.path().join("session");
        let entries = vec![
            "sub/2.png".to_string(),
            "10.png".to_string(),
            "anim.gif".to_string(),
        ];
        let files = extract_rar_session(
            &entries,
            |name| Ok(format!("bytes-of-{name}").into_bytes()),
            &dir,
        )
        .expect("extract");
        assert_eq!(files.len(), 3);
        // Order follows the entry list (archive order), not the sort.
        assert_eq!(files[0].file_name().unwrap(), "00000-2.png");
        assert_eq!(files[1].file_name().unwrap(), "00001-10.png");
        assert_eq!(files[2].file_name().unwrap(), "00002-anim.gif");
        for (entry, path) in entries.iter().zip(files.iter()) {
            assert_eq!(
                std::fs::read(path).expect("read session file"),
                format!("bytes-of-{entry}").into_bytes()
            );
        }
    }

    #[test]
    fn extract_rar_session_failure_removes_half_written_dir() {
        let temp = tempfile::tempdir().expect("tempdir");
        let dir = temp.path().join("session");
        let entries = vec!["ok.png".to_string(), "bad.png".to_string()];
        let result = extract_rar_session(
            &entries,
            |name| {
                if name == "bad.png" {
                    Err("boom".to_string())
                } else {
                    Ok(vec![1, 2, 3])
                }
            },
            &dir,
        );
        assert!(result.is_err());
        assert!(!dir.exists(), "half-written session dir must be gone");
    }

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let image = image::ImageBuffer::from_pixel(width, height, image::Rgba([10u8, 20, 30, 255]));
        let mut cursor = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, image::ImageFormat::Png)
            .expect("encode png");
        cursor.into_inner()
    }

    fn jpeg_bytes(width: u32, height: u32) -> Vec<u8> {
        let image = image::ImageBuffer::from_pixel(width, height, image::Rgb([10u8, 20, 30]));
        let mut cursor = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, image::ImageFormat::Jpeg)
            .expect("encode jpeg");
        cursor.into_inner()
    }

    fn raw_work(tag: u8) -> PageWork {
        PageWork {
            bytes: vec![tag],
            mime: "image/png",
            plan: PagePlan {
                body: PageBody::Raw,
                fitted_width: 1,
                tiles: vec![1],
                resized: false,
            },
        }
    }

    #[test]
    fn page_work_is_shared_by_overlapping_requests_and_freed_after() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let cache = PageCache::default();
        let loads = AtomicUsize::new(0);
        let results = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..4)
                .map(|index| {
                    let cache = &cache;
                    let loads = &loads;
                    scope.spawn(move || {
                        // Stagger the callers so the first is still loading
                        // when the others arrive.
                        std::thread::sleep(std::time::Duration::from_millis(index * 15));
                        cache
                            .page_work((1, 0), || {
                                loads.fetch_add(1, Ordering::SeqCst);
                                std::thread::sleep(std::time::Duration::from_millis(120));
                                Ok(raw_work(7))
                            })
                            .expect("page work")
                    })
                })
                .collect();
            workers
                .into_iter()
                .map(|worker| worker.join().expect("worker"))
                .collect::<Vec<_>>()
        });

        assert_eq!(loads.load(Ordering::SeqCst), 1, "one decode for all callers");
        assert!(results.iter().all(|work| Arc::ptr_eq(work, &results[0])));
        assert!(
            cache.inflight.lock().unwrap().is_empty(),
            "nothing stays decoded once the last caller is out"
        );

        // A later, separate request decodes again rather than serving a
        // stale, held-over page.
        cache
            .page_work((1, 0), || {
                loads.fetch_add(1, Ordering::SeqCst);
                Ok(raw_work(8))
            })
            .expect("later page work");
        assert_eq!(loads.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn page_work_keeps_pages_apart_and_retries_after_a_failed_load() {
        let cache = PageCache::default();
        let first = cache.page_work((1, 0), || Ok(raw_work(1))).expect("page 0");
        let second = cache.page_work((1, 1), || Ok(raw_work(2))).expect("page 1");
        assert_eq!(first.bytes, vec![1]);
        assert_eq!(second.bytes, vec![2]);

        assert!(cache
            .page_work((2, 0), || Err("unreadable".to_string()))
            .is_err());
        let retried = cache
            .page_work((2, 0), || Ok(raw_work(3)))
            .expect("retry after failure");
        assert_eq!(retried.bytes, vec![3]);
        assert!(cache.inflight.lock().unwrap().is_empty());
    }

    #[test]
    fn encode_tiles_in_parallel_matches_encoding_them_one_by_one() {
        // 600x5000 PNG: three tiles (2048 + 2048 + 904), so it takes the
        // decode path and the tiles are cropped and re-encoded.
        let bytes = png_bytes(600, 5000);
        let plan = plan_page_tiles(&bytes, "image/png");
        assert_eq!(plan.tiles, vec![2048, 2048, 904]);
        let work = PageWork {
            bytes,
            mime: "image/png",
            plan,
        };

        let parallel = encode_tiles(&work, &[2, 0, 1]).expect("parallel");
        assert_eq!(
            parallel.iter().map(|(index, _, _)| *index).collect::<Vec<_>>(),
            vec![2, 0, 1],
            "results keep the requested order"
        );
        for (index, out, out_mime) in parallel {
            let (expected, expected_mime) =
                encode_planned_tile(&work.plan, &work.bytes, work.mime, index)
                    .expect("sequential");
            assert_eq!(out, expected, "tile {index}");
            assert_eq!(out_mime, expected_mime);
        }
    }

    /// A three-page cbt in `dir`, as the source path the cache is given.
    fn cbt_chapter(dir: &Path) -> String {
        let archive = dir.join("chapter.cbt");
        let mut builder = tar::Builder::new(fs::File::create(&archive).expect("create tar"));
        for name in ["1.png", "2.png", "3.png"] {
            let bytes = png_bytes(64, 64);
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, name, bytes.as_slice())
                .expect("append tar entry");
        }
        builder.finish().expect("finish tar");
        archive.to_string_lossy().to_string()
    }

    #[test]
    fn a_chapter_is_extracted_once_however_many_requests_need_its_session() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source = cbt_chapter(temp.path());
        let cache = PageCache::with_rar_session_base(temp.path().join("sessions"));
        // Everyone arrives while the chapter has no session yet.
        let start = std::sync::Barrier::new(8);
        let sessions = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        ensure_rar_session(&cache, 7, &source).expect("session")
                    })
                })
                .collect();
            workers
                .into_iter()
                .map(|worker| worker.join().expect("join"))
                .collect::<Vec<_>>()
        });

        for session in &sessions {
            assert!(Arc::ptr_eq(session, &sessions[0]), "one session for all");
        }
        assert_eq!(sessions[0].files.len(), 3);
        for file in sessions[0].files.iter() {
            assert!(file.is_file(), "{} is gone", file.display());
        }
        assert!(cache.session_setup.lock().unwrap().is_empty());
    }

    /// The reader trims a chapter from its strip and chains it back in: the
    /// removal of the old session's dir may arrive after the new session
    /// extracted into the same dir.
    #[test]
    fn a_late_removal_leaves_a_re_extracted_session_alone() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source = cbt_chapter(temp.path());
        let cache = PageCache::with_rar_session_base(temp.path().join("sessions"));

        let first = ensure_rar_session(&cache, 7, &source).expect("first session");
        // The session leaves the cache (what an eviction does under the
        // cache lock); deleting its dir is still to come.
        let dropped = cache
            .lock_state()
            .unwrap()
            .rar_sessions
            .remove(&7)
            .expect("live session");
        assert!(Arc::ptr_eq(&dropped, &first));

        let second = ensure_rar_session(&cache, 7, &source).expect("second session");
        assert_eq!(second.dir, dropped.dir, "a chapter always extracts into its own dir");
        cache.remove_session_dir(7, &dropped.dir);

        for file in second.files.iter() {
            assert!(file.is_file(), "{} is gone", file.display());
        }

        // With no session to protect, the same call does delete.
        cache.lock_state().unwrap().rar_sessions.remove(&7);
        cache.remove_session_dir(7, &dropped.dir);
        assert!(!dropped.dir.exists());
        assert!(cache.session_setup.lock().unwrap().is_empty());
    }

    /// The same chapter id after the library folder changed: what was read
    /// from the old path must not stand in for the new one.
    #[test]
    fn a_source_is_only_reused_for_the_path_it_was_read_from() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cache = PageCache::with_rar_session_base(temp.path().join("sessions"));
        for folder in ["old", "new"] {
            fs::create_dir(temp.path().join(folder)).expect("library");
        }
        let old = cbt_chapter(&temp.path().join("old"));
        let new = cbt_chapter(&temp.path().join("new"));

        let first = ensure_rar_session(&cache, 7, &old).expect("old session");
        get_or_load_page_source(&cache, 7, &old, "cbt").expect("old source");
        get_or_load_page_source(&cache, 7, &old, "cbt").expect("old source again");
        assert_eq!(cache.stats().page_source_loads, 1);
        assert_eq!(cache.stats().page_source_cache_hits, 1);

        get_or_load_page_source(&cache, 7, &new, "cbt").expect("new source");
        assert_eq!(cache.stats().page_source_loads, 2);
        let second = ensure_rar_session(&cache, 7, &new).expect("new session");
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!(second.files.len(), 3);

        cache.clear();
        assert!(!second.dir.exists());
        assert!(cache.live_session(7).expect("sessions").is_none());
        assert!(cache.session_setup.lock().unwrap().is_empty());
        get_or_load_page_source(&cache, 7, &new, "cbt").expect("source once more");
        assert_eq!(cache.stats().page_source_loads, 3);
    }

    #[test]
    fn removing_a_session_dir_waits_for_an_extraction_of_the_same_chapter() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cache = PageCache::with_rar_session_base(temp.path().join("sessions"));
        let dir = temp.path().join("sessions").join("chapter-7");
        fs::create_dir_all(&dir).expect("session dir");
        fs::write(dir.join("00000-1.png"), b"page").expect("page");

        // What an extraction holds while it writes the chapter's pages.
        let setup = cache.session_setup(7).expect("setup lock");
        let extracting = setup.lock().expect("lock");
        std::thread::scope(|scope| {
            let removal = scope.spawn(|| cache.remove_session_dir(7, &dir));
            std::thread::sleep(std::time::Duration::from_millis(150));
            assert!(dir.is_dir(), "removed under a running extraction");
            assert!(!removal.is_finished());
            drop(extracting);
            removal.join().expect("join");
        });
        assert!(!dir.exists(), "removed once the extraction was done");
    }

    #[test]
    fn rows_for_tiles_keeps_the_proportions_and_every_row() {
        // Already in the page's own rows.
        assert_eq!(rows_for_tiles(&[1024, 1976], 3000), Ok(vec![1024, 1976]));
        // 3750 rows on screen, 3000 in the picture: cuts at the nearest row.
        assert_eq!(
            rows_for_tiles(&[1024, 1024, 1024, 678], 3000),
            Ok(vec![819, 819, 820, 542])
        );
        // More rows in the picture than on screen.
        assert_eq!(rows_for_tiles(&[100, 100], 301), Ok(vec![151, 150]));
        // A sliver of a tile still gets a row, and nothing runs past the end.
        assert_eq!(rows_for_tiles(&[1, 1000, 1], 4), Ok(vec![1, 2, 1]));
        assert_eq!(rows_for_tiles(&[1, 1000, 1], 3), Ok(vec![1, 1, 1]));
        assert_eq!(rows_for_tiles(&[1000, 1, 1], 3), Ok(vec![1, 1, 1]));
        assert!(rows_for_tiles(&[1, 1000, 1], 2).is_err());
    }

    #[test]
    fn contained_size_keeps_the_shape_and_never_grows() {
        // Fits already: as it is, not scaled up to the box.
        assert_eq!(contained_size(200, 100, 900, 1300), (200, 100));
        assert_eq!(contained_size(900, 1300, 900, 1300), (900, 1300));
        // The width binds, then the height.
        assert_eq!(contained_size(2000, 1000, 900, 1300), (900, 450));
        assert_eq!(contained_size(1000, 2600, 900, 1300), (500, 1300));
        // Rounded to the nearest pixel, and never to nothing.
        assert_eq!(contained_size(1001, 2000, 900, 1300), (651, 1300));
        assert_eq!(contained_size(30000, 10, 900, 1300), (900, 1));
    }

    #[test]
    fn page_pixel_requests_must_describe_their_tiles() {
        let request = |width, height, tile_heights: &[u32], contain| PagePixelsRequest {
            chapter_id: 1,
            page_index: 0,
            width,
            height,
            tile_heights: tile_heights.to_vec(),
            contain,
        };
        assert!(check_page_pixels_request(&request(700, 2625, &[1024, 1024, 577], false)).is_ok());
        assert!(check_page_pixels_request(&request(900, 1300, &[1300], true)).is_ok());

        let refused = [
            request(700, 2625, &[1024, 1024], false),
            request(700, 2625, &[1024, 1024, 577, 1], false),
            request(700, 2625, &[2625, 0], false),
            request(700, 2625, &[], false),
            request(0, 2625, &[2625], false),
            request(700, 0, &[], false),
            request(900, 1300, &[650, 650], true),
            request(1 << 15, 1 << 14, &[1 << 14], false),
        ];
        for request in refused {
            assert!(check_page_pixels_request(&request).is_err(), "{request:?}");
        }
    }

    #[test]
    fn cut_bgra_tiles_reads_every_pixel_layout() {
        use image::{DynamicImage, ImageBuffer, Luma, LumaA, Rgb, Rgba};

        // 2 pixels wide, 3 rows, cut as 1 + 2 rows: every sample is distinct.
        let sample = |x: u32, y: u32, channel: u8| (y * 2 + x) as u8 * 10 + channel;
        let pixel = |tiles: &[TilePixels], x: usize, y: usize| {
            let (tile, y) = if y == 0 { (&tiles[0], 0) } else { (&tiles[1], y - 1) };
            tile.bgra[(y * 2 + x) * 4..][..4].to_vec()
        };
        let check = |page: DynamicImage, expected: &dyn Fn(u32, u32) -> [u8; 4]| {
            let tiles = cut_bgra_tiles(&page, &[1, 2]);
            assert_eq!(
                tiles.iter().map(|tile| (tile.width, tile.height)).collect::<Vec<_>>(),
                [(2, 1), (2, 2)]
            );
            assert_eq!(tiles[0].bgra.len(), 2 * 4);
            assert_eq!(tiles[1].bgra.len(), 2 * 2 * 4);
            for y in 0..3 {
                for x in 0..2 {
                    assert_eq!(pixel(&tiles, x as usize, y as usize), expected(x, y), "{x},{y}");
                }
            }
        };

        check(
            DynamicImage::ImageRgb8(ImageBuffer::from_fn(2, 3, |x, y| {
                Rgb([sample(x, y, 1), sample(x, y, 2), sample(x, y, 3)])
            })),
            &|x, y| [sample(x, y, 3), sample(x, y, 2), sample(x, y, 1), 255],
        );
        check(
            DynamicImage::ImageRgba8(ImageBuffer::from_fn(2, 3, |x, y| {
                Rgba([sample(x, y, 1), sample(x, y, 2), sample(x, y, 3), sample(x, y, 4)])
            })),
            &|x, y| [sample(x, y, 3), sample(x, y, 2), sample(x, y, 1), sample(x, y, 4)],
        );
        check(
            DynamicImage::ImageLuma8(ImageBuffer::from_fn(2, 3, |x, y| Luma([sample(x, y, 1)]))),
            &|x, y| [sample(x, y, 1), sample(x, y, 1), sample(x, y, 1), 255],
        );
        check(
            DynamicImage::ImageLumaA8(ImageBuffer::from_fn(2, 3, |x, y| {
                LumaA([sample(x, y, 1), sample(x, y, 2)])
            })),
            &|x, y| [sample(x, y, 1), sample(x, y, 1), sample(x, y, 1), sample(x, y, 2)],
        );
        // 16 bit goes through RGBA: the high byte of every sample.
        check(
            DynamicImage::ImageRgb16(ImageBuffer::from_fn(2, 3, |x, y| {
                Rgb([
                    u16::from(sample(x, y, 1)) * 257,
                    u16::from(sample(x, y, 2)) * 257,
                    u16::from(sample(x, y, 3)) * 257,
                ])
            })),
            &|x, y| [sample(x, y, 3), sample(x, y, 2), sample(x, y, 1), 255],
        );
    }

    const PAGE_420: &[u8] = include_bytes!("../tests/fixtures/page_420_restart.jpg");
    const PAGE_PROGRESSIVE: &[u8] = include_bytes!("../tests/fixtures/page_progressive.jpg");
    const PAGE_CMYK: &[u8] = include_bytes!("../tests/fixtures/page_cmyk.jpg");

    fn pixels_request(width: u32, height: u32, tile_heights: &[u32]) -> PagePixelsRequest {
        PagePixelsRequest {
            chapter_id: 1,
            page_index: 0,
            width,
            height,
            tile_heights: tile_heights.to_vec(),
            contain: false,
        }
    }

    /// What the general path makes of a page that is not scaled.
    fn general_tiles(bytes: &[u8], tile_heights: &[u32]) -> Option<Vec<TilePixels>> {
        let page = image::load_from_memory(bytes).ok()?;
        Some(cut_bgra_tiles(&page, tile_heights))
    }

    #[test]
    fn a_jpeg_decoded_into_its_tiles_has_the_pixels_of_the_general_path() {
        let mut page_444 = Vec::new();
        JpegEncoder::new_with_quality(&mut page_444, 85)
            .encode_image(&image::ImageBuffer::from_fn(61, 83, |x, y| {
                image::Rgb([(x * 4) as u8, (y * 3) as u8, (x * y % 256) as u8])
            }))
            .expect("encode 4:4:4");
        for bytes in [PAGE_420, &page_444] {
            // Cuts on and off the 16 rows a decoder works in, one-row tiles.
            for heights in [&[83][..], &[16, 67], &[1, 20, 1, 61], &[1; 83]] {
                let page = jpeg_page_into_tiles(bytes, &pixels_request(61, 83, heights))
                    .expect("decoded into its tiles");
                assert_eq!((page.width, page.height), (61, 83));
                assert!(Some(page.tiles) == general_tiles(bytes, heights), "{heights:?}");
            }
            // Shown larger: the page's own rows, in the same proportions.
            let page = jpeg_page_into_tiles(bytes, &pixels_request(122, 166, &[40, 126]))
                .expect("decoded into its tiles");
            assert!(Some(page.tiles) == general_tiles(bytes, &[20, 63]));
            // Contained in a larger box: one tile.
            let contained = PagePixelsRequest {
                contain: true,
                ..pixels_request(200, 100, &[100])
            };
            let page = jpeg_page_into_tiles(bytes, &contained).expect("decoded into its tile");
            assert!(Some(page.tiles) == general_tiles(bytes, &[83]));
        }
    }

    #[test]
    fn other_pages_are_left_to_the_general_path() {
        let own_size = pixels_request(61, 83, &[83]);
        let mut gray = Vec::new();
        JpegEncoder::new(&mut gray)
            .encode(&[90; 61 * 83], 61, 83, image::ExtendedColorType::L8)
            .expect("encode gray");
        let cut_short = &PAGE_420[..PAGE_420.len() / 2];
        for (what, bytes) in [
            ("gray", &gray[..]),
            ("cmyk", PAGE_CMYK),
            ("progressive", PAGE_PROGRESSIVE),
            ("png", &png_bytes(61, 83)),
            ("cut short", cut_short),
            ("only a header", &PAGE_420[..20]),
            ("empty", &[]),
        ] {
            assert!(jpeg_page_into_tiles(bytes, &own_size).is_none(), "{what}");
        }
        // To be scaled down, both ways of asking for it.
        assert!(jpeg_page_into_tiles(PAGE_420, &pixels_request(30, 40, &[40])).is_none());
        let contained = PagePixelsRequest {
            contain: true,
            ..pixels_request(61, 40, &[40])
        };
        assert!(jpeg_page_into_tiles(PAGE_420, &contained).is_none());
    }

    /// The decoder forgives a lot. Whatever is wrong with a file, decoding it
    /// into tiles gives the general path's pixels or leaves the page to it.
    #[test]
    fn a_damaged_jpeg_never_gives_other_pixels_than_the_general_path() {
        let mut decoded = 0;
        for at in 2..PAGE_420.len() {
            let mut bytes = PAGE_420.to_vec();
            bytes[at] ^= 0x55;
            // The damage may have hit the size.
            let Some((width, height)) = page_dimensions_from_bytes(&bytes) else {
                continue;
            };
            let request = pixels_request(width, height, &[height]);
            if let Some(page) = jpeg_page_into_tiles(&bytes, &request) {
                decoded += 1;
                assert!(Some(page.tiles) == general_tiles(&bytes, &[height]), "byte {at}");
            }
        }
        assert!(decoded > 100, "only {decoded} damaged files were decoded");
    }
}
