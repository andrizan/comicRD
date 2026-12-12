mod chapter;
mod database;
mod image_pipeline;
mod library;
mod optimize;
mod reader;
mod thumbnail;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use walkdir::WalkDir;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::chapter::*;
use crate::database::*;
use crate::image_pipeline::*;
use crate::library::*;
use crate::optimize::*;
use crate::reader::*;
use crate::thumbnail::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Name,
    FolderDate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RawComic {
    pub title: String,
    pub source_path: String,
    pub source_type: String,
    pub date_modified: i64,
    pub chapter_count: i64,
    pub read_chapter_count: i64,
    pub in_progress_chapter_count: i64,
    pub size_bytes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Library {
    pub id: i64,
    pub path: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OptimizeDatabaseResult {
    pub database_size_before: i64,
    pub database_size_after: i64,
    pub removed_comics: i64,
    pub removed_chapters: i64,
    pub removed_reading_progress: i64,
    pub removed_page_bookmarks: i64,
    pub removed_chapter_bookmarks: i64,
    pub removed_favorites: i64,
    pub removed_thumbnails: i64,
    pub removed_thumbnail_bytes: i64,
    pub skipped_library_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanSummary {
    pub comics: usize,
    pub chapters: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanProgress {
    pub processed: usize,
    pub total: usize,
    pub current_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LibraryScanStatus {
    pub running: bool,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub last_summary: Option<ScanSummary>,
    pub progress: Option<ScanProgress>,
    pub error: Option<String>,
}

#[derive(Debug, Default)]
struct LibraryScanState {
    running: bool,
    started_at: Option<i64>,
    finished_at: Option<i64>,
    last_summary: Option<ScanSummary>,
    progress: Option<ScanProgress>,
    error: Option<String>,
}

impl LibraryScanState {
    fn status(&self) -> LibraryScanStatus {
        LibraryScanStatus {
            running: self.running,
            started_at: self.started_at,
            finished_at: self.finished_at,
            last_summary: self.last_summary.clone(),
            progress: self.progress.clone(),
            error: self.error.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RawChapter {
    pub title: String,
    pub chapter_index: i64,
    pub source_path: String,
    pub source_type: String,
    pub date_modified: i64,
    pub page_count: i64,
    pub is_read: bool,
    pub last_page: i64,
    pub total_pages: i64,
    pub size_bytes: i64,
    pub progress_updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PageInfo {
    pub index: usize,
    pub name: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Fitted pixel heights per tile, top-to-bottom. Single tile when the
    /// page needs no tiling (short pages, GIFs, unknown dimensions).
    /// Sole source of truth for tile layout; Flutter must not recompute it.
    pub tile_heights: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChapterContext {
    pub chapter_id: i64,
    pub comic_id: i64,
    pub comic_source_path: String,
    pub chapter_source_path: String,
    pub comic_title: String,
    pub title: String,
    pub chapter_index: i64,
    pub chapter_position: i64,
    pub chapter_total: i64,
    pub prev_chapter_id: Option<i64>,
    pub prev_chapter_title: Option<String>,
    pub next_chapter_id: Option<i64>,
    pub next_chapter_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReadingProgress {
    pub chapter_id: i64,
    pub last_page: i64,
    pub total_pages: i64,
    pub is_read: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PageBookmark {
    pub id: i64,
    pub chapter_id: i64,
    pub page: i64,
    pub created_at: i64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Favorite {
    pub id: i64,
    pub comic_source_path: String,
    pub comic_title: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReadingHistoryEntry {
    pub comic_source_path: String,
    pub comic_title: String,
    pub chapter_title: String,
    pub chapter_source_path: String,
    pub chapter_id: i64,
    pub last_page: i64,
    pub total_pages: i64,
    pub is_read: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OpenChapterPayload {
    pub comic_source_path: String,
    pub chapter_source_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SaveProgressPayload {
    pub chapter_id: i64,
    pub last_page: i64,
    pub total_pages: i64,
    pub is_read: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavePageBookmarkPayload {
    pub chapter_id: i64,
    pub page: i64,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PageTile {
    pub page_index: usize,
    pub tile_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrefetchTilesPayload {
    pub chapter_id: i64,
    pub tiles: Vec<PageTile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RenderPageTilePayload {
    pub chapter_id: i64,
    pub page_index: usize,
    pub tile_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedPage {
    pub bytes: Arc<Vec<u8>>,
    pub mime: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LibrarySourceStatus {
    pub configured: bool,
    pub path: String,
    pub exists: bool,
    pub is_dir: bool,
    pub readable: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct LibraryStorageStats {
    pub total_size_bytes: i64,
    pub comic_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SettingEntry {
    pub key: String,
    pub value_json: String,
}

struct LibraryListCache {
    library_path: String,
    entries: Arc<Vec<PathBuf>>,
    total_size_bytes: i64,
    comic_count: i64,
    updated_at: Instant,
}

struct ChapterDiscoveryCache {
    discovered: Vec<(String, String, String, i64)>,
    updated_at: Instant,
    /// Modified time of the comic's folder (or archive) when it was walked.
    /// Adding, removing or renaming a chapter changes it, so a cached
    /// discovery is only reused while it still matches.
    source_modified: Option<SystemTime>,
}

/// Modified time of the comic's folder or archive (one `stat`, never its
/// chapters), or None while it is too recent to trust. The kernel stamps
/// changes from a coarse clock, so a second change within the same tick
/// keeps the same time: a discovery taken right after a change is not
/// reused, the same way git treats racily clean index entries.
fn source_modified(comic_source_path: &str) -> Option<SystemTime> {
    let modified = fs::metadata(comic_source_path).ok()?.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    (age >= Duration::from_secs(1)).then_some(modified)
}

pub struct ComicRdCore {
    db_path: PathBuf,
    thumbnail_dir: PathBuf,
    conn: Mutex<Connection>,
    page_cache: PageCache,
    thumbnail_cache: ThumbnailCache,
    scan_state: Mutex<LibraryScanState>,
    library_list_cache: Mutex<Option<LibraryListCache>>,
    chapter_discovery_cache: Mutex<HashMap<String, ChapterDiscoveryCache>>,
    cancel_token: AtomicBool,
}

impl ComicRdCore {
    pub fn open(app_data_dir: impl AsRef<Path>) -> Result<Self, String> {
        let app_data_dir = app_data_dir.as_ref();
        fs::create_dir_all(app_data_dir)
            .map_err(|e| format!("failed creating app data dir: {e}"))?;
        let db_path = app_data_dir.join("comicrd.db");
        let thumbnail_dir = app_data_dir.join("thumbnails");
        let rar_session_base = app_data_dir.join("rar-sessions");
        copy_legacy_database_if_missing(app_data_dir, &db_path)?;
        let conn = open_database_file(&db_path)?;
        run_migrations(&conn)?;
        fs::create_dir_all(&thumbnail_dir)
            .map_err(|e| format!("failed creating thumbnail dir: {e}"))?;
        // Best-effort sweep of orphaned rar sessions (crash leftovers).
        // Live sessions re-extract on demand: the page cache starts empty,
        // so nothing can reference the swept dirs.
        let _ = fs::remove_dir_all(&rar_session_base);
        fs::create_dir_all(&rar_session_base)
            .map_err(|e| format!("failed creating rar session dir: {e}"))?;

        Ok(Self {
            db_path,
            thumbnail_dir,
            conn: Mutex::new(conn),
            page_cache: PageCache::with_rar_session_base(rar_session_base),
            thumbnail_cache: ThumbnailCache::default(),
            scan_state: Mutex::new(LibraryScanState::default()),
            library_list_cache: Mutex::new(None),
            chapter_discovery_cache: Mutex::new(HashMap::new()),
            cancel_token: AtomicBool::new(false),
        })
    }

    pub fn shutdown(&self) {
        self.cancel_token.store(true, Ordering::SeqCst);
        // Windows: TRUNCATE needs exclusive lock + fsync and can stall
        // close for seconds on NTFS/Defender. Use non-blocking PASSIVE
        // checkpoint so window destroy is not held hostage. WAL will be
        // recovered on next open; TRUNCATE is not required for correctness.
        if let Ok(conn) = self.conn.try_lock() {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
        }
    }

    pub fn get_comic_thumbnail(
        &self,
        source_path: &str,
        max_width: u32,
        max_height: u32,
    ) -> Result<Arc<Vec<u8>>, String> {
        if let Some(cached) = self.thumbnail_cache.get(source_path, max_width, max_height) {
            return Ok(cached);
        }

        if let Some(bytes) =
            read_disk_thumbnail(&self.thumbnail_dir, source_path, max_width, max_height)
        {
            let shared = Arc::new(bytes);
            self.thumbnail_cache
                .insert(source_path, max_width, max_height, Arc::clone(&shared))?;
            return Ok(shared);
        }

        let bytes = generate_thumbnail_bytes(source_path, max_width, max_height)?;
        if !bytes.is_empty() {
            match write_disk_thumbnail(
                &self.thumbnail_dir,
                source_path,
                max_width,
                max_height,
                &bytes,
            ) {
                Ok(()) => {
                    if let Err(e) = self
                        .thumbnail_cache
                        .record_disk_write(&self.thumbnail_dir, bytes.len() as u64)
                    {
                        eprintln!("failed trimming thumbnail disk cache: {e}");
                    }
                }
                Err(e) => eprintln!("failed writing thumbnail to disk cache: {e}"),
            }
            self.thumbnail_cache
                .insert(source_path, max_width, max_height, Arc::clone(&bytes))?;
        }
        Ok(bytes)
    }

    pub fn list_settings(&self) -> Result<Vec<SettingEntry>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        list_settings_conn(&conn)
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        get_setting_conn(&conn, key)
    }

    pub fn set_setting(&self, key: &str, value_json: &str) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        set_setting_conn(&conn, key, value_json)
    }

    pub fn check_library_source(&self) -> Result<LibrarySourceStatus, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        let path = get_library_source_setting(&conn).unwrap_or_default();
        Ok(library_source_status_for(&path))
    }

    pub fn list_library_comics_raw(
        &self,
        sort_by: SortBy,
        sort_dir: SortDir,
    ) -> Result<Vec<RawComic>, String> {
        let library_path = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| "db lock poisoned".to_string())?;
            get_library_source_setting(&conn)?
        };
        let base = Path::new(&library_path);
        if library_path.is_empty() || !base.exists() || !base.is_dir() {
            return Ok(Vec::new());
        }

        let entries = {
            let mut cache_guard = self
                .library_list_cache
                .lock()
                .map_err(|_| "library list cache lock poisoned".to_string())?;
            let needs_refresh = match &*cache_guard {
                Some(cached) => {
                    cached.library_path != library_path
                        || cached.updated_at.elapsed() > Duration::from_secs(30)
                }
                None => true,
            };
            if needs_refresh {
                let mut entries = WalkDir::new(base)
                    .min_depth(1)
                    .max_depth(1)
                    .into_iter()
                    .filter_map(|e| e.ok())
                    .map(|e| e.into_path())
                    .collect::<Vec<_>>();
                entries.sort();
                let shared = Arc::new(entries);
                *cache_guard = Some(LibraryListCache {
                    library_path: library_path.clone(),
                    entries: Arc::clone(&shared),
                    total_size_bytes: 0,
                    comic_count: 0,
                    updated_at: Instant::now(),
                });
                shared
            } else {
                Arc::clone(&cache_guard.as_ref().unwrap().entries)
            }
        };

        let mut comics = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| "db lock poisoned".to_string())?;
            let mut comics = Vec::new();
            comics_from_fs_entries(&conn, &library_path, &entries, &mut comics)?;
            comics
        };
        let total_size_bytes: i64 = comics.iter().map(|c| c.size_bytes).sum();
        let comic_count = comics.len() as i64;
        {
            let mut cache_guard = self
                .library_list_cache
                .lock()
                .map_err(|_| "library list cache lock poisoned".to_string())?;
            if let Some(cached) = cache_guard.as_mut() {
                if cached.library_path == library_path {
                    cached.total_size_bytes = total_size_bytes;
                    cached.comic_count = comic_count;
                }
            }
        }
        let direction = |ord: std::cmp::Ordering| match sort_dir {
            SortDir::Desc => ord.reverse(),
            SortDir::Asc => ord,
        };
        match sort_by {
            SortBy::FolderDate => {
                comics.sort_by(|a, b| direction(a.date_modified.cmp(&b.date_modified)));
            }
            SortBy::Name => {
                // Lowercase each title once instead of twice per comparison.
                let mut keyed: Vec<(String, RawComic)> = comics
                    .into_iter()
                    .map(|comic| (comic.title.to_lowercase(), comic))
                    .collect();
                keyed.sort_by(|a, b| direction(a.0.cmp(&b.0)));
                comics = keyed.into_iter().map(|(_, comic)| comic).collect();
            }
        }
        Ok(comics)
    }

    pub fn get_library_storage_stats(&self) -> Result<LibraryStorageStats, String> {
        {
            let cache_guard = self
                .library_list_cache
                .lock()
                .map_err(|_| "library list cache lock poisoned".to_string())?;
            if let Some(cached) = cache_guard.as_ref() {
                if cached.updated_at.elapsed() <= Duration::from_secs(30) {
                    return Ok(LibraryStorageStats {
                        total_size_bytes: cached.total_size_bytes,
                        comic_count: cached.comic_count,
                    });
                }
            }
        }
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        conn.query_row(
            "SELECT COALESCE(SUM(size_bytes), 0), COUNT(*) FROM comics",
            [],
            |row| {
                Ok(LibraryStorageStats {
                    total_size_bytes: row.get(0)?,
                    comic_count: row.get(1)?,
                })
            },
        )
        .map_err(|e| format!("failed querying library storage stats: {e}"))
    }

    pub fn add_library(&self, path: &str) -> Result<i64, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        add_library_conn(&conn, path)
    }

    pub fn list_libraries(&self) -> Result<Vec<Library>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        list_libraries_conn(&conn)
    }

    pub fn scan_libraries(&self) -> Result<ScanSummary, String> {
        self.mark_scan_started()?;
        let result = self.scan_libraries_now();
        self.mark_scan_finished(&result);
        self.clear_library_list_cache();
        self.clear_chapter_discovery_cache();
        result
    }

    fn scan_libraries_now(&self) -> Result<ScanSummary, String> {
        let libraries = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| "db lock poisoned".to_string())?;
            list_libraries_conn(&conn)?
        };

        let mut library_entries = Vec::new();
        let mut total_entries = 0usize;

        for lib in libraries {
            if self.cancel_token.load(Ordering::SeqCst) {
                break;
            }
            let base = Path::new(&lib.path);
            if !base.exists() || !base.is_dir() {
                continue;
            }

            let mut entries = WalkDir::new(base)
                .min_depth(1)
                .max_depth(1)
                .into_iter()
                .filter_map(|e| e.ok())
                .map(|e| e.into_path())
                .collect::<Vec<_>>();
            entries.sort();
            total_entries += entries.len();
            library_entries.push((lib.id, lib.path, entries));
        }

        let mut processed_entries = 0usize;
        let mut comic_count = 0usize;
        let mut chapter_count = 0usize;

        self.update_scan_progress(Some(ScanProgress {
            processed: 0,
            total: total_entries,
            current_path: String::new(),
        }));

        'libraries: for (lib_id, _, entries) in library_entries {
            for entry in &entries {
                if self.cancel_token.load(Ordering::SeqCst) {
                    break 'libraries;
                }
                // Filesystem work (chapter discovery, size measurement)
                // runs lock-free so the UI's DB calls interleave with the
                // scan; the DB is locked only for the batched snapshot
                // lookup and the short per-entry transaction.
                let Some(plan) = ScanEntryPlan::from_entry(entry) else {
                    continue;
                };
                let snapshots = {
                    let conn = self
                        .conn
                        .lock()
                        .map_err(|_| "db lock poisoned".to_string())?;
                    chapter_snapshots_by_source_paths(&conn, &plan.chapter_paths())?
                };
                let measured_sizes = plan.measure_changed_sizes(&snapshots);
                let (entry_comics, entry_chapters) = {
                    let mut conn = self
                        .conn
                        .lock()
                        .map_err(|_| "db lock poisoned".to_string())?;
                    apply_scan_entry(&mut conn, lib_id, &plan, &snapshots, &measured_sizes)?
                };
                comic_count += entry_comics;
                chapter_count += entry_chapters;
                processed_entries += 1;
                self.update_scan_progress(Some(ScanProgress {
                    processed: processed_entries,
                    total: total_entries,
                    current_path: plan.source_path().to_string(),
                }));
            }
        }

        Ok(ScanSummary {
            comics: comic_count,
            chapters: chapter_count,
        })
    }

    pub fn start_scan_libraries(self: &Arc<Self>) -> Result<bool, String> {
        {
            let mut state = self
                .scan_state
                .lock()
                .map_err(|_| "failed locking scan state".to_string())?;
            if state.running {
                return Ok(false);
            }
            state.running = true;
            state.started_at = Some(now_ts());
            state.finished_at = None;
            state.error = None;
        }

        let core = Arc::clone(self);
        thread::spawn(move || {
            let result = core.scan_libraries_now();
            core.mark_scan_finished(&result);
            core.clear_library_list_cache();
            core.clear_chapter_discovery_cache();
        });

        Ok(true)
    }

    pub fn get_library_scan_status(&self) -> LibraryScanStatus {
        match self.scan_state.lock() {
            Ok(state) => state.status(),
            Err(_) => LibraryScanStatus {
                running: false,
                started_at: None,
                finished_at: None,
                last_summary: None,
                progress: None,
                error: Some("scan state lock poisoned".to_string()),
            },
        }
    }

    pub fn cancel_scan_libraries(&self) -> Result<(), String> {
        self.cancel_token.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn update_scan_progress(&self, progress: Option<ScanProgress>) {
        if let Ok(mut state) = self.scan_state.lock() {
            state.progress = progress;
        }
    }

    fn mark_scan_started(&self) -> Result<(), String> {
        self.cancel_token.store(false, Ordering::SeqCst);
        let mut state = self
            .scan_state
            .lock()
            .map_err(|_| "failed locking scan state".to_string())?;
        state.running = true;
        state.started_at = Some(now_ts());
        state.finished_at = None;
        state.last_summary = None;
        state.progress = None;
        state.error = None;
        Ok(())
    }

    fn mark_scan_finished(&self, result: &Result<ScanSummary, String>) {
        self.cancel_token.store(false, Ordering::SeqCst);
        if let Ok(mut state) = self.scan_state.lock() {
            state.running = false;
            state.finished_at = Some(now_ts());
            state.progress = None;
            match result {
                Ok(summary) => {
                    state.last_summary = Some(summary.clone());
                    state.error = None;
                }
                Err(error) => {
                    state.error = Some(error.clone());
                }
            }
        }
    }

    pub fn list_comic_chapters_raw(
        &self,
        comic_source_path: &str,
    ) -> Result<Vec<RawChapter>, String> {
        let discovered = match self.get_cached_chapter_discovery(comic_source_path) {
            Some(cached) => cached,
            None => {
                // Taken before the walk: a chapter added while it runs leaves
                // a newer time behind, so the next listing walks again.
                let modified = source_modified(comic_source_path);
                let discovered = discover_chapter_entries_for_comic(comic_source_path)?;
                self.set_cached_chapter_discovery(comic_source_path, discovered.clone(), modified);
                discovered
            }
        };
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        list_comic_chapters_raw_conn_with_discovered(&conn, comic_source_path, &discovered)
    }

    pub fn open_chapter_for_reading(&self, payload: OpenChapterPayload) -> Result<i64, String> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        let result = open_chapter_for_reading_conn(&mut conn, payload);
        drop(conn);
        if result.is_ok() {
            self.clear_library_list_cache();
            self.clear_chapter_discovery_cache();
        }
        result
    }

    pub fn get_chapter_pages(&self, chapter_id: i64) -> Result<Vec<PageInfo>, String> {
        // Short scoped lock for the DB row; the slow listing (archive scans,
        // dimension probes, rar extraction) runs lock-free. Never hold the
        // DB mutex across IO.
        let (source_path, source_type) = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| "db lock poisoned".to_string())?;
            chapter_source(&conn, chapter_id)?
        };
        // Rar/cbr cannot probe headers without full extraction: the first
        // listing extracts once into a session dir and probes from disk.
        // Zip/cbz keep the cheap leading-bytes probe path.
        let pages = if matches!(source_type.as_str(), "cbr" | "rar") {
            let session = ensure_rar_session(&self.page_cache, chapter_id, &source_path)?;
            build_rar_session_page_list(&session.entries, &session.files)
        } else {
            build_page_list(&source_path, &source_type)?
        };
        {
            let conn = self
                .conn
                .lock()
                .map_err(|_| "db lock poisoned".to_string())?;
            update_chapter_page_count(&conn, chapter_id, &source_path, pages.len() as i64);
        }
        Ok(pages)
    }

    pub fn get_chapter_context(&self, chapter_id: i64) -> Result<Option<ChapterContext>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        get_chapter_context_conn(&conn, chapter_id)
    }

    pub fn save_progress(&self, payload: SaveProgressPayload) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        save_progress_conn(&conn, &payload)?;
        self.clear_library_list_cache();
        Ok(())
    }

    pub fn get_progress(&self, chapter_id: i64) -> Result<Option<ReadingProgress>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        get_progress_conn(&conn, chapter_id)
    }

    /// Tells the core which chapters the reader has open; tile renders and
    /// prefetches for any other chapter return at once. An empty list (the
    /// reader closed) drops everything still queued. Cheap: one small lock, so
    /// the bridge can call it synchronously, ahead of the queue it clears.
    pub fn set_reader_chapters(&self, chapter_ids: Vec<i64>) {
        self.page_cache.set_open_chapters(&chapter_ids);
    }

    pub fn render_page_tile(
        &self,
        payload: RenderPageTilePayload,
    ) -> Result<RenderedPage, String> {
        if !self.page_cache.is_chapter_open(payload.chapter_id) {
            return Err("chapter is no longer open in the reader".to_string());
        }
        // Short scoped lock for the DB row; IO + decode + encode run lock-free.
        let (source_path, source_type) = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| "db lock poisoned".to_string())?;
            chapter_source(&conn, payload.chapter_id)?
        };
        render_page_tile_conn(&self.page_cache, &source_path, &source_type, payload)
    }

    pub fn prefetch_tiles(&self, payload: PrefetchTilesPayload) -> Result<(), String> {
        // Background work: nobody waits on a dropped prefetch, so it is no error.
        if !self.page_cache.is_chapter_open(payload.chapter_id) {
            return Ok(());
        }
        // Resolve once: all tiles in a payload belong to one chapter.
        let (source_path, source_type) = {
            let conn = self
                .conn
                .lock()
                .map_err(|_| "db lock poisoned".to_string())?;
            chapter_source(&conn, payload.chapter_id)?
        };
        // Group by page in first-appearance order: one decode serves every
        // missed tile of the page (single renders stay lazy per tile).
        let mut pages: Vec<(usize, Vec<usize>)> = Vec::new();
        for tile in &payload.tiles {
            match pages.iter_mut().find(|(page, _)| *page == tile.page_index) {
                Some((_, wanted)) => wanted.push(tile.tile_index),
                None => pages.push((tile.page_index, vec![tile.tile_index])),
            }
        }
        for (page_index, tile_indices) in pages {
            // The reader may close or move on while a batch is still running.
            if !self.page_cache.is_chapter_open(payload.chapter_id) {
                return Ok(());
            }
            prefetch_page_tiles_conn(
                &self.page_cache,
                &source_path,
                &source_type,
                payload.chapter_id,
                page_index,
                &tile_indices,
            )?;
        }
        Ok(())
    }

    pub fn evict_chapter_pages(&self, chapter_id: i64, keep_pages: Vec<usize>) {
        self.page_cache.evict_except(chapter_id, &keep_pages);
    }

    #[doc(hidden)]
    pub fn cache_stats_for_test(&self) -> CacheStats {
        self.page_cache.stats()
    }

    pub fn purge_caches(&self) {
        self.clear_library_list_cache();
        self.clear_chapter_discovery_cache();
    }

    pub fn database_size_bytes(&self) -> i64 {
        database_size_bytes_on_disk(&self.db_path)
    }

    pub fn optimize_database(&self) -> Result<OptimizeDatabaseResult, String> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        let result = optimize_database_conn(
            &mut conn,
            &self.db_path,
            &self.thumbnail_dir,
        )?;
        drop(conn);
        // Deleting rows changes library counts and chapter availability.
        self.clear_library_list_cache();
        self.clear_chapter_discovery_cache();
        // The orphan purge removed cover files; re-measure on next write.
        self.thumbnail_cache.forget_disk_usage();
        Ok(result)
    }

    fn clear_library_list_cache(&self) {
        if let Ok(mut cache) = self.library_list_cache.lock() {
            *cache = None;
        }
    }

    fn get_cached_chapter_discovery(
        &self,
        comic_source_path: &str,
    ) -> Option<Vec<(String, String, String, i64)>> {
        let cache = self.chapter_discovery_cache.lock().ok()?;
        let cached = cache.get(comic_source_path)?;
        if cached.updated_at.elapsed() > Duration::from_secs(60)
            || cached.source_modified.is_none()
            || cached.source_modified != source_modified(comic_source_path)
        {
            return None;
        }
        Some(cached.discovered.clone())
    }

    fn set_cached_chapter_discovery(
        &self,
        comic_source_path: &str,
        discovered: Vec<(String, String, String, i64)>,
        source_modified: Option<SystemTime>,
    ) {
        if let Ok(mut cache) = self.chapter_discovery_cache.lock() {
            cache.insert(
                comic_source_path.to_string(),
                ChapterDiscoveryCache {
                    discovered,
                    updated_at: Instant::now(),
                    source_modified,
                },
            );
        }
    }

    fn clear_chapter_discovery_cache(&self) {
        if let Ok(mut cache) = self.chapter_discovery_cache.lock() {
            cache.clear();
        }
    }

    /// Bookmarks a page and, in the same transaction, its chapter: a marked
    /// page should also show up in the comic's chapter bookmarks. Removing
    /// the page bookmark leaves the chapter bookmark alone.
    pub fn add_page_bookmark(&self, payload: SavePageBookmarkPayload) -> Result<i64, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| format!("failed starting bookmark transaction: {e}"))?;
        let chapter_id = payload.chapter_id;
        let id = add_page_bookmark_conn(&tx, payload)?;
        bookmark_chapter_by_id_conn(&tx, chapter_id)?;
        tx.commit()
            .map_err(|e| format!("failed saving bookmark: {e}"))?;
        Ok(id)
    }

    pub fn remove_page_bookmark(&self, bookmark_id: i64) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        remove_page_bookmark_conn(&conn, bookmark_id)?;
        Ok(())
    }

    pub fn list_page_bookmarks(&self, chapter_id: i64) -> Result<Vec<PageBookmark>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        list_page_bookmarks_conn(&conn, chapter_id)
    }

    pub fn list_favorites(&self) -> Result<Vec<Favorite>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        list_favorites_conn(&conn)
    }

    pub fn add_favorite(&self, comic_source_path: &str) -> Result<i64, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        let id = add_favorite_conn(&conn, comic_source_path)?;
        Ok(id)
    }

    pub fn remove_favorite(&self, comic_source_path: &str) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        remove_favorite_conn(&conn, comic_source_path)?;
        Ok(())
    }

    pub fn is_favorited(&self, comic_source_path: &str) -> Result<bool, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        is_favorited_conn(&conn, comic_source_path)
    }

    pub fn add_bookmark(
        &self,
        chapter_source_path: &str,
        comic_source_path: &str,
    ) -> Result<i64, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        add_bookmark_conn(&conn, chapter_source_path, comic_source_path)
    }

    pub fn remove_bookmark(&self, chapter_source_path: &str) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        remove_bookmark_conn(&conn, chapter_source_path)
    }

    pub fn list_bookmarks(&self, comic_source_path: &str) -> Result<Vec<String>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        list_bookmarks_conn(&conn, comic_source_path)
    }

    pub fn list_reading_history(&self) -> Result<Vec<ReadingHistoryEntry>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        list_reading_history_conn(&conn)
    }

    pub fn list_comics_with_progress(&self) -> Result<Vec<String>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        list_comics_with_progress_conn(&conn)
    }

    pub fn export_database_backup(&self, output_path: impl AsRef<Path>) -> Result<(), String> {
        let output_path = output_path.as_ref();
        if output_path.as_os_str().is_empty() {
            return Err("output path is empty".to_string());
        }

        {
            let conn = self
                .conn
                .lock()
                .map_err(|_| "db lock poisoned".to_string())?;
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(FULL);");
        }

        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed creating backup directory: {e}"))?;
        }
        if output_path.exists() {
            fs::remove_file(output_path)
                .map_err(|e| format!("failed replacing existing backup file: {e}"))?;
        }

        let db_bytes =
            fs::read(&self.db_path).map_err(|e| format!("failed reading database file: {e}"))?;
        let zip_file =
            fs::File::create(output_path).map_err(|e| format!("failed creating zip file: {e}"))?;
        let mut zip = zip::ZipWriter::new(zip_file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("comicrd.db", options)
            .map_err(|e| format!("failed starting zip entry: {e}"))?;
        use std::io::Write;
        zip.write_all(&db_bytes)
            .map_err(|e| format!("failed writing db to zip: {e}"))?;
        zip.finish()
            .map_err(|e| format!("failed finishing zip: {e}"))?;
        Ok(())
    }

    pub fn import_database_backup(&self, input_path: impl AsRef<Path>) -> Result<(), String> {
        let input_path = input_path.as_ref();
        if input_path.as_os_str().is_empty() {
            return Err("input path is empty".to_string());
        }
        if !input_path.exists() || !input_path.is_file() {
            return Err("backup file not found".to_string());
        }

        let temp_dir = std::env::temp_dir().join(format!("comicrd-import-{}", now_ts()));
        fs::create_dir_all(&temp_dir).map_err(|e| format!("failed creating temp dir: {e}"))?;
        let db_bytes = if is_zip_file(input_path) {
            extract_db_from_zip(input_path)?
        } else {
            fs::read(input_path).map_err(|e| format!("failed reading backup file: {e}"))?
        };
        let temp_db_path = temp_dir.join("comicrd.db");
        fs::write(&temp_db_path, &db_bytes).map_err(|e| format!("failed writing temp db: {e}"))?;

        let mut conn_guard = self
            .conn
            .lock()
            .map_err(|_| "db lock poisoned".to_string())?;
        let backup_path = self
            .db_path
            .with_extension(format!("db.pre-import-{}", now_ts()));
        if self.db_path.exists() {
            let _ = conn_guard.execute_batch("PRAGMA wal_checkpoint(FULL);");
            fs::copy(&self.db_path, &backup_path)
                .map_err(|e| format!("failed creating pre-import backup: {e}"))?;
        }

        let replacement_conn = Connection::open_in_memory()
            .map_err(|e| format!("failed opening temporary db: {e}"))?;
        let old_conn = std::mem::replace(&mut *conn_guard, replacement_conn);
        drop(old_conn);

        if self.db_path.exists() {
            fs::remove_file(&self.db_path)
                .map_err(|e| format!("failed replacing database file: {e}"))?;
        }
        remove_sqlite_sidecars(&self.db_path);

        fs::copy(&temp_db_path, &self.db_path)
            .map_err(|e| format!("failed importing backup file: {e}"))?;
        let imported_conn = open_database_file(&self.db_path)
            .map_err(|e| format!("failed opening imported db: {e}"))?;
        run_migrations(&imported_conn)?;
        *conn_guard = imported_conn;
        self.clear_library_list_cache();
        self.clear_chapter_discovery_cache();
        let _ = fs::remove_dir_all(&temp_dir);
        Ok(())
    }
}

fn is_zip_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    ext == "zip"
}

fn extract_db_from_zip(zip_path: &Path) -> Result<Vec<u8>, String> {
    let file = fs::File::open(zip_path).map_err(|e| format!("failed opening zip file: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("failed reading zip archive: {e}"))?;
    let mut entry = archive
        .by_name("comicrd.db")
        .map_err(|_| "comicrd.db not found in zip archive".to_string())?;
    let mut bytes = Vec::new();
    use std::io::Read;
    entry
        .read_to_end(&mut bytes)
        .map_err(|e| format!("failed reading db from zip: {e}"))?;
    Ok(bytes)
}
