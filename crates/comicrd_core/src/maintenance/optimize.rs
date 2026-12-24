//! Optimize Data: drops what is stored about files that are gone and shrinks
//! the database.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use rusqlite::{Connection, params_from_iter};

use crate::ComicRdCore;
use crate::archive::is_archive;
use crate::db::keys::{Key, LibraryRoot};
use crate::imaging::thumbnail::purge_orphan_thumbnails;
use crate::library::{available_library_roots, library_entries, library_root, list_libraries_conn};
use crate::model::OptimizeDatabaseResult;

impl ComicRdCore {
    pub fn database_size_bytes(&self) -> i64 {
        database_size_bytes_on_disk(&self.db_path)
    }

    pub fn optimize_database(&self) -> Result<OptimizeDatabaseResult, String> {
        let mut conn = self.db()?;
        let result = optimize_database_conn(&mut conn, &self.db_path, &self.thumbnail_dir)?;
        drop(conn);
        // Deleting rows changes library counts and chapter availability.
        self.clear_library_list_cache();
        self.clear_chapter_discovery_cache();
        // The orphan purge removed cover files; re-measure on next write.
        self.thumbnail_cache.forget_disk_usage();
        Ok(result)
    }
}

pub(crate) fn database_size_bytes_on_disk(db_path: &Path) -> i64 {
    let mut total = fs::metadata(db_path).map(|m| m.len() as i64).unwrap_or(0);
    total += fs::metadata(db_path.with_extension("db-wal"))
        .map(|m| m.len() as i64)
        .unwrap_or(0);
    total += fs::metadata(db_path.with_extension("db-shm"))
        .map(|m| m.len() as i64)
        .unwrap_or(0);
    total
}

pub(crate) fn optimize_database_conn(
    conn: &mut Connection,
    db_path: &Path,
    thumbnail_dir: &Path,
) -> Result<OptimizeDatabaseResult, String> {
    let database_size_before = database_size_bytes_on_disk(db_path);

    let tx = conn
        .transaction()
        .map_err(|e| format!("failed opening optimize transaction: {e}"))?;

    let libraries = list_libraries_conn(&tx)?;
    let available_library_ids: Vec<i64> = libraries
        .iter()
        .filter(|library| Path::new(&library.path).exists())
        .map(|library| library.id)
        .collect();
    let skipped_library_count = (libraries.len() - available_library_ids.len()) as i64;
    // Something is only gone when no library folder at hand has it, the one in
    // use included. The folder a comic was seen under last is not enough to
    // tell: after a library moved, that still is the old one, perhaps left
    // behind empty, until the comic is opened or scanned at its new place.
    let available_roots = available_library_roots(&libraries, library_root(&tx).ok());
    let is_gone = |key: &Key| {
        !available_roots
            .iter()
            .any(|root| Path::new(&root.path_of(key)).exists())
    };

    let mut removed_comics = 0i64;
    let mut removed_chapters = 0i64;
    let mut removed_reading_progress = 0i64;
    let mut removed_page_bookmarks = 0i64;

    // 1. Stale comics: no longer present on disk, while the folder they were
    //    seen under last is. Chapters and their progress rows are removed as
    //    part of the comic deletion.
    let comics: Vec<(i64, Key, i64)> = {
        let mut stmt = tx
            .prepare("SELECT id, source_path, library_id FROM comics")
            .map_err(|e| format!("failed preparing comics query: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Key>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .map_err(|e| format!("failed querying comics: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed collecting comics: {e}"))?
    };
    let missing_comic_ids: Vec<i64> = comics
        .iter()
        .filter(|(_, key, library_id)| available_library_ids.contains(library_id) && is_gone(key))
        .map(|(id, _, _)| *id)
        .collect();
    if !missing_comic_ids.is_empty() {
        let cascaded_chapter_ids =
            select_where_in(&tx, "chapters", "id", "comic_id", &missing_comic_ids)?;
        removed_chapters += cascaded_chapter_ids.len() as i64;
        removed_reading_progress +=
            count_where_in(&tx, "reading_progress", "chapter_id", &cascaded_chapter_ids)?;
        removed_page_bookmarks +=
            count_where_in(&tx, "page_bookmarks", "chapter_id", &cascaded_chapter_ids)?;
        removed_comics = missing_comic_ids.len() as i64;
        delete_where_in(&tx, "comics", "id", &missing_comic_ids)?;
    }

    // 2. Stale chapters: no longer present on disk, for comics that still
    //    exist, by the same rule.
    let chapters: Vec<(i64, Key, i64, i64)> = {
        let mut stmt = tx
            .prepare(
                r#"
              SELECT ch.id, ch.source_path, ch.comic_id, c.library_id
              FROM chapters ch INNER JOIN comics c ON c.id = ch.comic_id
              "#,
            )
            .map_err(|e| format!("failed preparing chapters query: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Key>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(|e| format!("failed querying chapters: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed collecting chapters: {e}"))?
    };
    let missing_chapter_ids: Vec<i64> = chapters
        .iter()
        .filter(|(_, key, comic_id, library_id)| {
            available_library_ids.contains(library_id)
                && !missing_comic_ids.contains(comic_id)
                && is_gone(key)
        })
        .map(|(id, ..)| *id)
        .collect();
    if !missing_chapter_ids.is_empty() {
        removed_chapters += missing_chapter_ids.len() as i64;
        removed_reading_progress +=
            count_where_in(&tx, "reading_progress", "chapter_id", &missing_chapter_ids)?;
        removed_page_bookmarks +=
            count_where_in(&tx, "page_bookmarks", "chapter_id", &missing_chapter_ids)?;
        delete_where_in(&tx, "chapters", "id", &missing_chapter_ids)?;
    }

    // 3. Belt and suspenders: progress rows and page bookmarks whose chapter
    //    no longer exists.
    removed_reading_progress +=
        tx.execute(
            "DELETE FROM reading_progress WHERE chapter_id NOT IN (SELECT id FROM chapters)",
            [],
        )
        .map_err(|e| format!("failed purging orphan reading progress: {e}"))? as i64;
    removed_page_bookmarks +=
        tx.execute(
            "DELETE FROM page_bookmarks WHERE chapter_id NOT IN (SELECT id FROM chapters)",
            [],
        )
        .map_err(|e| format!("failed purging orphan page bookmarks: {e}"))? as i64;
    // Stored page lists leave with their chapter (ON DELETE CASCADE); this
    // only catches rows orphaned by a tool that edited the file directly.
    tx.execute(
        "DELETE FROM chapter_pages WHERE chapter_id NOT IN (SELECT id FROM chapters)",
        [],
    )
    .map_err(|e| format!("failed purging orphan page lists: {e}"))?;

    // 4. Chapter bookmarks whose comic or chapter is gone.
    let removed_chapter_bookmarks = tx
        .execute(
            "DELETE FROM bookmarks WHERE chapter_source_path NOT IN (SELECT source_path FROM chapters)",
            [],
        )
        .map_err(|e| format!("failed purging orphan bookmarks: {e}"))?
        as i64;

    // 5. Favorites whose comic is gone.
    let removed_favorites =
        tx.execute(
            "DELETE FROM favorites WHERE comic_source_path NOT IN (SELECT source_path FROM comics)",
            [],
        )
        .map_err(|e| format!("failed purging orphan favorites: {e}"))? as i64;

    tx.commit()
        .map_err(|e| format!("failed committing optimize transaction: {e}"))?;

    // VACUUM physically shrinks the database file. It cannot run inside a
    // transaction, so it runs after the commit.
    conn.execute_batch("VACUUM")
        .map_err(|e| format!("failed vacuuming database: {e}"))?;
    let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");

    // Purge cached cover thumbnails for comics that no longer exist. Valid
    // sources are the comics still present on disk (surviving DB rows for
    // available libraries, plus top-level entries of every available library
    // root, since the raw library listing is filesystem-primary).
    let (removed_thumbnails, removed_thumbnail_bytes) =
        purge_orphan_thumbnails(thumbnail_dir, &valid_source_paths(conn)?)?;

    Ok(OptimizeDatabaseResult {
        database_size_before,
        database_size_after: database_size_bytes_on_disk(db_path),
        removed_comics,
        removed_chapters,
        removed_reading_progress,
        removed_page_bookmarks,
        removed_chapter_bookmarks,
        removed_favorites,
        removed_thumbnails: removed_thumbnails as i64,
        removed_thumbnail_bytes: removed_thumbnail_bytes as i64,
        skipped_library_count,
    })
}

/// Collect every comic source path that still exists, for thumbnail purge.
///
/// The raw library listing is filesystem-primary, so a comic on disk may not
/// be in the database yet (never scanned). Both sources are combined. A comic
/// of the database is looked for in the folder it was seen under last and in
/// the one in use.
fn valid_source_paths(conn: &Connection) -> Result<HashSet<String>, String> {
    let mut valid = HashSet::new();

    let current = library_root(conn).ok();
    let mut library_paths: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT path FROM libraries")
            .map_err(|e| format!("failed preparing libraries query: {e}"))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| format!("failed querying libraries: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed collecting libraries: {e}"))?
    };
    if let Some(root) = &current
        && !library_paths.iter().any(|p| p == root.as_str())
    {
        library_paths.push(root.as_str().to_string());
    }

    for library_path in &library_paths {
        let base = Path::new(library_path);
        if !base.exists() || !base.is_dir() {
            continue;
        }
        for entry in library_entries(base) {
            if entry.is_dir() || is_archive(&entry) {
                valid.insert(entry.to_string_lossy().to_string());
            }
        }
    }

    let mut stmt = conn
        .prepare(
            "SELECT c.source_path, l.path FROM comics c INNER JOIN libraries l ON l.id = c.library_id",
        )
        .map_err(|e| format!("failed preparing comics query: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, Key>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| format!("failed querying comics: {e}"))?;
    for row in rows {
        let (key, home) = row.map_err(|e| format!("failed reading comic path: {e}"))?;
        let home = LibraryRoot::new(home);
        for root in home.iter().chain(&current) {
            let path = root.path_of(&key);
            if !valid.contains(&path) && Path::new(&path).exists() {
                valid.insert(path);
            }
        }
    }

    Ok(valid)
}

fn select_where_in(
    conn: &Connection,
    table: &str,
    id_column: &str,
    where_column: &str,
    ids: &[i64],
) -> Result<Vec<i64>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("SELECT {id_column} FROM {table} WHERE {where_column} IN ({placeholders})");
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("failed preparing select in: {e}"))?;
    let rows = stmt
        .query_map(params_from_iter(ids.iter()), |row| row.get::<_, i64>(0))
        .map_err(|e| format!("failed querying select in: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed collecting select in: {e}"))
}

fn count_where_in(
    conn: &Connection,
    table: &str,
    where_column: &str,
    ids: &[i64],
) -> Result<i64, String> {
    if ids.is_empty() {
        return Ok(0);
    }
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("SELECT COUNT(*) FROM {table} WHERE {where_column} IN ({placeholders})");
    conn.query_row(&sql, params_from_iter(ids.iter()), |row| {
        row.get::<_, i64>(0)
    })
    .map_err(|e| format!("failed counting rows in: {e}"))
}

fn delete_where_in(
    conn: &Connection,
    table: &str,
    id_column: &str,
    ids: &[i64],
) -> Result<(), String> {
    if ids.is_empty() {
        return Ok(());
    }
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("DELETE FROM {table} WHERE {id_column} IN ({placeholders})");
    conn.execute(&sql, params_from_iter(ids.iter()))
        .map_err(|e| format!("failed deleting rows from {table}: {e}"))?;
    Ok(())
}
