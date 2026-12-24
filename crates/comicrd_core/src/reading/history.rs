//! The comics read last.

use rusqlite::Connection;

use crate::ComicRdCore;
use crate::comic::info::retitle_from_comic_info;
use crate::db::keys::LibraryRoot;
use crate::library::library_root;
use crate::model::ReadingHistoryEntry;

impl ComicRdCore {
    pub fn list_reading_history(&self) -> Result<Vec<ReadingHistoryEntry>, String> {
        let conn = self.db()?;
        let Ok(root) = library_root(&conn) else {
            return Ok(Vec::new());
        };
        let mut history = list_reading_history_conn(&conn, &root)?;
        retitle_from_comic_info(&conn, &root, &mut history, |entry| {
            (&entry.chapter_source_path, &mut entry.chapter_title)
        })?;
        Ok(history)
    }
}

pub(crate) fn list_reading_history_conn(
    conn: &Connection,
    root: &LibraryRoot,
) -> Result<Vec<ReadingHistoryEntry>, String> {
    let mut stmt = conn
        .prepare(
            r#"
          SELECT comic_path, comic_title, chapter_title, chapter_path,
                 chapter_id, last_page, total_pages, is_read, updated_at
          FROM (
            SELECT
              c.source_path AS comic_path,
              c.title AS comic_title,
              ch.title AS chapter_title,
              ch.source_path AS chapter_path,
              ch.id AS chapter_id,
              r.last_page AS last_page,
              r.total_pages AS total_pages,
              r.is_read AS is_read,
              r.updated_at AS updated_at,
              -- One row per comic: the most recently written chapter. Chapters
              -- written in the same second (scrolling out of one into the next
              -- writes both) go to the later chapter, never to both.
              ROW_NUMBER() OVER (
                PARTITION BY c.id
                ORDER BY r.updated_at DESC, ch.chapter_index DESC, ch.id DESC
              ) AS latest
            FROM reading_progress r
            INNER JOIN chapters ch ON ch.id = r.chapter_id
            INNER JOIN comics c ON c.id = ch.comic_id
            -- updated_at 0: marked as read from the chapter list, never
            -- opened in the reader; that is not reading history.
            WHERE r.updated_at > 0
          )
          WHERE latest = 1
          ORDER BY updated_at DESC, comic_title ASC
          "#,
        )
        .map_err(|e| format!("failed preparing reading history query: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(ReadingHistoryEntry {
                comic_source_path: root.path_of(&row.get(0)?),
                comic_title: row.get(1)?,
                chapter_title: row.get(2)?,
                chapter_source_path: root.path_of(&row.get(3)?),
                chapter_id: row.get(4)?,
                last_page: row.get(5)?,
                total_pages: row.get(6)?,
                is_read: row.get::<_, i64>(7)? == 1,
                updated_at: row.get(8)?,
            })
        })
        .map_err(|e| format!("failed querying reading history: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed collecting reading history: {e}"))
}
