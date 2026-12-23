//! Tries the change from absolute paths to keys on a copy of a real database.
//!
//! COMICRD_TEST_DB=/path/to/comicrd.db cargo test -p comicrd_core \
//!     --test real_database -- --ignored --nocapture
use comicrd_core::ComicRdCore;
use rusqlite::Connection;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

/// Every column that holds a path below the library folder.
const PATH_COLUMNS: [(&str, &str); 7] = [
    ("comics", "source_path"),
    ("chapters", "source_path"),
    ("favorites", "comic_source_path"),
    ("bookmarks", "chapter_source_path"),
    ("bookmarks", "comic_source_path"),
    ("comic_info", "source_path"),
    ("comic_meta", "comic_path"),
];

fn strings(conn: &Connection, sql: &str) -> Vec<String> {
    let mut stmt = conn.prepare(sql).expect("prepare");
    let rows = stmt.query_map([], |row| row.get(0)).expect("query");
    rows.collect::<Result<_, _>>().expect("rows")
}

/// Rows of a table, 0 for one an old database does not have yet.
fn count(conn: &Connection, table: &str) -> usize {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
        row.get::<_, i64>(0)
    })
    .map_or(0, |count| usize::try_from(count).expect("count"))
}

fn paths(conn: &Connection) -> Vec<Vec<String>> {
    PATH_COLUMNS
        .iter()
        .map(|(table, column)| {
            strings(
                conn,
                &format!("SELECT {column} FROM {table} ORDER BY rowid"),
            )
        })
        .collect()
}

/// The path of each row by its id.
fn paths_by_id(conn: &Connection, table: &str) -> HashMap<i64, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT id, source_path FROM {table}"))
        .expect("prepare");
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("query");
    rows.collect::<Result<_, _>>().expect("rows")
}

#[test]
#[ignore = "needs COMICRD_TEST_DB, the path of a database to try it on a copy of"]
fn a_real_database_changes_over_without_losing_anything() {
    let source = PathBuf::from(
        std::env::var_os("COMICRD_TEST_DB").expect("COMICRD_TEST_DB names no database"),
    );
    let temp = tempdir().expect("tempdir");
    let db = temp.path().join("comicrd.db");
    fs::copy(&source, &db).expect("copy the database");
    // What the app had not written into the file yet.
    let log = |path: &Path| PathBuf::from(format!("{}-wal", path.display()));
    if log(&source).exists() {
        fs::copy(log(&source), log(&db)).expect("copy its log");
    }

    let counted = [
        "comics",
        "chapters",
        "reading_progress",
        "page_bookmarks",
        "favorites",
        "bookmarks",
        "comic_info",
        "comic_meta",
    ];
    let conn = Connection::open(&db).expect("open the copy");
    let before = counted.map(|table| count(&conn, table));
    let old_paths = ["comics", "chapters"].map(|table| paths_by_id(&conn, table));
    let mut libraries = strings(&conn, "SELECT path FROM libraries");
    for value in strings(
        &conn,
        "SELECT value_json FROM app_settings WHERE key = 'library_source_input'",
    ) {
        libraries.push(serde_json::from_str(&value).expect("library setting"));
    }
    libraries.retain(|library| !library.is_empty());
    drop(conn);

    let core = ComicRdCore::open(temp.path()).expect("open the core");
    let changed_over = core.key_migration_for_test().is_some();
    let report = core.key_migration_for_test().cloned().unwrap_or_default();
    println!("{before:?} rows of {counted:?}");
    println!("changed over: {changed_over}, {report:#?}");
    // It has to work with the result as well.
    core.list_reading_history().expect("history");
    core.list_favorites().expect("favorites");
    core.list_comics_with_progress().expect("comics read");
    drop(core);

    let conn = Connection::open(&db).expect("open the result");
    let merged = [
        report.merged_comics,
        report.merged_chapters,
        report.merged_progress,
        report.merged_page_bookmarks,
        report.merged_favorites,
        report.merged_bookmarks,
        report.merged_comic_info,
        report.merged_comic_meta,
    ];
    for (index, table) in counted.iter().enumerate() {
        assert_eq!(
            count(&conn, table),
            before[index] - merged[index],
            "rows of {table}"
        );
    }
    let after = paths(&conn);
    for ((table, column), values) in PATH_COLUMNS.iter().zip(&after) {
        for value in values {
            for library in &libraries {
                let below = value.strip_prefix(library.trim_end_matches(['/', '\\']));
                assert!(
                    !below.is_some_and(|rest| rest.starts_with(['/', '\\'])),
                    "{table}.{column} still holds {value}"
                );
            }
        }
    }
    // Every row that stayed is named by the end of the path it had.
    if changed_over {
        let slashes = |path: &str| path.replace('\\', "/");
        for (table, old) in ["comics", "chapters"].iter().zip(&old_paths) {
            for (id, key) in paths_by_id(&conn, table) {
                let old = slashes(&old[&id]);
                let key = slashes(&key);
                assert!(
                    old == key || old.ends_with(&format!("/{key}")),
                    "{table} {id} was {old} and became {key}"
                );
            }
        }
    }
    drop(conn);

    let core = ComicRdCore::open(temp.path()).expect("open the core again");
    assert!(core.key_migration_for_test().is_none());
    drop(core);
    let conn = Connection::open(&db).expect("open the result again");
    assert_eq!(paths(&conn), after);
}
