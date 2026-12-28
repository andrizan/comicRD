//! The library page: what is in the folder, with what is stored about it.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::ComicRdCore;
use crate::archive::{is_archive, source_type_for_path};
use crate::comic::info::load_genres;
use crate::db::file_modified_ts;
use crate::db::keys::{Key, LibraryRoot};
use crate::library::{last_listing, library_entries, library_root};
use crate::model::{RawComic, SortBy, SortDir};

pub(crate) struct LibraryListCache {
    library_path: String,
    entries: Arc<Vec<ListedEntry>>,
    updated_at: Instant,
}

/// What the disk says about one comic of the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ListedEntry {
    /// The name in the library folder.
    name: String,
    /// "folder", or the kind of archive.
    source_type: String,
    date_modified: i64,
    /// Of an archive. How large a folder is only the database knows.
    size_bytes: i64,
}

impl ListedEntry {
    /// `None` for what is not a comic.
    fn read(entry: &Path) -> Option<Self> {
        let meta = fs::metadata(entry).ok()?;
        if !meta.is_dir() && !(meta.is_file() && is_archive(entry)) {
            return None;
        }
        Some(Self {
            name: entry.file_name()?.to_string_lossy().into_owned(),
            source_type: source_type_for_path(entry),
            date_modified: file_modified_ts(entry),
            size_bytes: if meta.is_dir() { 0 } else { meta.len() as i64 },
        })
    }

    fn is_folder(&self) -> bool {
        self.source_type == "folder"
    }

    fn title(&self) -> String {
        let stem = Path::new(&self.name).file_stem();
        match stem.and_then(|stem| stem.to_str()) {
            Some(stem) if !self.is_folder() => stem.to_string(),
            _ => self.name.clone(),
        }
    }
}

impl ComicRdCore {
    pub fn list_library_comics_raw(
        &self,
        sort_by: SortBy,
        sort_dir: SortDir,
    ) -> Result<Vec<RawComic>, String> {
        let root = {
            let conn = self.db()?;
            library_root(&conn)?
        };
        let library_path = root.as_str();
        let base = Path::new(library_path);
        if !base.exists() || !base.is_dir() {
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
                let shared: Arc<Vec<_>> = Arc::new(
                    library_entries(base)
                        .iter()
                        .filter_map(|entry| ListedEntry::read(entry))
                        .collect(),
                );
                last_listing::store(&self.last_listing_file, library_path, &shared);
                *cache_guard = Some(LibraryListCache {
                    library_path: library_path.to_string(),
                    entries: Arc::clone(&shared),
                    updated_at: Instant::now(),
                });
                shared
            } else {
                Arc::clone(&cache_guard.as_ref().unwrap().entries)
            }
        };

        // Everything about the disk is known by now: a cold hard disk takes
        // seconds, and nothing else could use the database meanwhile.
        let comics = comics_from_entries(&*self.db()?, &root, &entries)?;
        Ok(sorted(comics, sort_by, sort_dir))
    }

    /// The listing of the last time, with today's progress and without
    /// touching the disk the library is on: something to show until
    /// [`Self::list_library_comics_raw`] has read it. `None` when there is
    /// none for the library in use.
    pub fn last_library_comics(
        &self,
        sort_by: SortBy,
        sort_dir: SortDir,
    ) -> Result<Option<Vec<RawComic>>, String> {
        let Ok(root) = library_root(&*self.db()?) else {
            return Ok(None);
        };
        let Some(entries) = last_listing::load(&self.last_listing_file, root.as_str()) else {
            return Ok(None);
        };
        let comics = comics_from_entries(&*self.db()?, &root, &entries)?;
        Ok(Some(sorted(comics, sort_by, sort_dir)))
    }

    pub(crate) fn clear_library_list_cache(&self) {
        if let Ok(mut cache) = self.library_list_cache.lock() {
            *cache = None;
        }
    }
}

fn sorted(mut comics: Vec<RawComic>, sort_by: SortBy, sort_dir: SortDir) -> Vec<RawComic> {
    let direction = |ord: std::cmp::Ordering| match sort_dir {
        SortDir::Desc => ord.reverse(),
        SortDir::Asc => ord,
    };
    match sort_by {
        SortBy::FolderDate => {
            comics.sort_by(|a, b| direction(a.date_modified.cmp(&b.date_modified)));
            comics
        }
        SortBy::Size => {
            comics.sort_by(|a, b| direction(a.size_bytes.cmp(&b.size_bytes)));
            comics
        }
        SortBy::Name => {
            // Lowercase each title once instead of twice per comparison.
            let mut keyed: Vec<(String, RawComic)> = comics
                .into_iter()
                .map(|comic| (comic.title.to_lowercase(), comic))
                .collect();
            keyed.sort_by(|a, b| direction(a.0.cmp(&b.0)));
            keyed.into_iter().map(|(_, comic)| comic).collect()
        }
    }
}

/// Adds what the database knows about each entry. No file access in here: the
/// database is held.
fn comics_from_entries(
    conn: &Connection,
    root: &LibraryRoot,
    entries: &[ListedEntry],
) -> Result<Vec<RawComic>, String> {
    let base = Path::new(root.as_str());
    let mut listed = Vec::with_capacity(entries.len());
    let mut folder_keys = Vec::new();
    let mut archive_keys = Vec::new();
    let mut all_comic_keys = Vec::with_capacity(entries.len());
    for entry in entries {
        let source_path = base.join(&entry.name).to_string_lossy().to_string();
        // Never none: an entry is the library folder with a name added.
        let Some(key) = root.key_of(&source_path) else {
            continue;
        };
        if entry.is_folder() {
            folder_keys.push(key.clone());
        } else {
            archive_keys.push(key.clone());
        }
        all_comic_keys.push(key.clone());
        listed.push((entry, source_path, key));
    }

    let folder_counts = batch_comic_counts_from_db(conn, &folder_keys)?;
    let archive_progress = batch_progress_counts_for_chapters(conn, &archive_keys)?;
    let comic_sizes = batch_comic_size_from_db(conn, &all_comic_keys)?;
    let mut comic_genres = load_genres(conn, &all_comic_keys)?;

    let mut folder_counts = folder_counts.into_iter();
    let mut archive_progress = archive_progress.into_iter();
    let comics = listed.into_iter().map(|(entry, source_path, key)| {
        let (chapter_count, read_chapter_count, in_progress_chapter_count) = if entry.is_folder() {
            folder_counts.next().unwrap_or_default()
        } else {
            let (read, in_progress) = archive_progress.next().unwrap_or_default();
            (1, read, in_progress)
        };
        RawComic {
            title: entry.title(),
            source_path,
            source_type: entry.source_type.clone(),
            date_modified: entry.date_modified,
            chapter_count,
            read_chapter_count,
            in_progress_chapter_count,
            size_bytes: comic_sizes.get(&key).copied().unwrap_or(entry.size_bytes),
            genres: comic_genres.remove(&key).unwrap_or_default(),
        }
    });
    Ok(comics.collect())
}

fn batch_comic_counts_from_db(
    conn: &Connection,
    comics: &[Key],
) -> Result<Vec<(i64, i64, i64)>, String> {
    if comics.is_empty() {
        return Ok(Vec::new());
    }
    let mut result = vec![(0i64, 0i64, 0i64); comics.len()];
    let placeholders: String = comics
        .iter()
        .enumerate()
        .map(|(i, _)| format!("?{}", i + 1))
        .collect::<Vec<_>>()
        .join(", ");
    let query = format!(
        r#"
        SELECT
            c.source_path,
            COUNT(ch.id),
            COALESCE(SUM(CASE WHEN COALESCE(r.is_read, 0) = 1 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN COALESCE(r.last_page, 0) > 0 AND COALESCE(r.is_read, 0) = 0 THEN 1 ELSE 0 END), 0)
        FROM comics c
        LEFT JOIN chapters ch ON ch.comic_id = c.id
        LEFT JOIN reading_progress r ON r.chapter_id = ch.id
        WHERE c.source_path IN ({placeholders})
        GROUP BY c.source_path
        "#
    );
    let mut stmt = conn
        .prepare(&query)
        .map_err(|e| format!("failed preparing batch comic counts query: {e}"))?;
    let params: Vec<&dyn rusqlite::types::ToSql> = comics
        .iter()
        .map(|k| k as &dyn rusqlite::types::ToSql)
        .collect();
    let rows = stmt
        .query_map(params.as_slice(), |row| {
            Ok((
                row.get::<_, Key>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| format!("failed querying batch comic counts: {e}"))?;
    let key_to_idx: HashMap<&Key, usize> =
        comics.iter().enumerate().map(|(i, key)| (key, i)).collect();
    for row in rows {
        let (key, chapter_count, read_count, in_progress_count) =
            row.map_err(|e| format!("failed reading batch comic count row: {e}"))?;
        if let Some(&idx) = key_to_idx.get(&key) {
            result[idx] = (chapter_count, read_count, in_progress_count);
        }
    }
    Ok(result)
}

fn batch_comic_size_from_db(
    conn: &Connection,
    comics: &[Key],
) -> Result<HashMap<Key, i64>, String> {
    let mut result = HashMap::new();
    if comics.is_empty() {
        return Ok(result);
    }
    let placeholders: String = comics
        .iter()
        .enumerate()
        .map(|(i, _)| format!("?{}", i + 1))
        .collect::<Vec<_>>()
        .join(", ");
    let query =
        format!("SELECT source_path, size_bytes FROM comics WHERE source_path IN ({placeholders})");
    let mut stmt = conn
        .prepare(&query)
        .map_err(|e| format!("failed preparing batch comic size query: {e}"))?;
    let params: Vec<&dyn rusqlite::types::ToSql> = comics
        .iter()
        .map(|k| k as &dyn rusqlite::types::ToSql)
        .collect();
    let rows = stmt
        .query_map(params.as_slice(), |row| {
            Ok((row.get::<_, Key>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|e| format!("failed querying batch comic size: {e}"))?;
    for row in rows {
        let (key, size) = row.map_err(|e| format!("failed reading batch comic size row: {e}"))?;
        result.insert(key, size);
    }
    Ok(result)
}

fn batch_progress_counts_for_chapters(
    conn: &Connection,
    chapters: &[Key],
) -> Result<Vec<(i64, i64)>, String> {
    if chapters.is_empty() {
        return Ok(Vec::new());
    }
    let mut result = vec![(0i64, 0i64); chapters.len()];
    let placeholders: String = chapters
        .iter()
        .enumerate()
        .map(|(i, _)| format!("?{}", i + 1))
        .collect::<Vec<_>>()
        .join(", ");
    let query = format!(
        r#"
        SELECT ch.source_path, COALESCE(r.is_read, 0), COALESCE(r.last_page, 0)
        FROM chapters ch
        LEFT JOIN reading_progress r ON r.chapter_id = ch.id
        WHERE ch.source_path IN ({placeholders})
        "#
    );
    let mut stmt = conn
        .prepare(&query)
        .map_err(|e| format!("failed preparing batch progress query: {e}"))?;
    let params: Vec<&dyn rusqlite::types::ToSql> = chapters
        .iter()
        .map(|k| k as &dyn rusqlite::types::ToSql)
        .collect();
    let rows = stmt
        .query_map(params.as_slice(), |row| {
            Ok((
                row.get::<_, Key>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(|e| format!("failed querying batch progress: {e}"))?;
    let key_to_idx: HashMap<&Key, usize> = chapters
        .iter()
        .enumerate()
        .map(|(i, key)| (key, i))
        .collect();
    for row in rows {
        let (key, is_read, last_page) =
            row.map_err(|e| format!("failed reading batch progress row: {e}"))?;
        if let Some(&idx) = key_to_idx.get(&key) {
            if is_read {
                result[idx] = (1, 0);
            } else if last_page > 0 {
                result[idx] = (0, 1);
            }
        }
    }
    Ok(result)
}
