//! How far a chapter was read.

use rusqlite::{Connection, params};

use crate::ComicRdCore;
use crate::db::now_ts;
use crate::model::{ReadingProgress, SaveProgressPayload};

impl ComicRdCore {
    pub fn save_progress(&self, payload: SaveProgressPayload) -> Result<(), String> {
        let conn = self.db()?;
        save_progress_conn(&conn, &payload)?;
        self.clear_library_list_cache();
        Ok(())
    }

    pub fn get_progress(&self, chapter_id: i64) -> Result<Option<ReadingProgress>, String> {
        let conn = self.db()?;
        get_progress_conn(&conn, chapter_id)
    }
}

pub(crate) fn save_progress_conn(
    conn: &Connection,
    payload: &SaveProgressPayload,
) -> Result<(), String> {
    let ts = now_ts();
    conn.execute(
        r#"
      INSERT INTO reading_progress (chapter_id, last_page, total_pages, is_read, updated_at)
      VALUES (?1, ?2, ?3, ?4, ?5)
      ON CONFLICT(chapter_id) DO UPDATE SET
        last_page=excluded.last_page,
        total_pages=excluded.total_pages,
        is_read=excluded.is_read,
        updated_at=excluded.updated_at
      "#,
        params![
            payload.chapter_id,
            payload.last_page,
            payload.total_pages,
            if payload.is_read { 1 } else { 0 },
            ts
        ],
    )
    .map_err(|e| format!("failed saving progress: {e}"))?;
    Ok(())
}

pub(crate) fn get_progress_conn(
    conn: &Connection,
    chapter_id: i64,
) -> Result<Option<ReadingProgress>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT chapter_id, last_page, total_pages, is_read FROM reading_progress WHERE chapter_id = ?1",
        )
        .map_err(|e| format!("failed preparing progress query: {e}"))?;
    let mut rows = stmt
        .query(params![chapter_id])
        .map_err(|e| format!("failed querying progress: {e}"))?;
    if let Some(row) = rows
        .next()
        .map_err(|e| format!("failed loading row: {e}"))?
    {
        return Ok(Some(ReadingProgress {
            chapter_id: row
                .get(0)
                .map_err(|e| format!("invalid progress row: {e}"))?,
            last_page: row
                .get(1)
                .map_err(|e| format!("invalid progress row: {e}"))?,
            total_pages: row
                .get(2)
                .map_err(|e| format!("invalid progress row: {e}"))?,
            is_read: row
                .get::<_, i64>(3)
                .map_err(|e| format!("invalid progress row: {e}"))?
                == 1,
        }));
    }
    Ok(None)
}
