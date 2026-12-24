//! The library folder in use, and the folders used before.

pub(crate) mod last_listing;
pub(crate) mod listing;
pub(crate) mod scan;
pub(crate) mod source;
pub(crate) mod watch;

use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};
use walkdir::WalkDir;

use crate::ComicRdCore;
use crate::db::keys::{Key, LibraryRoot};
use crate::db::now_ts;
use crate::model::Library;
use crate::settings::get_library_source_setting;

impl ComicRdCore {
    pub fn add_library(&self, path: &str) -> Result<i64, String> {
        let conn = self.db()?;
        add_library_conn(&conn, path)
    }
}

/// The library in use, with its row (written when there is none yet) and the
/// key of a comic in it. An error for a comic outside it.
pub(crate) fn find_library_for_comic(
    conn: &Connection,
    comic_source_path: &str,
) -> Result<(i64, LibraryRoot, Key), String> {
    let root = library_root(conn)?;
    let comic = root.require_key(comic_source_path)?;
    let ts = now_ts();
    conn.execute(
        r#"
      INSERT INTO libraries (path, created_at, updated_at)
      VALUES (?1, ?2, ?3)
      ON CONFLICT(path) DO UPDATE SET updated_at=excluded.updated_at
      "#,
        params![root.as_str(), ts, ts],
    )
    .map_err(|e| format!("failed upserting library from settings: {e}"))?;
    let library_id = conn
        .query_row(
            "SELECT id FROM libraries WHERE path = ?1",
            params![root.as_str()],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|e| format!("failed selecting library id from settings: {e}"))?;
    Ok((library_id, root, comic))
}

/// The entries of a library folder, sorted, each as the folder with a name
/// added: exactly the paths `LibraryRoot::path_of` gives back. (The paths of
/// the walk itself are not, for a folder written with separators to spare.)
pub(crate) fn library_entries(folder: &Path) -> Vec<PathBuf> {
    let mut entries = WalkDir::new(folder)
        .min_depth(1)
        .max_depth(1)
        .into_iter()
        .filter_map(|e| e.ok())
        .map(|e| folder.join(e.file_name()))
        .collect::<Vec<_>>();
    entries.sort();
    entries
}

pub(crate) fn add_library_conn(conn: &Connection, path: &str) -> Result<i64, String> {
    let ts = now_ts();
    conn.execute(
        r#"
      INSERT INTO libraries (path, created_at, updated_at)
      VALUES (?1, ?2, ?3)
      ON CONFLICT(path) DO UPDATE SET updated_at=excluded.updated_at
      "#,
        params![path, ts, ts],
    )
    .map_err(|e| format!("failed upserting library: {e}"))?;
    conn.query_row(
        "SELECT id FROM libraries WHERE path = ?1",
        params![path],
        |row| row.get::<_, i64>(0),
    )
    .map_err(|e| format!("failed selecting library id: {e}"))
}

pub(crate) fn list_libraries_conn(conn: &Connection) -> Result<Vec<Library>, String> {
    let mut stmt = conn
        .prepare("SELECT id, path, created_at, updated_at FROM libraries ORDER BY updated_at DESC")
        .map_err(|e| format!("failed preparing query: {e}"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Library {
                id: row.get(0)?,
                path: row.get(1)?,
                created_at: row.get(2)?,
                updated_at: row.get(3)?,
            })
        })
        .map_err(|e| format!("failed querying libraries: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed collecting libraries: {e}"))
}

/// The library folders that are there right now, the one in use included even
/// when it has no row.
pub(crate) fn available_library_roots(
    libraries: &[Library],
    current: Option<LibraryRoot>,
) -> Vec<LibraryRoot> {
    libraries
        .iter()
        .filter_map(|library| LibraryRoot::new(library.path.as_str()))
        .chain(current)
        .filter(|root| Path::new(root.as_str()).exists())
        .collect()
}

/// The library folder in use, which stored keys are relative to.
pub(crate) fn library_root(conn: &Connection) -> Result<LibraryRoot, String> {
    LibraryRoot::new(get_library_source_setting(conn)?)
        .ok_or_else(|| "library_source_input is empty".to_string())
}

/// The key of a path in the library in use; `None` for a path outside it, or
/// without a library: nothing is stored about either.
pub(crate) fn stored_key(conn: &Connection, path: &str) -> Option<Key> {
    library_root(conn).ok()?.key_of(path)
}
