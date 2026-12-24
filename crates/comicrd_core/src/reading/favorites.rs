//! Favourite comics.

use std::path::Path;

use rusqlite::{Connection, params};

use crate::ComicRdCore;
use crate::comic::chapters::comic_title_for_path;
use crate::db::keys::{Key, LibraryRoot};
use crate::db::now_ts;
use crate::library::{library_root, stored_key};
use crate::model::Favorite;

impl ComicRdCore {
    pub fn list_favorites(&self) -> Result<Vec<Favorite>, String> {
        let conn = self.db()?;
        match library_root(&conn) {
            Ok(root) => list_favorites_conn(&conn, &root),
            Err(_) => Ok(Vec::new()),
        }
    }

    pub fn add_favorite(&self, comic_source_path: &str) -> Result<i64, String> {
        let conn = self.db()?;
        let comic = library_root(&conn)?.require_key(comic_source_path)?;
        let id = add_favorite_conn(&conn, &comic)?;
        Ok(id)
    }

    pub fn remove_favorite(&self, comic_source_path: &str) -> Result<(), String> {
        let conn = self.db()?;
        match stored_key(&conn, comic_source_path) {
            Some(comic) => remove_favorite_conn(&conn, &comic),
            None => Ok(()),
        }
    }

    pub fn is_favorited(&self, comic_source_path: &str) -> Result<bool, String> {
        let conn = self.db()?;
        match stored_key(&conn, comic_source_path) {
            Some(comic) => is_favorited_conn(&conn, &comic),
            None => Ok(false),
        }
    }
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
            favorite.comic_title = comic_title_for_path(Path::new(&favorite.comic_source_path));
        }
    }
    Ok(favorites)
}

pub(crate) fn add_favorite_conn(conn: &Connection, comic: &Key) -> Result<i64, String> {
    conn.execute(
        "INSERT OR IGNORE INTO favorites (comic_source_path, created_at) VALUES (?1, ?2)",
        params![comic, now_ts()],
    )
    .map_err(|e| format!("failed adding favorite: {e}"))?;
    Ok(conn.last_insert_rowid())
}

pub(crate) fn remove_favorite_conn(conn: &Connection, comic: &Key) -> Result<(), String> {
    conn.execute(
        "DELETE FROM favorites WHERE comic_source_path = ?1",
        params![comic],
    )
    .map_err(|e| format!("failed removing favorite: {e}"))?;
    Ok(())
}

pub(crate) fn is_favorited_conn(conn: &Connection, comic: &Key) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM favorites WHERE comic_source_path = ?1)",
        params![comic],
        |row| row.get(0),
    )
    .map_err(|e| format!("failed checking favorite: {e}"))
}
