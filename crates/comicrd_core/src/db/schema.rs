//! The tables, and bringing an older database up to date.

use rusqlite::{Connection, params};

use crate::db::now_ts;

pub(crate) fn run_migrations(conn: &Connection) -> Result<(), String> {
    // Migration: rename old tables to new names if they exist.
    // Order matters: bookmarks → page_bookmarks first, then chapter_favorites → bookmarks.
    conn.execute_batch(
        r#"
      -- Rename bookmarks (page-level) → page_bookmarks
      SELECT 1 FROM sqlite_master WHERE type='table' AND name='bookmarks';
      "#,
    )
    .ok();
    let has_bookmarks: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='bookmarks'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);
    let has_page_bookmarks: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='page_bookmarks'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);
    if has_bookmarks && !has_page_bookmarks {
        let _ = conn.execute_batch("ALTER TABLE bookmarks RENAME TO page_bookmarks;");
        let _ = conn.execute_batch(
            "ALTER INDEX idx_bookmarks_chapter_id RENAME TO idx_page_bookmarks_chapter_id;",
        );
    }

    // Rename chapter_favorites → bookmarks
    let has_chapter_favorites: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='chapter_favorites'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);
    let has_bookmarks_new: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='bookmarks'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);
    if has_chapter_favorites && !has_bookmarks_new {
        let _ = conn.execute_batch("ALTER TABLE chapter_favorites RENAME TO bookmarks;");
        let _ = conn.execute_batch(
            "ALTER INDEX idx_chapter_favorites_comic RENAME TO idx_bookmarks_comic;",
        );
    }

    // Rename comic_bookmarks → favorites
    let has_comic_bookmarks: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='comic_bookmarks'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);
    let has_favorites: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='favorites'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(false);
    if has_comic_bookmarks && !has_favorites {
        let _ = conn.execute_batch("ALTER TABLE comic_bookmarks RENAME TO favorites;");
    }

    conn.execute_batch(
        r#"
      CREATE TABLE IF NOT EXISTS libraries (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        path TEXT NOT NULL UNIQUE,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
      );

      -- Below, source_path in comics and chapters, comic_source_path and
      -- chapter_source_path, comic_info.source_path and comic_meta.comic_path
      -- hold keys: paths relative to the library folder, names joined by "/"
      -- (keys.rs). The only absolute paths stored are library folders:
      -- libraries.path and the library_source_input setting. library_id says
      -- under which of them a comic was seen last. Databases from before that
      -- (user_version 0) are changed by key_migration.rs.
      CREATE TABLE IF NOT EXISTS comics (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        library_id INTEGER NOT NULL,
        title TEXT NOT NULL,
        source_path TEXT NOT NULL UNIQUE,
        source_type TEXT NOT NULL,
        date_modified INTEGER NOT NULL,
        size_bytes INTEGER NOT NULL DEFAULT 0,
        FOREIGN KEY(library_id) REFERENCES libraries(id) ON DELETE CASCADE
      );

      CREATE TABLE IF NOT EXISTS chapters (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        comic_id INTEGER NOT NULL,
        title TEXT NOT NULL,
        chapter_index INTEGER NOT NULL,
        source_path TEXT NOT NULL UNIQUE,
        source_type TEXT NOT NULL,
        page_count INTEGER NOT NULL,
        date_modified INTEGER NOT NULL,
        size_bytes INTEGER NOT NULL DEFAULT 0,
        FOREIGN KEY(comic_id) REFERENCES comics(id) ON DELETE CASCADE
      );

      CREATE TABLE IF NOT EXISTS reading_progress (
        chapter_id INTEGER PRIMARY KEY,
        last_page INTEGER NOT NULL,
        total_pages INTEGER NOT NULL,
        is_read INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        FOREIGN KEY(chapter_id) REFERENCES chapters(id) ON DELETE CASCADE
      );

      CREATE TABLE IF NOT EXISTS page_bookmarks (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        chapter_id INTEGER NOT NULL,
        page INTEGER NOT NULL,
        created_at INTEGER NOT NULL,
        note TEXT NOT NULL DEFAULT '',
        FOREIGN KEY(chapter_id) REFERENCES chapters(id) ON DELETE CASCADE
      );

      CREATE TABLE IF NOT EXISTS app_settings (
        key TEXT PRIMARY KEY,
        value_json TEXT NOT NULL,
        updated_at INTEGER NOT NULL
      );

      CREATE TABLE IF NOT EXISTS favorites (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        comic_source_path TEXT NOT NULL UNIQUE,
        created_at INTEGER NOT NULL
      );

      CREATE TABLE IF NOT EXISTS bookmarks (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        chapter_source_path TEXT NOT NULL UNIQUE,
        comic_source_path TEXT NOT NULL,
        created_at INTEGER NOT NULL
      );

      -- ComicInfo.xml as read from one source (a comic folder or a chapter),
      -- with the source's modified time: it is read again only when that
      -- changes. A row with only NULLs records "no ComicInfo.xml here".
      CREATE TABLE IF NOT EXISTS comic_info (
        source_path TEXT PRIMARY KEY,
        modified_at INTEGER NOT NULL,
        title TEXT,
        number TEXT,
        series TEXT,
        summary TEXT,
        genres TEXT,
        writer TEXT,
        artist TEXT,
        publisher TEXT,
        year INTEGER
      );

      -- What a comic shows (detail page, genre filter): its own ComicInfo.xml,
      -- else the first chapter's. Genres are stored one per line.
      CREATE TABLE IF NOT EXISTS comic_meta (
        comic_path TEXT PRIMARY KEY,
        series TEXT,
        summary TEXT,
        genres TEXT,
        writer TEXT,
        artist TEXT,
        publisher TEXT,
        year INTEGER
      );

      -- The page list of a chapter (names and sizes, as JSON) with what its
      -- source looked like when it was listed: an archive's modified time,
      -- or a fingerprint of a folder's pages, and the size in bytes. The
      -- list is served again while the source still looks the same, so
      -- opening a chapter does not read its archive every time.
      CREATE TABLE IF NOT EXISTS chapter_pages (
        chapter_id INTEGER PRIMARY KEY,
        source_stamp INTEGER NOT NULL,
        source_size INTEGER NOT NULL,
        pages TEXT NOT NULL,
        FOREIGN KEY(chapter_id) REFERENCES chapters(id) ON DELETE CASCADE
      );

      DROP TABLE IF EXISTS settings;
      "#,
    )
    .map_err(|e| format!("failed running migrations: {e}"))?;

    add_column_if_missing(conn, "comics", "size_bytes", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "chapters", "size_bytes", "INTEGER NOT NULL DEFAULT 0")?;

    conn.execute_batch(
        r#"
      CREATE INDEX IF NOT EXISTS idx_chapters_comic_id ON chapters(comic_id);
      CREATE INDEX IF NOT EXISTS idx_chapters_chapter_index ON chapters(chapter_index);
      CREATE INDEX IF NOT EXISTS idx_page_bookmarks_chapter_id ON page_bookmarks(chapter_id);
      CREATE INDEX IF NOT EXISTS idx_bookmarks_comic ON bookmarks(comic_source_path);
      CREATE INDEX IF NOT EXISTS idx_reading_progress_updated_at ON reading_progress(updated_at);
      CREATE INDEX IF NOT EXISTS idx_comics_date_modified ON comics(date_modified);
      CREATE INDEX IF NOT EXISTS idx_libraries_updated_at ON libraries(updated_at);
      "#,
    )
    .map_err(|e| format!("failed creating indexes: {e}"))?;

    // Migration: history_key is no longer used. source_path is the source of
    // truth for comics and chapters. The created_at/updated_at columns on
    // comics and chapters were written but never read, so they are dropped.
    drop_dead_columns(conn)?;

    let ts = now_ts();
    let defaults = [
        ("arrow_navigation_enabled", "false"),
        ("default_zoom", "1"),
        ("page_gap", "10"),
        ("unlimited_scroll", "false"),
        ("library_sort_by", "\"name\""),
        ("library_sort_dir", "\"asc\""),
        ("library_view_mode", "\"library\""),
        ("library_display_mode", "\"grid\""),
        ("chapter_sort_by", "\"chapter_index\""),
        ("chapter_sort_dir", "\"asc\""),
        ("image_pipeline_profile", "\"balanced\""),
        ("library_source_input", "\"\""),
        ("app_theme", "\"light\""),
        ("app_locale", "\"en\""),
    ];
    for (key, value_json) in defaults {
        conn.execute(
            "INSERT OR IGNORE INTO app_settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)",
            params![key, value_json, ts],
        )
        .map_err(|e| format!("failed seeding default setting {key}: {e}"))?;
    }
    // Unlimited scroll now always chains the previous chapter in as well, so
    // the separate "scroll up" switch (and its stored value) is gone.
    conn.execute(
        "DELETE FROM app_settings WHERE key = 'unlimited_scroll_up'",
        [],
    )
    .map_err(|e| format!("failed removing retired setting: {e}"))?;
    Ok(())
}

fn add_column_if_missing(
    conn: &Connection,
    table: &str,
    column: &str,
    column_ddl: &str,
) -> Result<(), String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|e| format!("failed inspecting {table} schema: {e}"))?;
    let mut exists = false;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("failed reading {table} schema: {e}"))?;
    while let Some(row) = rows
        .next()
        .map_err(|e| format!("failed iterating {table} schema: {e}"))?
    {
        let name: String = row
            .get(1)
            .map_err(|e| format!("failed reading column name: {e}"))?;
        if name == column {
            exists = true;
            break;
        }
    }
    drop(rows);
    stmt = conn
        .prepare("SELECT 1")
        .map_err(|e| format!("failed preparing noop: {e}"))?;
    drop(stmt);
    if !exists {
        let sql = format!("ALTER TABLE {table} ADD COLUMN {column} {column_ddl}");
        conn.execute(&sql, [])
            .map_err(|e| format!("failed adding {table}.{column}: {e}"))?;
    }
    Ok(())
}

fn drop_dead_columns(conn: &Connection) -> Result<(), String> {
    for index in ["idx_comics_history_key", "idx_chapters_history_key"] {
        let _ = conn.execute(&format!("DROP INDEX IF EXISTS {index}"), []);
    }
    for table in ["comics", "chapters"] {
        for column in ["history_key", "created_at", "updated_at"] {
            let sql = format!("ALTER TABLE {table} DROP COLUMN {column}");
            match conn.execute(&sql, []) {
                Ok(_) => {}
                Err(e) => {
                    if e.to_string().contains("no such column") {
                        continue;
                    }
                    return Err(format!("failed dropping {table}.{column}: {e}"));
                }
            }
        }
    }
    Ok(())
}
