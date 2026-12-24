//! The data side of ComicRD: the library on disk, the database, archives and
//! images. No UI in here, and nothing that knows about one.
//!
//! [`ComicRdCore`] is the way in. It is opened once and shared between
//! threads; every module adds the calls of its own subject to it. Paths go in
//! and out as absolute paths, the database names things by keys (`db/keys.rs`).

mod archive;
mod comic;
mod db;
mod imaging;
mod library;
mod maintenance;
mod model;
mod reading;
mod settings;

pub use archive::page_source::CacheStats;
pub use comic::info::{ComicInfo, ComicMeta};
pub use comic::resume::resume_chapter;
pub use db::key_migration::KeyMigrationReport;
pub use library::watch::{LibraryChange, LibraryChangeCallback};
pub use model::*;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::Connection;

use crate::archive::page_source::PageCache;
use crate::comic::chapters::ChapterDiscoveryCache;
use crate::db::key_migration::migrate_to_keys;
use crate::db::open_database_file;
use crate::db::schema::run_migrations;
use crate::imaging::thumbnail::ThumbnailCache;
use crate::library::listing::LibraryListCache;
use crate::library::scan::LibraryScanState;
use crate::library::watch::LibraryWatch;

pub struct ComicRdCore {
    db_path: PathBuf,
    thumbnail_dir: PathBuf,
    conn: Mutex<Connection>,
    page_cache: PageCache,
    thumbnail_cache: ThumbnailCache,
    scan_state: Mutex<LibraryScanState>,
    // Shared with the library watcher's thread, which clears them.
    library_list_cache: Arc<Mutex<Option<LibraryListCache>>>,
    chapter_discovery_cache: Arc<Mutex<HashMap<String, ChapterDiscoveryCache>>>,
    cancel_token: AtomicBool,
    /// Who hears about library changes, and the watch reporting them; the
    /// watch is started again whenever the library folder changes.
    library_change_callback: Mutex<Option<LibraryChangeCallback>>,
    library_watch: Mutex<Option<LibraryWatch>>,
    /// What the change from absolute paths to keys did, when this opening of
    /// the database was the one to make it.
    key_migration: Option<KeyMigrationReport>,
}

impl ComicRdCore {
    /// Opens the data folder, creating it and bringing an older database up
    /// to date as needed.
    pub fn open(app_data_dir: impl AsRef<Path>) -> Result<Self, String> {
        let app_data_dir = app_data_dir.as_ref();
        fs::create_dir_all(app_data_dir)
            .map_err(|e| format!("failed creating app data dir: {e}"))?;
        let db_path = app_data_dir.join("comicrd.db");
        let thumbnail_dir = app_data_dir.join("thumbnails");
        let session_base = app_data_dir.join("rar-sessions");
        let mut conn = open_database_file(&db_path)?;
        run_migrations(&conn)?;
        let key_migration = migrate_to_keys(&mut conn, Some(&db_path))?;
        fs::create_dir_all(&thumbnail_dir)
            .map_err(|e| format!("failed creating thumbnail dir: {e}"))?;
        // Best-effort sweep of extracted chapters a crash left behind.
        // Live sessions re-extract on demand: the page cache starts empty,
        // so nothing can reference the swept dirs.
        let _ = fs::remove_dir_all(&session_base);
        fs::create_dir_all(&session_base)
            .map_err(|e| format!("failed creating session dir: {e}"))?;

        Ok(Self {
            db_path,
            thumbnail_dir,
            conn: Mutex::new(conn),
            page_cache: PageCache::with_session_base(session_base),
            thumbnail_cache: ThumbnailCache::default(),
            scan_state: Mutex::new(LibraryScanState::default()),
            library_list_cache: Arc::new(Mutex::new(None)),
            chapter_discovery_cache: Arc::new(Mutex::new(HashMap::new())),
            cancel_token: AtomicBool::new(false),
            library_change_callback: Mutex::new(None),
            library_watch: Mutex::new(None),
            key_migration,
        })
    }

    /// The database, for as short as possible: file access, decoding and
    /// archive scans never run while it is held.
    pub(crate) fn db(&self) -> Result<MutexGuard<'_, Connection>, String> {
        self.conn.lock().map_err(|_| "db lock poisoned".to_string())
    }

    /// Stops a running scan and tidies the database log up, without waiting
    /// for either.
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

    #[doc(hidden)]
    pub fn cache_stats_for_test(&self) -> CacheStats {
        self.page_cache.stats()
    }

    #[doc(hidden)]
    pub fn key_migration_for_test(&self) -> Option<&KeyMigrationReport> {
        self.key_migration.as_ref()
    }

    /// Forgets the listings kept in memory, for a refresh asked for by hand.
    pub fn purge_caches(&self) {
        self.clear_library_list_cache();
        self.clear_chapter_discovery_cache();
    }
}
