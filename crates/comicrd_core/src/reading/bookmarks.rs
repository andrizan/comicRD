//! Marked pages and marked chapters.

use rusqlite::{Connection, params};

use crate::ComicRdCore;
use crate::db::keys::{Key, LibraryRoot};
use crate::db::now_ts;
use crate::library::{library_root, stored_key};
use crate::model::{PageBookmark, SavePageBookmarkPayload};

impl ComicRdCore {
    /// Bookmarks a page and, in the same transaction, its chapter: a marked
    /// page should also show up in the comic's chapter bookmarks. Removing
    /// the page bookmark leaves the chapter bookmark alone.
    pub fn add_page_bookmark(&self, payload: SavePageBookmarkPayload) -> Result<i64, String> {
        let conn = self.db()?;
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| format!("failed starting bookmark transaction: {e}"))?;
        let chapter_id = payload.chapter_id;
        let id = add_page_bookmark_conn(&tx, payload)?;
        bookmark_chapter_by_id_conn(&tx, chapter_id)?;
        tx.commit()
            .map_err(|e| format!("failed saving bookmark: {e}"))?;
        Ok(id)
    }

    pub fn remove_page_bookmark(&self, bookmark_id: i64) -> Result<(), String> {
        let conn = self.db()?;
        remove_page_bookmark_conn(&conn, bookmark_id)?;
        Ok(())
    }

    pub fn list_page_bookmarks(&self, chapter_id: i64) -> Result<Vec<PageBookmark>, String> {
        let conn = self.db()?;
        list_page_bookmarks_conn(&conn, chapter_id)
    }

    pub fn add_bookmark(
        &self,
        chapter_source_path: &str,
        comic_source_path: &str,
    ) -> Result<i64, String> {
        let conn = self.db()?;
        let root = library_root(&conn)?;
        add_bookmark_conn(
            &conn,
            &root.require_key(chapter_source_path)?,
            &root.require_key(comic_source_path)?,
        )
    }

    pub fn remove_bookmark(&self, chapter_source_path: &str) -> Result<(), String> {
        let conn = self.db()?;
        match stored_key(&conn, chapter_source_path) {
            Some(chapter) => remove_bookmark_conn(&conn, &chapter),
            None => Ok(()),
        }
    }

    pub fn list_bookmarks(&self, comic_source_path: &str) -> Result<Vec<String>, String> {
        let conn = self.db()?;
        let Ok(root) = library_root(&conn) else {
            return Ok(Vec::new());
        };
        match root.key_of(comic_source_path) {
            Some(comic) => list_bookmarks_conn(&conn, &root, &comic),
            None => Ok(Vec::new()),
        }
    }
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
    conn.execute(
        "DELETE FROM page_bookmarks WHERE id = ?1",
        params![bookmark_id],
    )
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

pub(crate) fn remove_bookmark_conn(conn: &Connection, chapter: &Key) -> Result<(), String> {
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
