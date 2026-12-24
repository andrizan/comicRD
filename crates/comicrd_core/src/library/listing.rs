//! The library page: what is in the folder, with what is stored about it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rusqlite::Connection;

use crate::ComicRdCore;
use crate::archive::{chapter_size_bytes, is_archive, source_type_for_path};
use crate::comic::chapters::comic_title_for_path;
use crate::comic::info::load_genres;
use crate::db::file_modified_ts;
use crate::db::keys::{Key, LibraryRoot};
use crate::library::{library_entries, library_root};
use crate::model::{RawComic, SortBy, SortDir};

pub(crate) struct LibraryListCache {
    library_path: String,
    entries: Arc<Vec<PathBuf>>,
    updated_at: Instant,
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
                let shared = Arc::new(library_entries(base));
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

        let mut comics = {
            let conn = self.db()?;
            let mut comics = Vec::new();
            comics_from_fs_entries(&conn, &root, &entries, &mut comics)?;
            comics
        };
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

    pub(crate) fn clear_library_list_cache(&self) {
        if let Ok(mut cache) = self.library_list_cache.lock() {
            *cache = None;
        }
    }
}

pub(crate) fn comics_from_fs_entries(
    conn: &Connection,
    root: &LibraryRoot,
    entries: &[PathBuf],
    comics: &mut Vec<RawComic>,
) -> Result<(), String> {
    comics.reserve(entries.len());

    let mut listed = Vec::with_capacity(entries.len());
    let mut folder_keys = Vec::new();
    let mut archive_keys = Vec::new();
    let mut all_comic_keys = Vec::with_capacity(entries.len());
    for entry in entries {
        let is_folder = entry.is_dir();
        if !is_folder && !(entry.is_file() && is_archive(entry)) {
            continue;
        }
        let source_path = entry.to_string_lossy().to_string();
        // Never none: an entry is the library folder with a name added.
        let Some(key) = root.key_of(&source_path) else {
            continue;
        };
        if is_folder {
            folder_keys.push(key.clone());
        } else {
            archive_keys.push(key.clone());
        }
        all_comic_keys.push(key.clone());
        listed.push((entry, source_path, key, is_folder));
    }

    let folder_counts = batch_comic_counts_from_db(conn, &folder_keys)?;
    let archive_progress = batch_progress_counts_for_chapters(conn, &archive_keys)?;
    let comic_sizes = batch_comic_size_from_db(conn, &all_comic_keys)?;
    let mut comic_genres = load_genres(conn, &all_comic_keys)?;

    let mut folder_idx = 0usize;
    let mut archive_idx = 0usize;
    for (entry, source_path, key, is_folder) in listed {
        let genres = comic_genres.remove(&key).unwrap_or_default();
        if is_folder {
            let (chapter_count, read_chapter_count, in_progress_chapter_count) =
                folder_counts.get(folder_idx).copied().unwrap_or((0, 0, 0));
            folder_idx += 1;
            let size_bytes = comic_sizes.get(&key).copied().unwrap_or(0);
            comics.push(RawComic {
                title: comic_title_for_path(entry),
                source_path,
                source_type: "folder".to_string(),
                date_modified: file_modified_ts(entry),
                chapter_count,
                read_chapter_count,
                in_progress_chapter_count,
                size_bytes,
                genres,
            });
        } else {
            let source_type = source_type_for_path(entry);
            let (read_chapter_count, in_progress_chapter_count) =
                archive_progress.get(archive_idx).copied().unwrap_or((0, 0));
            archive_idx += 1;
            let size_bytes = comic_sizes
                .get(&key)
                .copied()
                .unwrap_or_else(|| chapter_size_bytes(entry, &source_type));
            comics.push(RawComic {
                title: comic_title_for_path(entry),
                source_path,
                source_type,
                date_modified: file_modified_ts(entry),
                chapter_count: 1,
                read_chapter_count,
                in_progress_chapter_count,
                size_bytes,
                genres,
            });
        }
    }
    Ok(())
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
