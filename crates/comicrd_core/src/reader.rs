use std::path::Path;

use rusqlite::{params, Connection};

use crate::chapter::comic_title_for_path;
use crate::database::now_ts;
use crate::keys::{Key, LibraryRoot};
use crate::{
    PageBookmark, Favorite, ReadingHistoryEntry, ReadingProgress, SavePageBookmarkPayload,
    SaveProgressPayload,
};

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

pub(crate) fn add_page_bookmark_conn(
    conn: &Connection,
    payload: SavePageBookmarkPayload,
) -> Result<i64, String> {
    conn.execute(
        "INSERT INTO page_bookmarks (chapter_id, page, created_at, note) VALUES (?1, ?2, ?3, ?4)",
        params![
            payload.chapter_id,
            payload.page,
            now_ts(),
            payload.note.unwrap_or_default()
        ],
    )
    .map_err(|e| format!("failed creating bookmark: {e}"))?;
    Ok(conn.last_insert_rowid())
}

pub(crate) fn remove_page_bookmark_conn(conn: &Connection, bookmark_id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM page_bookmarks WHERE id = ?1", params![bookmark_id])
        .map_err(|e| format!("failed deleting bookmark: {e}"))?;
    Ok(())
}

pub(crate) fn list_page_bookmarks_conn(
    conn: &Connection,
    chapter_id: i64,
) -> Result<Vec<PageBookmark>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, chapter_id, page, created_at, note FROM page_bookmarks WHERE chapter_id = ?1 ORDER BY page ASC, created_at DESC",
        )
        .map_err(|e| format!("failed preparing bookmarks query: {e}"))?;
    let rows = stmt
        .query_map(params![chapter_id], |row| {
            Ok(PageBookmark {
                id: row.get(0)?,
                chapter_id: row.get(1)?,
                page: row.get(2)?,
                created_at: row.get(3)?,
                note: row.get(4)?,
            })
        })
        .map_err(|e| format!("failed querying bookmarks: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed collecting bookmarks: {e}"))
}

pub(crate) fn list_favorites_conn(
    conn: &Connection,
    root: &LibraryRoot,
) -> Result<Vec<Favorite>, String> {
    let mut stmt = conn
        .prepare(
            r#"
      SELECT cb.id, cb.comic_source_path, COALESCE(c.title, ''), cb.created_at
      FROM favorites cb
      LEFT JOIN comics c ON c.source_path = cb.comic_source_path
      ORDER BY cb.created_at DESC
      "#,
        )
        .map_err(|e| format!("failed preparing favorites query: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Favorite {
                id: row.get(0)?,
                comic_source_path: root.path_of(&row.get(1)?),
                comic_title: row.get(2)?,
                created_at: row.get(3)?,
            })
        })
        .map_err(|e| format!("failed querying favorites: {e}"))?;
    let mut favorites = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed collecting favorites: {e}"))?;
    for favorite in &mut favorites {
        if favorite.comic_title.trim().is_empty() {
            favorite.comic_title =
                comic_title_for_path(Path::new(&favorite.comic_source_path));
        }
    }
    Ok(favorites)
}

pub(crate) fn add_favorite_conn(
    conn: &Connection,
    comic: &Key,
) -> Result<i64, String> {
    conn.execute(
        "INSERT OR IGNORE INTO favorites (comic_source_path, created_at) VALUES (?1, ?2)",
        params![comic, now_ts()],
    )
    .map_err(|e| format!("failed adding favorite: {e}"))?;
    Ok(conn.last_insert_rowid())
}

pub(crate) fn remove_favorite_conn(
    conn: &Connection,
    comic: &Key,
) -> Result<(), String> {
    conn.execute(
        "DELETE FROM favorites WHERE comic_source_path = ?1",
        params![comic],
    )
    .map_err(|e| format!("failed removing favorite: {e}"))?;
    Ok(())
}

pub(crate) fn is_favorited_conn(
    conn: &Connection,
    comic: &Key,
) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM favorites WHERE comic_source_path = ?1)",
        params![comic],
        |row| row.get(0),
    )
    .map_err(|e| format!("failed checking favorite: {e}"))
}

pub(crate) fn add_bookmark_conn(
    conn: &Connection,
    chapter: &Key,
    comic: &Key,
) -> Result<i64, String> {
    conn.execute(
        "INSERT OR IGNORE INTO bookmarks (chapter_source_path, comic_source_path, created_at) VALUES (?1, ?2, ?3)",
        params![chapter, comic, now_ts()],
    )
    .map_err(|e| format!("failed adding bookmark: {e}"))?;
    Ok(conn.last_insert_rowid())
}

/// Bookmarks the chapter with this id (a no-op when it already is, or when
/// the chapter is unknown).
pub(crate) fn bookmark_chapter_by_id_conn(
    conn: &Connection,
    chapter_id: i64,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR IGNORE INTO bookmarks (chapter_source_path, comic_source_path, created_at)
         SELECT ch.source_path, c.source_path, ?2
         FROM chapters ch JOIN comics c ON c.id = ch.comic_id
         WHERE ch.id = ?1",
        params![chapter_id, now_ts()],
    )
    .map_err(|e| format!("failed bookmarking chapter: {e}"))?;
    Ok(())
}

pub(crate) fn remove_bookmark_conn(
    conn: &Connection,
    chapter: &Key,
) -> Result<(), String> {
    conn.execute(
        "DELETE FROM bookmarks WHERE chapter_source_path = ?1",
        params![chapter],
    )
    .map_err(|e| format!("failed removing bookmark: {e}"))?;
    Ok(())
}

pub(crate) fn list_bookmarks_conn(
    conn: &Connection,
    root: &LibraryRoot,
    comic: &Key,
) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT chapter_source_path FROM bookmarks WHERE comic_source_path = ?1 ORDER BY created_at DESC",
        )
        .map_err(|e| format!("failed preparing list bookmarks: {e}"))?;
    let rows = stmt
        .query_map(params![comic], |row| Ok(root.path_of(&row.get(0)?)))
        .map_err(|e| format!("failed listing bookmarks: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed reading bookmark row: {e}"))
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

pub(crate) fn list_comics_with_progress_conn(
    conn: &Connection,
    root: &LibraryRoot,
) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            r#"
            SELECT DISTINCT c.source_path
            FROM reading_progress r
            INNER JOIN chapters ch ON ch.id = r.chapter_id
            INNER JOIN comics c ON c.id = ch.comic_id
            "#,
        )
        .map_err(|e| format!("failed preparing comics-with-progress query: {e}"))?;
    let rows = stmt
        .query_map([], |row| Ok(root.path_of(&row.get(0)?)))
        .map_err(|e| format!("failed querying comics with progress: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed collecting comics with progress: {e}"))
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
pub(crate) fn reset_comic_progress_conn(
    conn: &Connection,
    comic: &Key,
) -> Result<(), String> {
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
