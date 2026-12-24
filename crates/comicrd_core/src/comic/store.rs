//! Writing comics and chapters into the database.

use std::path::Path;

use rusqlite::{Connection, params};

use crate::archive::{chapter_size_bytes, source_type_for_path};
use crate::comic::chapters::ChapterEntry;
use crate::comic::chapters::{comic_title_for_path, discover_chapter_entries_for_comic};
use crate::comic::relink::{MissingComics, Renames, measure_once, names_at_hand, stored_chapters};
use crate::db::file_modified_ts;
use crate::db::keys::Key;
use crate::library::{
    available_library_roots, find_library_for_comic, list_libraries_conn, stored_key,
};
use crate::model::OpenChapterPayload;

pub(crate) fn upsert_comic(
    conn: &Connection,
    library_id: i64,
    title: &str,
    key: &Key,
    source_type: &str,
    date_modified: i64,
) -> Result<i64, String> {
    if let Ok(id) = conn.query_row(
        "SELECT id FROM comics WHERE source_path = ?1 LIMIT 1",
        params![key],
        |row| row.get::<_, i64>(0),
    ) {
        conn.execute(
            r#"
        UPDATE comics
        SET library_id = ?1, title = ?2, source_type = ?3, date_modified = ?4
        WHERE id = ?5
        "#,
            params![library_id, title, source_type, date_modified, id],
        )
        .map_err(|e| format!("failed updating comic by source path: {e}"))?;
        return Ok(id);
    }

    conn.execute(
        r#"
      INSERT INTO comics (library_id, title, source_path, source_type, date_modified)
      VALUES (?1, ?2, ?3, ?4, ?5)
      "#,
        params![library_id, title, key, source_type, date_modified],
    )
    .map_err(|e| format!("failed inserting comic: {e}"))?;
    Ok(conn.last_insert_rowid())
}

pub(crate) struct ChapterUpsert<'a> {
    pub(crate) comic_id: i64,
    pub(crate) title: &'a str,
    pub(crate) chapter_index: i64,
    pub(crate) key: &'a Key,
    pub(crate) source_type: &'a str,
    pub(crate) page_count: usize,
    pub(crate) date_modified: i64,
    pub(crate) size_bytes: i64,
}

pub(crate) fn upsert_chapter(conn: &Connection, params: ChapterUpsert<'_>) -> Result<i64, String> {
    if let Ok(id) = conn.query_row(
        "SELECT id FROM chapters WHERE source_path = ?1 LIMIT 1",
        params![params.key],
        |row| row.get::<_, i64>(0),
    ) {
        conn.execute(
            r#"
        UPDATE chapters
        SET comic_id = ?1, title = ?2, chapter_index = ?3, source_path = ?4,
            -- Loose pages stored by 2.x: see `settle_loose_pages`.
            source_type = CASE WHEN ?5 = 'images' AND source_type = 'folder' THEN source_type ELSE ?5 END,
            page_count = ?6, date_modified = ?7, size_bytes = ?8
        WHERE id = ?9
        "#,
            params![
                params.comic_id,
                params.title,
                params.chapter_index,
                params.key,
                params.source_type,
                params.page_count as i64,
                params.date_modified,
                params.size_bytes,
                id
            ],
        )
        .map_err(|e| format!("failed updating chapter by source path: {e}"))?;
        return Ok(id);
    }

    conn.execute(
        r#"
      INSERT INTO chapters (comic_id, title, chapter_index, source_path, source_type, page_count, date_modified, size_bytes)
      VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
      ON CONFLICT(source_path) DO UPDATE SET
        comic_id = excluded.comic_id,
        title = excluded.title,
        chapter_index = excluded.chapter_index,
        source_type = excluded.source_type,
        page_count = excluded.page_count,
        date_modified = excluded.date_modified,
        size_bytes = excluded.size_bytes
      "#,
        params![
            params.comic_id,
            params.title,
            params.chapter_index,
            params.key,
            params.source_type,
            params.page_count as i64,
            params.date_modified,
            params.size_bytes
        ],
    )
    .map_err(|e| format!("failed inserting chapter: {e}"))?;
    Ok(conn.last_insert_rowid())
}

pub(crate) fn chapter_snapshot(
    conn: &Connection,
    key: &Key,
) -> Result<Option<(i64, i64, i64, i64)>, String> {
    conn.query_row(
        "SELECT page_count, date_modified, size_bytes, chapter_index FROM chapters WHERE source_path = ?1",
        params![key],
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        },
    )
    .map(Some)
    .or_else(|e| {
        if matches!(e, rusqlite::Error::QueryReturnedNoRows) {
            Ok(None)
        } else {
            Err(format!("failed loading chapter snapshot: {e}"))
        }
    })
}

pub(crate) fn open_chapter_for_reading_conn(
    conn: &mut Connection,
    payload: OpenChapterPayload,
) -> Result<i64, String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("failed opening chapter transaction: {e}"))?;
    let chapters = upsert_comic_and_chapters(&tx, &payload.comic_source_path)?;
    let wanted = stored_key(&tx, &payload.chapter_source_path);
    tx.commit()
        .map_err(|e| format!("failed committing chapter transaction: {e}"))?;
    chapters
        .iter()
        .find(|chapter| Some(&chapter.key) == wanted.as_ref())
        .map(|chapter| chapter.id)
        .ok_or_else(|| "chapter not found".to_string())
}

/// A chapter row of the DB after `upsert_comic_and_chapters`.
pub(crate) struct StoredChapter {
    pub(crate) id: i64,
    pub(crate) key: Key,
    pub(crate) page_count: i64,
}

/// Writes the comic and every chapter found on disk into the DB (inside the
/// caller's transaction) and returns the chapter rows in reading order. A
/// comic or chapter that was only renamed takes its old row over (see
/// relink.rs).
pub(crate) fn upsert_comic_and_chapters(
    tx: &Connection,
    comic_source_path: &str,
) -> Result<Vec<StoredChapter>, String> {
    let (library_id, root, comic_key) = find_library_for_comic(tx, comic_source_path)?;
    let comic_source = Path::new(comic_source_path);
    let comic_source_type = source_type_for_path(comic_source);
    let comic_title = comic_title_for_path(comic_source);

    let chapter_entries = discover_chapter_entries_for_comic(comic_source_path)?
        .into_iter()
        .map(|entry| Ok((root.require_key(&entry.source_path)?, entry)))
        .collect::<Result<Vec<_>, String>>()?;
    let chapter_keys = chapter_entries
        .iter()
        .map(|(key, _)| key.clone())
        .collect::<Vec<_>>();
    // Only a comic the DB does not know can be a renamed one; what is at the
    // top of the library folders is read for those alone.
    let known_chapters = stored_chapters(tx, &comic_key)?;
    let mut missing = MissingComics::default();
    if known_chapters.is_none() {
        let folders = available_library_roots(&list_libraries_conn(tx)?, Some(root.clone()));
        if let Some(names) = names_at_hand(&folders) {
            missing = MissingComics::find(tx, &names)?;
        }
    }
    let mut measured = std::collections::HashMap::new();
    Renames::find(
        &comic_key,
        &comic_source_type,
        &chapter_keys,
        known_chapters,
        &mut missing,
        &mut |key| measure_once(&mut measured, &root, key),
    )
    .apply(tx, &comic_key)?;

    let comic_id = upsert_comic(
        tx,
        library_id,
        &comic_title,
        &comic_key,
        &comic_source_type,
        file_modified_ts(comic_source),
    )?;

    let mut stored = Vec::with_capacity(chapter_entries.len());
    let mut total_size_bytes: i64 = 0;
    for (chapter_key, chapter) in chapter_entries {
        let chapter_path = Path::new(&chapter.source_path);
        let modified_at = file_modified_ts(chapter_path);
        let snapshot = chapter_snapshot(tx, &chapter_key)?;
        let cached_page_count = snapshot
            .map(|(page_count, _, _, _)| page_count.max(0) as usize)
            .unwrap_or(0);
        // Summing a folder chapter's size stats every page of it, and this
        // loop visits every chapter of the comic: on a big folder library
        // that walk was most of the time spent before the reader opened. A
        // chapter whose modified time still matches keeps its stored size;
        // a scan (or any change to the folder) refreshes it.
        let chapter_size = match snapshot {
            Some((_, stored_modified, stored_size, _))
                if stored_modified == modified_at && stored_size > 0 =>
            {
                stored_size
            }
            _ => measured
                .get(&chapter_key)
                .copied()
                .unwrap_or_else(|| chapter_size_bytes(chapter_path, &chapter.source_type)),
        };
        total_size_bytes = total_size_bytes.saturating_add(chapter_size);
        let chapter_id = upsert_chapter(
            tx,
            ChapterUpsert {
                comic_id,
                title: &chapter.title,
                chapter_index: chapter.index,
                key: &chapter_key,
                source_type: &chapter.source_type,
                page_count: cached_page_count,
                date_modified: modified_at,
                size_bytes: chapter_size,
            },
        )?;
        stored.push(StoredChapter {
            id: chapter_id,
            key: chapter_key,
            page_count: cached_page_count as i64,
        });
    }
    tx.execute(
        "UPDATE comics SET size_bytes = ?1 WHERE id = ?2",
        params![total_size_bytes, comic_id],
    )
    .map_err(|e| format!("failed updating comic size_bytes: {e}"))?;
    Ok(stored)
}

/// Gives the rows of a comic the titles, order and types its files have now,
/// after some were renamed. Rows it does not have are not added: that is for
/// opening or scanning the comic, which write all of it.
pub(crate) fn update_stored_names(
    tx: &Connection,
    comic: &Key,
    title: &str,
    source_type: &str,
    chapters: &[(Key, &ChapterEntry)],
) -> Result<(), String> {
    tx.execute(
        "UPDATE comics SET title = ?1, source_type = ?2 WHERE source_path = ?3",
        params![title, source_type, comic],
    )
    .map_err(|e| format!("failed updating renamed comic: {e}"))?;
    for (key, chapter) in chapters {
        tx.execute(
            r#"
          UPDATE chapters
          SET title = ?1, chapter_index = ?3,
              -- Loose pages stored by 2.x: see `settle_loose_pages`.
              source_type = CASE WHEN ?2 = 'images' AND source_type = 'folder' THEN source_type ELSE ?2 END
          WHERE source_path = ?4
          "#,
            params![chapter.title, chapter.source_type, chapter.index, key],
        )
        .map_err(|e| format!("failed updating renamed chapter: {e}"))?;
    }
    Ok(())
}
