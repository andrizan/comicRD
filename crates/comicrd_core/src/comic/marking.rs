//! Marking chapters read or unread, and forgetting progress.

use rusqlite::{Connection, params};

use crate::ComicRdCore;
use crate::comic::store::upsert_comic_and_chapters;
use crate::db::keys::Key;
use crate::library::{library_root, stored_key};

impl ComicRdCore {
    /// Marks chapters of one comic read or unread from the chapter list (see
    /// `set_chapters_read_conn`); "Continue" and the history stay as they are.
    /// Chapters the DB does not know yet are written first.
    pub fn set_chapters_read(
        &self,
        comic_source_path: &str,
        chapter_source_paths: &[String],
        read: bool,
    ) -> Result<(), String> {
        let mut conn = self.db()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("failed starting mark transaction: {e}"))?;
        let stored = upsert_comic_and_chapters(&tx, comic_source_path)?;
        let root = library_root(&tx)?;
        let wanted: std::collections::HashSet<Key> = chapter_source_paths
            .iter()
            .filter_map(|path| root.key_of(path))
            .collect();
        let chapters = stored
            .iter()
            .filter(|chapter| wanted.contains(&chapter.key))
            .map(|chapter| (chapter.id, chapter.page_count))
            .collect::<Vec<_>>();
        set_chapters_read_conn(&tx, &chapters, read)?;
        tx.commit()
            .map_err(|e| format!("failed saving marks: {e}"))?;
        drop(conn);
        // Read counts in the library listing changed.
        self.clear_library_list_cache();
        Ok(())
    }

    /// Forgets all reading progress of one comic.
    pub fn reset_comic_progress(&self, comic_source_path: &str) -> Result<(), String> {
        let conn = self.db()?;
        let Some(comic) = stored_key(&conn, comic_source_path) else {
            return Ok(());
        };
        reset_comic_progress_conn(&conn, &comic)?;
        drop(conn);
        self.clear_library_list_cache();
        Ok(())
    }
}

/// Marks chapters read or unread from the chapter list without touching
/// what "Continue" and the history follow (the newest `updated_at`):
///
/// - read: a chapter with progress keeps its row and time and becomes read;
///   one without gets a row at time 0, which history and "Continue" skip.
/// - unread: a row only ever marked (time 0) is removed; a chapter read in
///   the reader keeps its time and goes back to its first page, unread.
pub(crate) fn set_chapters_read_conn(
    conn: &Connection,
    chapters: &[(i64, i64)],
    read: bool,
) -> Result<(), String> {
    for &(chapter_id, page_count) in chapters {
        if read {
            conn.execute(
                r#"
              INSERT INTO reading_progress (chapter_id, last_page, total_pages, is_read, updated_at)
              VALUES (?1, MAX(?2 - 1, 0), ?2, 1, 0)
              ON CONFLICT(chapter_id) DO UPDATE SET is_read = 1
              "#,
                params![chapter_id, page_count],
            )
            .map_err(|e| format!("failed marking chapter read: {e}"))?;
        } else {
            conn.execute(
                "DELETE FROM reading_progress WHERE chapter_id = ?1 AND updated_at = 0",
                params![chapter_id],
            )
            .map_err(|e| format!("failed marking chapter unread: {e}"))?;
            conn.execute(
                "UPDATE reading_progress SET is_read = 0, last_page = 0 WHERE chapter_id = ?1",
                params![chapter_id],
            )
            .map_err(|e| format!("failed marking chapter unread: {e}"))?;
        }
    }
    Ok(())
}

/// Removes every chapter's progress of one comic: it leaves the history and
/// "Continue" starts from the first chapter again.
pub(crate) fn reset_comic_progress_conn(conn: &Connection, comic: &Key) -> Result<(), String> {
    conn.execute(
        r#"
      DELETE FROM reading_progress
      WHERE chapter_id IN (
        SELECT ch.id FROM chapters ch
        INNER JOIN comics c ON c.id = ch.comic_id
        WHERE c.source_path = ?1
      )
      "#,
        params![comic],
    )
    .map_err(|e| format!("failed resetting comic progress: {e}"))?;
    Ok(())
}
