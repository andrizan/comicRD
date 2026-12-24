//! The chapters of a comic: found on disk, listed with what is stored.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use rusqlite::{Connection, params};
use walkdir::WalkDir;

use crate::ComicRdCore;
use crate::archive::folder::{LOOSE_PAGES, dir_has_images, image_entries_in_dir_shallow, is_cover};
use crate::archive::natural_sort::sort_paths_naturally;
use crate::archive::{is_archive, source_type_for_path};
use crate::comic::info::retitle_from_comic_info;
use crate::comic::store::open_chapter_for_reading_conn;
use crate::db::file_modified_ts;
use crate::db::keys::{Key, LibraryRoot};
use crate::library::library_root;
use crate::model::{ChapterContext, OpenChapterPayload, RawChapter};

/// A chapter as it is on disk.
#[derive(Clone)]
pub(crate) struct ChapterEntry {
    pub(crate) title: String,
    pub(crate) source_path: String,
    pub(crate) source_type: String,
    /// Its place in the comic, from 1.
    pub(crate) index: i64,
}

pub(crate) struct ChapterDiscoveryCache {
    discovered: Vec<ChapterEntry>,
    updated_at: Instant,
    /// Modified time of the comic's folder (or archive) when it was walked.
    /// Adding, removing or renaming a chapter changes it, so a cached
    /// discovery is only reused while it still matches.
    source_modified: Option<SystemTime>,
}

impl ComicRdCore {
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
        let conn = self.db()?;
        // A comic outside the library is still listed, with nothing stored.
        let root = library_root(&conn).ok();
        let mut chapters =
            list_comic_chapters_raw_conn_with_discovered(&conn, root.as_ref(), &discovered)?;
        // Number-only file names take their ComicInfo.xml title once read.
        if let Some(root) = &root {
            retitle_from_comic_info(&conn, root, &mut chapters, |chapter| {
                (&chapter.source_path, &mut chapter.title)
            })?;
        }
        Ok(chapters)
    }

    pub fn open_chapter_for_reading(&self, payload: OpenChapterPayload) -> Result<i64, String> {
        let comic = payload.comic_source_path.clone();
        let mut conn = self.db()?;
        let result = open_chapter_for_reading_conn(&mut conn, payload);
        let root = library_root(&conn);
        drop(conn);
        if result.is_ok() {
            // Before its pages are listed: they decide what a stored page
            // number means.
            if let Ok(root) = root {
                self.settle_loose_pages(&root, &comic)?;
            }
            self.clear_library_list_cache();
            self.clear_chapter_discovery_cache();
        }
        result
    }

    pub fn get_chapter_context(&self, chapter_id: i64) -> Result<Option<ChapterContext>, String> {
        let conn = self.db()?;
        let root = library_root(&conn)?;
        let mut context = get_chapter_context_conn(&conn, &root, chapter_id)?;
        // The reader's title matches the chapter list's.
        retitle_from_comic_info(&conn, &root, context.as_mut_slice(), |context| {
            (&context.chapter_source_path, &mut context.title)
        })?;
        Ok(context)
    }

    pub(crate) fn get_cached_chapter_discovery(
        &self,
        comic_source_path: &str,
    ) -> Option<Vec<ChapterEntry>> {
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

    pub(crate) fn set_cached_chapter_discovery(
        &self,
        comic_source_path: &str,
        discovered: Vec<ChapterEntry>,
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

    pub(crate) fn clear_chapter_discovery_cache(&self) {
        if let Ok(mut cache) = self.chapter_discovery_cache.lock() {
            cache.clear();
        }
    }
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

pub(crate) fn comic_title_for_path(path: &Path) -> String {
    if path.is_dir() {
        return path
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("Untitled")
            .to_string();
    }
    path.file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("Untitled")
        .to_string()
}

/// The chapters in a comic's folder: the folders with images, the archives,
/// and before them the images that lie loose in the folder itself.
///
/// A cover beside the chapters is not one of them. Without any other chapter
/// it is all there is to show, and stays one.
pub(crate) fn discover_chapter_entries_from_comic_dir(comic_dir: &Path) -> Vec<ChapterEntry> {
    let mut chapter_entries = Vec::new();
    let children = sort_paths_naturally(
        WalkDir::new(comic_dir)
            .min_depth(1)
            .max_depth(1)
            .into_iter()
            .filter_map(|e| e.ok())
            .map(|e| e.into_path())
            .collect(),
    );

    for child in children {
        if child.is_dir() {
            let has_images = dir_has_images(&child);
            // Only archive-looking names are statted and sorted, not every
            // page of every chapter folder.
            let nested_archives = sort_paths_naturally(
                WalkDir::new(&child)
                    .min_depth(1)
                    .max_depth(1)
                    .into_iter()
                    .filter_map(|e| e.ok())
                    .map(|e| e.into_path())
                    .filter(|entry| is_archive(entry) && entry.is_file())
                    .collect(),
            );

            if has_images {
                chapter_entries.push(ChapterEntry {
                    title: child
                        .file_name()
                        .and_then(|v| v.to_str())
                        .unwrap_or("Chapter")
                        .to_string(),
                    source_path: child.to_string_lossy().to_string(),
                    source_type: "folder".to_string(),
                    index: 0,
                });
            }

            for archive in nested_archives {
                chapter_entries.push(ChapterEntry {
                    title: archive
                        .file_stem()
                        .and_then(|v| v.to_str())
                        .unwrap_or("Chapter")
                        .to_string(),
                    source_path: archive.to_string_lossy().to_string(),
                    source_type: source_type_for_path(&archive),
                    index: 0,
                });
            }
        }

        if child.is_file() && is_archive(&child) {
            chapter_entries.push(ChapterEntry {
                title: child
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .unwrap_or("Chapter")
                    .to_string(),
                source_path: child.to_string_lossy().to_string(),
                source_type: source_type_for_path(&child),
                index: 0,
            });
        }
    }

    let loose = image_entries_in_dir_shallow(comic_dir);
    let has_loose_pages = if chapter_entries.is_empty() {
        !loose.is_empty()
    } else {
        loose.iter().any(|image| !is_cover(image))
    };
    if has_loose_pages {
        chapter_entries.insert(
            0,
            ChapterEntry {
                title: "Chapter 1".to_string(),
                source_path: comic_dir.to_string_lossy().to_string(),
                source_type: LOOSE_PAGES.to_string(),
                index: 0,
            },
        );
    }
    for (index, entry) in (1..).zip(&mut chapter_entries) {
        entry.index = index;
    }
    chapter_entries
}

pub(crate) fn discover_chapter_entries_for_comic(
    comic_source_path: &str,
) -> Result<Vec<ChapterEntry>, String> {
    let comic_path = Path::new(comic_source_path);
    if comic_path.is_dir() {
        return Ok(discover_chapter_entries_from_comic_dir(comic_path));
    }
    if comic_path.is_file() && is_archive(comic_path) {
        return Ok(vec![ChapterEntry {
            title: "Chapter 1".to_string(),
            source_path: comic_source_path.to_string(),
            source_type: source_type_for_path(comic_path),
            index: 1,
        }]);
    }
    Err("invalid comic source".to_string())
}

/// The chapters found on disk with what is stored about them: nothing when
/// they are not in the library in use (`root`), or there is none.
pub(crate) fn list_comic_chapters_raw_conn_with_discovered(
    conn: &Connection,
    root: Option<&LibraryRoot>,
    discovered: &[ChapterEntry],
) -> Result<Vec<RawChapter>, String> {
    let key_of = |chapter_path: &str| root.and_then(|root| root.key_of(chapter_path));
    let chapter_keys: Vec<Key> = discovered
        .iter()
        .filter_map(|chapter| key_of(&chapter.source_path))
        .collect();

    let mut progress_map = std::collections::HashMap::new();
    if !chapter_keys.is_empty() {
        let placeholders: String = chapter_keys
            .iter()
            .enumerate()
            .map(|(i, _)| format!("?{}", i + 1))
            .collect::<Vec<_>>()
            .join(", ");
        let query = format!(
            r#"
            SELECT c.source_path,
                   c.page_count,
                   COALESCE(r.is_read, 0),
                   COALESCE(r.last_page, 0),
                   COALESCE(r.total_pages, c.page_count),
                   c.date_modified,
                   c.size_bytes,
                   r.updated_at
            FROM chapters c
            LEFT JOIN reading_progress r ON r.chapter_id = c.id
            WHERE c.source_path IN ({placeholders})
            "#
        );
        let mut stmt = conn
            .prepare(&query)
            .map_err(|e| format!("failed preparing batch progress query: {e}"))?;
        let params: Vec<&dyn rusqlite::types::ToSql> = chapter_keys
            .iter()
            .map(|k| k as &dyn rusqlite::types::ToSql)
            .collect();
        let rows = stmt
            .query_map(params.as_slice(), |row| {
                Ok((
                    row.get::<_, Key>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)? == 1,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, Option<i64>>(7)?,
                ))
            })
            .map_err(|e| format!("failed querying batch progress: {e}"))?;
        for row in rows {
            let (
                key,
                page_count,
                is_read,
                last_page,
                total_pages,
                date_modified,
                size_bytes,
                progress_updated_at,
            ) = row.map_err(|e| format!("failed reading progress row: {e}"))?;
            progress_map.insert(
                key,
                (
                    page_count,
                    is_read,
                    last_page,
                    total_pages,
                    date_modified,
                    size_bytes,
                    progress_updated_at,
                ),
            );
        }
    }

    let mut out = Vec::with_capacity(discovered.len());
    for chapter in discovered {
        let modified_at = file_modified_ts(Path::new(&chapter.source_path));
        let (
            page_count,
            is_read,
            last_page,
            total_pages,
            date_modified,
            size_bytes,
            progress_updated_at,
        ) = key_of(&chapter.source_path)
            .and_then(|key| progress_map.get(&key).copied())
            .unwrap_or((0, false, 0, 0, modified_at, 0, None));
        out.push(RawChapter {
            title: chapter.title.clone(),
            chapter_index: chapter.index,
            source_path: chapter.source_path.clone(),
            source_type: chapter.source_type.clone(),
            date_modified,
            page_count,
            is_read,
            last_page,
            total_pages,
            size_bytes,
            progress_updated_at: progress_updated_at.unwrap_or(0),
        });
    }
    Ok(out)
}

pub(crate) fn get_chapter_context_conn(
    conn: &Connection,
    root: &LibraryRoot,
    chapter_id: i64,
) -> Result<Option<ChapterContext>, String> {
    let mut stmt = conn
        .prepare(
            r#"
      SELECT ch.id, ch.comic_id, ch.title, ch.chapter_index, ch.source_path,
             c.title, c.source_path
      FROM chapters ch
      INNER JOIN comics c ON c.id = ch.comic_id
      WHERE ch.id = ?1
      "#,
        )
        .map_err(|e| format!("failed preparing chapter context query: {e}"))?;
    let mut rows = stmt
        .query(params![chapter_id])
        .map_err(|e| format!("failed querying chapter context: {e}"))?;
    let Some(row) = rows
        .next()
        .map_err(|e| format!("failed loading chapter row: {e}"))?
    else {
        return Ok(None);
    };

    let chapter_id = row
        .get::<_, i64>(0)
        .map_err(|e| format!("invalid chapter row: {e}"))?;
    let comic_id = row
        .get::<_, i64>(1)
        .map_err(|e| format!("invalid chapter row: {e}"))?;
    let title = row
        .get::<_, String>(2)
        .map_err(|e| format!("invalid chapter row: {e}"))?;
    let chapter_index = row
        .get::<_, i64>(3)
        .map_err(|e| format!("invalid chapter row: {e}"))?;
    let chapter_source_path = row
        .get(4)
        .map(|key| root.path_of(&key))
        .map_err(|e| format!("invalid chapter row: {e}"))?;
    let comic_title = row
        .get::<_, String>(5)
        .map_err(|e| format!("invalid chapter row: {e}"))?;
    let comic_source_path = row
        .get(6)
        .map(|key| root.path_of(&key))
        .map_err(|e| format!("invalid chapter row: {e}"))?;
    drop(rows);
    drop(stmt);

    let mut stmt = conn
        .prepare(
            r#"
      WITH ranked AS (
        SELECT id, title, chapter_index,
               COUNT(*) OVER () AS total,
               ROW_NUMBER() OVER (ORDER BY chapter_index ASC, id ASC) AS pos,
               LAG(id) OVER (ORDER BY chapter_index ASC, id ASC) AS prev_id,
               LAG(title) OVER (ORDER BY chapter_index ASC, id ASC) AS prev_title,
               LEAD(id) OVER (ORDER BY chapter_index ASC, id ASC) AS next_id,
               LEAD(title) OVER (ORDER BY chapter_index ASC, id ASC) AS next_title
        FROM chapters
        WHERE comic_id = ?1
      )
      SELECT pos, total, prev_id, prev_title, next_id, next_title
      FROM ranked
      WHERE id = ?2
      "#,
        )
        .map_err(|e| format!("failed preparing chapter neighbors query: {e}"))?;
    let row = stmt
        .query_row(params![comic_id, chapter_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<i64>>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })
        .map_err(|e| format!("failed loading chapter neighbors: {e}"))?;
    let (
        chapter_position,
        chapter_total,
        prev_chapter_id,
        prev_chapter_title,
        next_chapter_id,
        next_chapter_title,
    ) = row;

    Ok(Some(ChapterContext {
        chapter_id,
        comic_id,
        comic_source_path,
        chapter_source_path,
        comic_title,
        title,
        chapter_index,
        chapter_position,
        chapter_total,
        prev_chapter_id,
        prev_chapter_title,
        next_chapter_id,
        next_chapter_title,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comic_title_for_path_uses_filename() {
        assert_eq!(
            comic_title_for_path(Path::new("/library/My Comic")),
            "My Comic"
        );
        assert_eq!(
            comic_title_for_path(Path::new("/library/Cool Manga.cbz")),
            "Cool Manga"
        );
        assert_eq!(
            comic_title_for_path(Path::new("/library/sub/folder")),
            "folder"
        );
    }
}
