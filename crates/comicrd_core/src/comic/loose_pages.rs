//! The chapter made of the images that lie loose in a comic's folder, once it
//! is none any more: they were moved, or are the comic's cover, which 2.x
//! counted as a chapter.
//!
//! Nothing else notices. That chapter has the comic's own key, and the folder
//! is still there, so Optimize keeps its row and the listing goes on counting a
//! chapter that the comic's page does not show.
//!
//! The row can hold a place in the comic, because the pages of a folder are
//! those of the folders in it as well: whoever began 2.x's "Chapter 1" had the
//! whole comic before them. Such a place, and marked pages, move to the chapter
//! they are in.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use crate::ComicRdCore;
use crate::archive::folder::image_entries_in_dir;
use crate::db::keys::{Key, LibraryRoot};

/// A page of a chapter.
struct Place {
    chapter: Key,
    page: i64,
    pages: i64,
}

impl ComicRdCore {
    /// Forgets the chapter of loose pages of a comic that has `chapter_paths`
    /// now, when it is not among them. Returns whether there was one.
    ///
    /// For every other comic this is one lookup. The files are read without
    /// the DB lock.
    pub(crate) fn forget_loose_pages(
        &self,
        root: &LibraryRoot,
        comic_source_path: &str,
        chapter_paths: &[String],
    ) -> Result<bool, String> {
        let comic = root.require_key(comic_source_path)?;
        // No chapters at all: the folder could not be read, which says nothing.
        if chapter_paths.is_empty()
            || chapter_paths
                .iter()
                .any(|path| root.key_of(path).as_ref() == Some(&comic))
        {
            return Ok(false);
        }
        let (id, read_to, marked) = {
            let conn = self.db()?;
            let Some((id, read_to)) = loose_pages(&conn, &comic)? else {
                return Ok(false);
            };
            (id, read_to, marked_pages(&conn, id)?)
        };

        let pages = if read_to.is_some() || !marked.is_empty() {
            image_entries_in_dir(Path::new(comic_source_path))
        } else {
            Vec::new()
        };
        let place = |page: i64| -> Option<Place> {
            let page = pages.get(usize::try_from(page).ok()?)?;
            let chapter = chapter_paths.iter().find(|path| page.starts_with(path))?;
            let own = image_entries_in_dir(Path::new(chapter));
            Some(Place {
                chapter: root.key_of(chapter)?,
                page: own.iter().position(|it| it == page)? as i64,
                pages: own.len() as i64,
            })
        };
        let read_to = read_to.and_then(place);
        let marked = marked
            .into_iter()
            .filter_map(|(mark, page)| Some((mark, place(page)?)))
            .collect::<Vec<_>>();

        let mut conn = self.db()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("failed starting to remove a chapter: {e}"))?;
        if let Some(place) = read_to {
            move_progress(&tx, id, &place)?;
        }
        for (mark, place) in marked {
            move_mark(&tx, mark, &place, &comic)?;
        }
        tx.execute("DELETE FROM chapters WHERE id = ?1", params![id])
            .and_then(|_| {
                tx.execute(
                    "DELETE FROM bookmarks WHERE chapter_source_path = ?1",
                    params![comic],
                )
            })
            .map_err(|e| format!("failed removing a chapter: {e}"))?;
        tx.commit()
            .map_err(|e| format!("failed saving a removed chapter: {e}"))?;
        drop(conn);
        self.clear_library_list_cache();
        Ok(true)
    }
}

/// The row of a comic's loose pages, and the page they were read to. Chapters
/// that were only marked as read (time 0) have none.
fn loose_pages(conn: &Connection, comic: &Key) -> Result<Option<(i64, Option<i64>)>, String> {
    conn.query_row(
        r#"
      SELECT ch.id, r.last_page
      FROM chapters ch
      LEFT JOIN reading_progress r ON r.chapter_id = ch.id AND r.updated_at > 0
      WHERE ch.source_path = ?1
      "#,
        params![comic],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(|e| format!("failed looking up loose pages: {e}"))
}

/// The marked pages of a chapter: the marks and their pages.
fn marked_pages(conn: &Connection, chapter: i64) -> Result<Vec<(i64, i64)>, String> {
    conn.prepare("SELECT id, page FROM page_bookmarks WHERE chapter_id = ?1")
        .and_then(|mut stmt| {
            stmt.query_map(params![chapter], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .map_err(|e| format!("failed loading marked pages: {e}"))
}

/// Gives the chapter of `place` the progress of chapter `from`, with its time.
/// One it has from later stays.
fn move_progress(conn: &Connection, from: i64, place: &Place) -> Result<(), String> {
    conn.execute(
        r#"
      INSERT INTO reading_progress (chapter_id, last_page, total_pages, is_read, updated_at)
      SELECT ch.id, ?1, ?2, ?1 + 1 >= ?2, r.updated_at
      FROM chapters ch INNER JOIN reading_progress r ON r.chapter_id = ?3
      WHERE ch.source_path = ?4
      ON CONFLICT(chapter_id) DO UPDATE SET
        last_page = excluded.last_page,
        total_pages = excluded.total_pages,
        is_read = MAX(is_read, excluded.is_read),
        updated_at = excluded.updated_at
      WHERE excluded.updated_at > updated_at
      "#,
        params![place.page, place.pages, from, place.chapter],
    )
    .map_err(|e| format!("failed moving progress: {e}"))?;
    Ok(())
}

/// Moves a marked page to `place`. Its chapter is bookmarked with it, as it is
/// whenever a page is.
fn move_mark(conn: &Connection, mark: i64, place: &Place, comic: &Key) -> Result<(), String> {
    conn.execute(
        r#"
      UPDATE page_bookmarks SET page = ?1, chapter_id = ch.id
      FROM (SELECT id FROM chapters WHERE source_path = ?2) AS ch
      WHERE page_bookmarks.id = ?3
      "#,
        params![place.page, place.chapter, mark],
    )
    .and_then(|_| {
        conn.execute(
            r#"
          INSERT OR IGNORE INTO bookmarks (chapter_source_path, comic_source_path, created_at)
          SELECT ?1, ?2, created_at FROM page_bookmarks WHERE id = ?3
          "#,
            params![place.chapter, comic, mark],
        )
    })
    .map_err(|e| format!("failed moving a marked page: {e}"))?;
    Ok(())
}
