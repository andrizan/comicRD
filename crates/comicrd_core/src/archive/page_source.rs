//! The open chapters: where their pages are read from.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::archive::folder::{LOOSE_PAGES, chapter_images};
use crate::archive::session::{ExtractSession, ensure_session};
use crate::archive::{archive_image_bytes, archive_image_entries};

const PAGE_SOURCE_CACHE_CAP: usize = 2;

#[derive(Clone)]
pub(crate) enum PageSource {
    Folder(Arc<Vec<PathBuf>>),
    Archive {
        source_path: PathBuf,
        pages: Arc<Vec<String>>,
    },
    /// A rar, 7z or tar chapter, extracted once into a session dir (see
    /// `session.rs`). Zip keeps the `Archive` variant: one entry of it is
    /// cheap to read.
    Extracted {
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub page_source_loads: usize,
    pub page_source_cache_hits: usize,
    /// Page lists read from the chapter's source (archive or folder).
    pub page_list_loads: usize,
    /// Page lists served from the database instead.
    pub page_list_cache_hits: usize,
}

#[derive(Default)]
pub(crate) struct PageCache {
    state: Mutex<PageCacheState>,
    pub(super) session_base: PathBuf,
    /// Chapters being extracted into a session dir right now, so a chapter
    /// is only ever extracted by one request (see `ensure_session`).
    session_setup: Mutex<HashMap<i64, Arc<Mutex<()>>>>,
}

#[derive(Default)]
struct PageCacheState {
    sources: HashMap<i64, CachedSource>,
    source_order: VecDeque<i64>,
    /// Live sessions by chapter. Bounded by the page-source LRU
    /// below: a session dies with its source (plus reader-close evict
    /// and the startup sweep in `ComicRdCore::open`).
    sessions: HashMap<i64, std::sync::Arc<ExtractSession>>,
    pub(crate) stats: CacheStats,
}

impl PageCacheState {
    fn touch_source(&mut self, chapter_id: i64) {
        self.source_order.retain(|key| *key != chapter_id);
        self.source_order.push_back(chapter_id);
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
            if let Some(session) = self.sessions.remove(&old_key) {
                evicted_sessions.push((old_key, session.dir.clone()));
            }
        }
        evicted_sessions
    }
}

impl PageCache {
    pub(crate) fn with_session_base(base: PathBuf) -> Self {
        Self {
            state: Mutex::new(PageCacheState::default()),
            session_base: base,
            session_setup: Mutex::new(HashMap::new()),
        }
    }

    /// The extracted session of a chapter, if it has one.
    pub(super) fn live_session(
        &self,
        chapter_id: i64,
    ) -> Result<Option<Arc<ExtractSession>>, String> {
        Ok(self.lock_state()?.sessions.get(&chapter_id).cloned())
    }

    pub(super) fn remember_session(
        &self,
        chapter_id: i64,
        session: Arc<ExtractSession>,
    ) -> Result<(), String> {
        self.lock_state()?.sessions.insert(chapter_id, session);
        Ok(())
    }

    /// The lock that keeps extracting a chapter and removing its extracted
    /// pages apart, and the extraction itself to one request.
    pub(super) fn session_setup(&self, chapter_id: i64) -> Result<Arc<Mutex<()>>, String> {
        let mut setups = self
            .session_setup
            .lock()
            .map_err(|_| "session setup lock poisoned".to_string())?;
        Ok(Arc::clone(setups.entry(chapter_id).or_default()))
    }

    /// Forgets a chapter's setup lock once nobody else is using it.
    pub(super) fn release_session_setup(&self, chapter_id: i64, setup: &Arc<Mutex<()>>) {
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
        if let Ok(_removing) = setup.lock()
            && matches!(self.live_session(chapter_id), Ok(None))
        {
            let _ = fs::remove_dir_all(dir);
        }
        self.release_session_setup(chapter_id, &setup);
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

    /// Forgets a chapter the reader no longer has open, and deletes the pages
    /// that were extracted for it.
    pub(crate) fn release_chapter(&self, chapter_id: i64) {
        let session = self.state.lock().ok().and_then(|mut state| {
            state.sources.remove(&chapter_id);
            state.source_order.retain(|key| *key != chapter_id);
            state.sessions.remove(&chapter_id)
        });
        if let Some(session) = session {
            self.remove_session_dir(chapter_id, &session.dir);
        }
    }

    /// Forgets every source and extracted session: the chapter ids they
    /// are kept under mean other files from now on.
    pub(crate) fn clear(&self) {
        let sessions = if let Ok(mut state) = self.state.lock() {
            state.sources.clear();
            state.source_order.clear();
            std::mem::take(&mut state.sessions)
        } else {
            HashMap::new()
        };
        for (chapter_id, session) in sessions {
            self.remove_session_dir(chapter_id, &session.dir);
        }
    }
}

fn compute_page_source(
    cache: &PageCache,
    chapter_id: i64,
    source_path: &str,
    source_type: &str,
) -> Result<PageSource, String> {
    match source_type {
        "folder" | LOOSE_PAGES => Ok(PageSource::Folder(Arc::new(chapter_images(
            Path::new(source_path),
            source_type,
        )))),
        "zip" | "cbz" => Ok(PageSource::Archive {
            source_path: PathBuf::from(source_path),
            pages: Arc::new(archive_image_entries(Path::new(source_path))?),
        }),
        // These cannot probe headers without full extraction, so the
        // first access extracts once into a session dir; reads and
        // dimension probes serve from disk afterwards.
        "cbr" | "rar" | "cb7" | "7z" | "cbt" | "tar" => {
            let session = ensure_session(cache, chapter_id, source_path)?;
            Ok(PageSource::Extracted {
                files: Arc::clone(&session.files),
            })
        }
        other => Err(format!("unsupported source type: {other}")),
    }
}

/// Resolve a page source without holding the DB mutex: the caller reads
/// `(source_path, source_type)` under a short scoped lock first. Archive
/// listing and directory walks must never run under the DB lock.
pub(crate) fn get_or_load_page_source(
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

pub(crate) fn read_page_bytes(source: &PageSource, page_index: usize) -> Result<Vec<u8>, String> {
    let out_of_range = || "page index out of range".to_string();
    match source {
        PageSource::Folder(pages) | PageSource::Extracted { files: pages } => {
            let page = pages.get(page_index).ok_or_else(out_of_range)?;
            fs::read(page).map_err(|e| format!("failed reading image file: {e}"))
        }
        PageSource::Archive { source_path, pages } => {
            let name = pages.get(page_index).ok_or_else(out_of_range)?;
            archive_image_bytes(source_path, name)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let image = image::ImageBuffer::from_pixel(width, height, image::Rgba([10u8, 20, 30, 255]));
        let mut cursor = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, image::ImageFormat::Png)
            .expect("encode png");
        cursor.into_inner()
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
        let cache = PageCache::with_session_base(temp.path().join("sessions"));
        // Everyone arrives while the chapter has no session yet.
        let start = std::sync::Barrier::new(8);
        let sessions = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        ensure_session(&cache, 7, &source).expect("session")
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
        let cache = PageCache::with_session_base(temp.path().join("sessions"));

        let first = ensure_session(&cache, 7, &source).expect("first session");
        // The session leaves the cache (what an eviction does under the
        // cache lock); deleting its dir is still to come.
        let dropped = cache
            .lock_state()
            .unwrap()
            .sessions
            .remove(&7)
            .expect("live session");
        assert!(Arc::ptr_eq(&dropped, &first));

        let second = ensure_session(&cache, 7, &source).expect("second session");
        assert_eq!(
            second.dir, dropped.dir,
            "a chapter always extracts into its own dir"
        );
        cache.remove_session_dir(7, &dropped.dir);

        for file in second.files.iter() {
            assert!(file.is_file(), "{} is gone", file.display());
        }

        // With no session to protect, the same call does delete.
        cache.lock_state().unwrap().sessions.remove(&7);
        cache.remove_session_dir(7, &dropped.dir);
        assert!(!dropped.dir.exists());
        assert!(cache.session_setup.lock().unwrap().is_empty());
    }

    /// The same chapter id after the library folder changed: what was read
    /// from the old path must not stand in for the new one.
    #[test]
    fn a_source_is_only_reused_for_the_path_it_was_read_from() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cache = PageCache::with_session_base(temp.path().join("sessions"));
        for folder in ["old", "new"] {
            fs::create_dir(temp.path().join(folder)).expect("library");
        }
        let old = cbt_chapter(&temp.path().join("old"));
        let new = cbt_chapter(&temp.path().join("new"));

        let first = ensure_session(&cache, 7, &old).expect("old session");
        get_or_load_page_source(&cache, 7, &old, "cbt").expect("old source");
        get_or_load_page_source(&cache, 7, &old, "cbt").expect("old source again");
        assert_eq!(cache.stats().page_source_loads, 1);
        assert_eq!(cache.stats().page_source_cache_hits, 1);

        get_or_load_page_source(&cache, 7, &new, "cbt").expect("new source");
        assert_eq!(cache.stats().page_source_loads, 2);
        let second = ensure_session(&cache, 7, &new).expect("new session");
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
        let cache = PageCache::with_session_base(temp.path().join("sessions"));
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
}
