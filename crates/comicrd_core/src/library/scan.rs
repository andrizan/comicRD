//! The deep walk over a library that stores every comic and chapter.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;

use rusqlite::{Connection, params};

use crate::ComicRdCore;
use crate::archive::{chapter_size_bytes, is_archive, source_type_for_path};
use crate::comic::chapters::{comic_title_for_path, discover_chapter_entries_from_comic_dir};
use crate::comic::relink::{MissingComics, Renames, names_at_hand, stored_chapters};
use crate::comic::store::{ChapterUpsert, upsert_chapter, upsert_comic};
use crate::db::keys::{Key, LibraryRoot};
use crate::db::{file_modified_ts, now_ts};
use crate::library::{available_library_roots, library_entries, library_root, list_libraries_conn};
use crate::model::{LibraryScanStatus, ScanProgress, ScanSummary};

#[derive(Debug, Default)]
pub(crate) struct LibraryScanState {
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

/// Filesystem half of scanning one top-level library entry: everything that
/// touches disk, gathered before any DB lock is taken so a long scan never
/// blocks the UI's DB calls. Keys are relative to the library being scanned.
pub(crate) enum ScanEntryPlan {
    Folder {
        title: String,
        source_path: String,
        key: Key,
        modified_at: i64,
        chapters: Vec<DiscoveredChapter>,
    },
    Archive {
        title: String,
        source_path: String,
        key: Key,
        source_type: String,
        modified_at: i64,
        size_bytes: i64,
    },
}

pub(crate) struct DiscoveredChapter {
    pub(crate) title: String,
    pub(crate) source_path: String,
    pub(crate) key: Key,
    pub(crate) source_type: String,
    pub(crate) index: i64,
    pub(crate) modified_at: i64,
}

/// `(page_count, date_modified, size_bytes, chapter_index)` as stored.
pub(crate) type ChapterSnapshot = (i64, i64, i64, i64);

/// Placeholders per `IN (...)` snapshot query (SQLite allows 32766).
const SNAPSHOT_QUERY_CHUNK: usize = 500;

impl ScanEntryPlan {
    /// None for entries that are neither a comic folder nor an archive.
    pub(crate) fn from_entry(root: &LibraryRoot, entry: &Path) -> Option<Self> {
        let key = root.key_of(&entry.to_string_lossy())?;
        if entry.is_dir() {
            let chapters = discover_chapter_entries_from_comic_dir(entry)
                .into_iter()
                .filter_map(|chapter| {
                    Some(DiscoveredChapter {
                        modified_at: file_modified_ts(Path::new(&chapter.source_path)),
                        key: root.key_of(&chapter.source_path)?,
                        title: chapter.title,
                        source_path: chapter.source_path,
                        source_type: chapter.source_type,
                        index: chapter.index,
                    })
                })
                .collect();
            return Some(Self::Folder {
                title: comic_title_for_path(entry),
                source_path: entry.to_string_lossy().to_string(),
                key,
                modified_at: file_modified_ts(entry),
                chapters,
            });
        }
        if entry.is_file() && is_archive(entry) {
            let source_type = source_type_for_path(entry);
            let size_bytes = chapter_size_bytes(entry, &source_type);
            return Some(Self::Archive {
                title: comic_title_for_path(entry),
                source_path: entry.to_string_lossy().to_string(),
                key,
                source_type,
                modified_at: file_modified_ts(entry),
                size_bytes,
            });
        }
        None
    }

    pub(crate) fn source_path(&self) -> &str {
        match self {
            Self::Folder { source_path, .. } | Self::Archive { source_path, .. } => source_path,
        }
    }

    pub(crate) fn key(&self) -> &Key {
        match self {
            Self::Folder { key, .. } | Self::Archive { key, .. } => key,
        }
    }

    fn source_type(&self) -> &str {
        match self {
            Self::Folder { .. } => "folder",
            Self::Archive { source_type, .. } => source_type,
        }
    }

    /// Keys of the chapters whose stored snapshot decides what gets rewritten.
    pub(crate) fn chapter_keys(&self) -> Vec<Key> {
        match self {
            Self::Folder { chapters, .. } => chapters.iter().map(|c| c.key.clone()).collect(),
            Self::Archive { key, .. } => vec![key.clone()],
        }
    }

    pub(crate) fn chapter_paths(&self) -> Vec<String> {
        match self {
            Self::Folder { chapters, .. } => {
                chapters.iter().map(|c| c.source_path.clone()).collect()
            }
            Self::Archive { source_path, .. } => vec![source_path.clone()],
        }
    }

    /// Sizes that must be measured on disk: chapters with no snapshot or a
    /// changed one (unchanged chapters reuse the stored size). Lock-free.
    pub(crate) fn measure_changed_sizes(
        &self,
        snapshots: &HashMap<Key, ChapterSnapshot>,
    ) -> HashMap<Key, i64> {
        let Self::Folder { chapters, .. } = self else {
            return HashMap::new();
        };
        chapters
            .iter()
            .filter(|chapter| !chapter.snapshot_matches(snapshots))
            .map(|chapter| {
                (
                    chapter.key.clone(),
                    chapter_size_bytes(Path::new(&chapter.source_path), &chapter.source_type),
                )
            })
            .collect()
    }
}

impl DiscoveredChapter {
    /// Stored row still describes this chapter: same mtime and position.
    fn snapshot_matches(&self, snapshots: &HashMap<Key, ChapterSnapshot>) -> bool {
        matches!(
            snapshots.get(&self.key),
            Some(&(_, cached_modified_at, _, cached_index))
                if cached_modified_at == self.modified_at && cached_index == self.index
        )
    }
}

impl ComicRdCore {
    pub fn scan_libraries(&self) -> Result<ScanSummary, String> {
        self.mark_scan_started()?;
        let result = self.scan_libraries_now();
        self.mark_scan_finished(&result);
        self.clear_library_list_cache();
        self.clear_chapter_discovery_cache();
        result
    }

    pub(crate) fn scan_libraries_now(&self) -> Result<ScanSummary, String> {
        let (mut libraries, current) = {
            let conn = self.db()?;
            (list_libraries_conn(&conn)?, library_root(&conn).ok())
        };
        // A comic that two library folders have is one comic to the database:
        // it is scanned in the first of them, and the folder in use comes
        // first. Chapters only the other folder has would else show up in it.
        libraries.sort_by_key(|lib| {
            !current
                .as_ref()
                .is_some_and(|root| root.is_same_folder(&lib.path))
        });

        // Comics whose name is gone, for the scan to find under a new one. All
        // looked up here: a scan of a new library asks for every comic in it.
        let mut missing = MissingComics::default();
        if let Some(names) = names_at_hand(&available_library_roots(&libraries, current)) {
            let conn = self.db()?;
            missing = MissingComics::find(&conn, &names)?;
        }

        let mut scanned_libraries = Vec::new();
        let mut total_entries = 0usize;
        let mut seen = std::collections::HashSet::new();

        for lib in libraries {
            if self.cancel_token.load(Ordering::SeqCst) {
                break;
            }
            let Some(root) = LibraryRoot::new(lib.path) else {
                continue;
            };
            let base = Path::new(root.as_str());
            if !base.exists() || !base.is_dir() {
                continue;
            }

            let mut entries = library_entries(base);
            entries.retain(|entry| {
                root.key_of(&entry.to_string_lossy())
                    .is_some_and(|key| seen.insert(key))
            });
            total_entries += entries.len();
            scanned_libraries.push((lib.id, root, entries));
        }

        let mut processed_entries = 0usize;
        let mut comic_count = 0usize;
        let mut chapter_count = 0usize;

        self.update_scan_progress(Some(ScanProgress {
            processed: 0,
            total: total_entries,
            current_path: String::new(),
        }));

        'libraries: for (lib_id, root, entries) in scanned_libraries {
            for entry in &entries {
                if self.cancel_token.load(Ordering::SeqCst) {
                    break 'libraries;
                }
                // Filesystem work (chapter discovery, size measurement)
                // runs lock-free so the UI's DB calls interleave with the
                // scan; the DB is locked only for the batched snapshot
                // lookup and the short per-entry transaction.
                let Some(plan) = ScanEntryPlan::from_entry(&root, entry) else {
                    continue;
                };
                let snapshots = {
                    let conn = self.db()?;
                    chapter_snapshots(&conn, &plan.chapter_keys())?
                };
                let measured_sizes = plan.measure_changed_sizes(&snapshots);
                let (entry_comics, entry_chapters) = {
                    let mut conn = self.db()?;
                    apply_scan_entry(
                        &mut conn,
                        lib_id,
                        &plan,
                        &snapshots,
                        &measured_sizes,
                        &mut missing,
                    )?
                };
                let chapter_paths = plan.chapter_paths();
                self.forget_loose_pages(&root, plan.source_path(), &chapter_paths)?;
                // Metadata never fails a scan.
                let _ = self.refresh_comic_info_with(&root, plan.source_path(), &chapter_paths);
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

    pub(crate) fn update_scan_progress(&self, progress: Option<ScanProgress>) {
        if let Ok(mut state) = self.scan_state.lock() {
            state.progress = progress;
        }
    }

    pub(crate) fn mark_scan_started(&self) -> Result<(), String> {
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

    pub(crate) fn mark_scan_finished(&self, result: &Result<ScanSummary, String>) {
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
}

/// Stored snapshots for many chapters in a few batched queries.
pub(crate) fn chapter_snapshots(
    conn: &Connection,
    chapters: &[Key],
) -> Result<HashMap<Key, ChapterSnapshot>, String> {
    let mut snapshots = HashMap::with_capacity(chapters.len());
    for chunk in chapters.chunks(SNAPSHOT_QUERY_CHUNK) {
        let placeholders: String = (1..=chunk.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let query = format!(
            "SELECT source_path, page_count, date_modified, size_bytes, chapter_index FROM chapters WHERE source_path IN ({placeholders})"
        );
        let mut stmt = conn
            .prepare(&query)
            .map_err(|e| format!("failed preparing chapter snapshot query: {e}"))?;
        let params: Vec<&dyn rusqlite::types::ToSql> = chunk
            .iter()
            .map(|key| key as &dyn rusqlite::types::ToSql)
            .collect();
        let rows = stmt
            .query_map(params.as_slice(), |row| {
                Ok((
                    row.get::<_, Key>(0)?,
                    (
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, i64>(4)?,
                    ),
                ))
            })
            .map_err(|e| format!("failed querying chapter snapshots: {e}"))?;
        for row in rows {
            let (key, snapshot) =
                row.map_err(|e| format!("failed reading chapter snapshot: {e}"))?;
            snapshots.insert(key, snapshot);
        }
    }
    Ok(snapshots)
}

/// DB half of one entry: upsert the comic and its changed chapters in one
/// short transaction. Returns `(comics, chapters)` counting every discovered
/// chapter, rewritten or not, like the previous scan. A comic or chapter that
/// turns out to be one of `missing`, or gone from the comic, takes its row
/// over (see relink.rs).
pub(crate) fn apply_scan_entry(
    conn: &mut Connection,
    library_id: i64,
    plan: &ScanEntryPlan,
    snapshots: &HashMap<Key, ChapterSnapshot>,
    measured_sizes: &HashMap<Key, i64>,
    missing: &mut MissingComics,
) -> Result<(usize, usize), String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("failed opening scan transaction: {e}"))?;
    let chapter_keys = plan.chapter_keys();
    let has_new_chapters = chapter_keys.iter().any(|key| !snapshots.contains_key(key));
    let mut renamed = false;
    if has_new_chapters {
        renamed = Renames::find(
            plan.key(),
            plan.source_type(),
            &chapter_keys,
            stored_chapters(&tx, plan.key())?,
            missing,
            &mut |key| match plan {
                ScanEntryPlan::Folder { .. } => measured_sizes.get(key).copied().unwrap_or(0),
                ScanEntryPlan::Archive { size_bytes, .. } => *size_bytes,
            },
        )
        .apply(&tx, plan.key())?;
    }
    // A renamed chapter has a page count to keep, but is not in `snapshots`:
    // it gets rewritten below, its title is new.
    let renamed_snapshots = if renamed {
        Some(chapter_snapshots(&tx, &chapter_keys)?)
    } else {
        None
    };
    let stored = renamed_snapshots.as_ref().unwrap_or(snapshots);
    let counts = match plan {
        ScanEntryPlan::Folder {
            title,
            key,
            modified_at,
            chapters,
            ..
        } => {
            let comic_id = upsert_comic(&tx, library_id, title, key, "folder", *modified_at)?;
            let mut total_size_bytes: i64 = 0;
            for chapter in chapters {
                let snapshot = snapshots.get(&chapter.key);
                if chapter.snapshot_matches(snapshots) {
                    let (_, _, cached_size, _) = snapshot.expect("matching snapshot exists");
                    total_size_bytes = total_size_bytes.saturating_add(*cached_size);
                    continue;
                }
                let cached_page_count = stored
                    .get(&chapter.key)
                    .map(|(page_count, _, _, _)| *page_count)
                    .unwrap_or(0);
                // Measured lock-free beforehand; the fallback only runs if
                // a caller skipped `measure_changed_sizes`.
                let chapter_size = measured_sizes
                    .get(&chapter.key)
                    .copied()
                    .unwrap_or_else(|| {
                        chapter_size_bytes(Path::new(&chapter.source_path), &chapter.source_type)
                    });
                total_size_bytes = total_size_bytes.saturating_add(chapter_size);
                upsert_chapter(
                    &tx,
                    ChapterUpsert {
                        comic_id,
                        title: &chapter.title,
                        chapter_index: chapter.index,
                        key: &chapter.key,
                        source_type: &chapter.source_type,
                        page_count: cached_page_count.max(0) as usize,
                        date_modified: chapter.modified_at,
                        size_bytes: chapter_size,
                    },
                )?;
            }
            tx.execute(
                "UPDATE comics SET size_bytes = ?1 WHERE id = ?2",
                params![total_size_bytes, comic_id],
            )
            .map_err(|e| format!("failed updating comic size_bytes: {e}"))?;
            (1, chapters.len())
        }
        ScanEntryPlan::Archive {
            title,
            key,
            source_type,
            modified_at,
            size_bytes,
            ..
        } => {
            let comic_id = upsert_comic(&tx, library_id, title, key, source_type, *modified_at)?;
            let snapshot = snapshots.get(key);
            let unchanged = matches!(
                snapshot,
                Some(&(_, cached_modified_at, _, cached_index))
                    if cached_modified_at == *modified_at && cached_index == 1
            );
            if !unchanged {
                let cached_page_count = stored
                    .get(key)
                    .map(|(page_count, _, _, _)| *page_count)
                    .unwrap_or(0);
                upsert_chapter(
                    &tx,
                    ChapterUpsert {
                        comic_id,
                        title: "Chapter 1",
                        chapter_index: 1,
                        key,
                        source_type,
                        page_count: cached_page_count.max(0) as usize,
                        date_modified: *modified_at,
                        size_bytes: *size_bytes,
                    },
                )?;
            }
            tx.execute(
                "UPDATE comics SET size_bytes = ?1 WHERE id = ?2",
                params![*size_bytes, comic_id],
            )
            .map_err(|e| format!("failed updating archive comic size_bytes: {e}"))?;
            (1, 1)
        }
    };
    tx.commit()
        .map_err(|e| format!("failed committing scan transaction: {e}"))?;
    Ok(counts)
}
