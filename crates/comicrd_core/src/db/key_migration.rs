//! The one-time change of a database from absolute paths to [`Key`]s.
//!
//! Versions up to 2.x stored the full path of every comic and chapter. Each
//! of them becomes relative to the library folder it lies in, as recorded in
//! the database itself, so this also works for a backup from another PC or OS
//! whose folders do not exist here. Rows of two library folders that turn out
//! to name the same comic are merged; nothing is dropped otherwise.
//!
//! `PRAGMA user_version` says which kind of paths a database holds. Looking
//! at the values instead would not do: a comic folder named `K:` makes a key
//! that looks like a Windows path.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use rusqlite::{Connection, Transaction, TransactionBehavior, params};

use crate::db::keys::{Key, LibraryRoot, PathStyle};
use crate::db::write_log_to_file;
use crate::settings::get_library_source_setting;

/// `PRAGMA user_version` of a database that holds keys; 0 holds absolute
/// paths.
const HOLDS_KEYS: i64 = 1;

/// What the migration did, so a merge can be told from a loss.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyMigrationReport {
    /// Rows that named the same thing as another one, seen under another
    /// library folder, and were merged into it.
    pub merged_comics: usize,
    pub merged_chapters: usize,
    pub merged_progress: usize,
    pub merged_page_bookmarks: usize,
    pub merged_favorites: usize,
    pub merged_bookmarks: usize,
    pub merged_comic_info: usize,
    pub merged_comic_meta: usize,
    /// Absolute paths under no recorded library folder, left as they were.
    pub left_absolute: usize,
}

/// Turns the absolute paths of a database into keys, in one transaction, and
/// says what it did; `None` when there was nothing to do. With `db_path`, the
/// file is copied first (see [`back_up_before_keys`]).
pub(crate) fn migrate_to_keys(
    conn: &mut Connection,
    db_path: Option<&Path>,
) -> Result<Option<KeyMigrationReport>, String> {
    if holds_keys(conn)? {
        return Ok(None);
    }
    if !names_anything(conn)? {
        mark_as_keys(conn)?;
        return Ok(None);
    }
    if let Some(db_path) = db_path {
        back_up_before_keys(conn, db_path)?;
    }
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| format!("failed opening key migration transaction: {e}"))?;
    // Another instance of the app may have been faster.
    if holds_keys(&tx)? {
        return Ok(None);
    }
    let report = replace_paths(&tx)?;
    mark_as_keys(&tx)?;
    tx.commit()
        .map_err(|e| format!("failed committing key migration: {e}"))?;
    Ok(Some(report))
}

fn holds_keys(conn: &Connection) -> Result<bool, String> {
    conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
        .map(|version| version >= HOLDS_KEYS)
        .map_err(|e| format!("failed reading database version: {e}"))
}

/// Part of the transaction it runs in, like any other write.
fn mark_as_keys(conn: &Connection) -> Result<(), String> {
    conn.pragma_update(None, "user_version", HOLDS_KEYS)
        .map_err(|e| format!("failed writing database version: {e}"))
}

fn names_anything(conn: &Connection) -> Result<bool, String> {
    conn.query_row(
        r#"
      SELECT EXISTS(SELECT 1 FROM comics) OR EXISTS(SELECT 1 FROM chapters)
          OR EXISTS(SELECT 1 FROM favorites) OR EXISTS(SELECT 1 FROM bookmarks)
          OR EXISTS(SELECT 1 FROM comic_info) OR EXISTS(SELECT 1 FROM comic_meta)
      "#,
        [],
        |row| row.get(0),
    )
    .map_err(|e| format!("failed looking for stored paths: {e}"))
}

/// Copies the database to `comicrd.db.before-keys` next to it, or to the
/// first free name after that. Versions up to 2.x cannot read keys: this file
/// is the way back to them.
fn back_up_before_keys(conn: &Connection, db_path: &Path) -> Result<(), String> {
    write_log_to_file(conn)?;
    let mut copy = db_path.with_extension("db.before-keys");
    let mut number = 1;
    while copy.exists() {
        number += 1;
        copy = db_path.with_extension(format!("db.before-keys-{number}"));
    }
    if let Err(e) = fs::copy(db_path, &copy) {
        // Half a copy would pass for a backup.
        let _ = fs::remove_file(&copy);
        return Err(format!("failed backing up the database: {e}"));
    }
    Ok(())
}

/// A library folder the database knows.
struct Folder {
    /// Its `libraries` row; none when only the setting names it.
    id: Option<i64>,
    root: LibraryRoot,
    updated_at: i64,
    /// Whether it is the folder in use, whose rows win a merge.
    current: bool,
}

/// Where a stored path belongs: its key, and the folder that gave it (an
/// index into the folders). A path in no folder is its own key.
#[derive(Clone)]
struct Place {
    key: Key,
    folder: Option<usize>,
}

struct Folders(Vec<Folder>);

impl Folders {
    fn load(conn: &Connection) -> Result<Self, String> {
        let current = get_library_source_setting(conn)
            .ok()
            .and_then(LibraryRoot::recorded);
        let mut folders = Vec::new();
        for (id, path, updated_at) in rows(
            conn,
            "SELECT id, path, updated_at FROM libraries ORDER BY id",
            |row| Ok((row.get(0)?, row.get::<_, String>(1)?, row.get(2)?)),
        )? {
            let is_current = current
                .as_ref()
                .is_some_and(|current| current.is_same_folder(&path));
            if let Some(root) = LibraryRoot::recorded(path) {
                folders.push(Folder {
                    id: Some(id),
                    root,
                    updated_at,
                    current: is_current,
                });
            }
        }
        if let Some(root) = current.filter(|_| !folders.iter().any(|folder| folder.current)) {
            folders.push(Folder {
                id: None,
                root,
                updated_at: 0,
                current: true,
            });
        }
        Ok(Self(folders))
    }

    fn by_id(&self, library_id: i64) -> Option<usize> {
        self.0
            .iter()
            .position(|folder| folder.id == Some(library_id))
    }

    /// Places a stored path in its `home` folder, else in the longest folder
    /// that holds it.
    fn place(&self, path: &Key, home: Option<usize>) -> Place {
        let key_in = |index: usize| {
            let key = self.0[index].root.key_of(path.as_str())?;
            Some(Place {
                key,
                folder: Some(index),
            })
        };
        home.and_then(key_in)
            .or_else(|| {
                (0..self.0.len())
                    .filter_map(key_in)
                    .max_by_key(|place| place.folder.map(|index| self.0[index].root.depth()))
            })
            .unwrap_or_else(|| Place {
                key: path.clone(),
                folder: None,
            })
    }

    fn is_current(&self, place: &Place) -> bool {
        place.folder.is_some_and(|index| self.0[index].current)
    }

    fn updated_at(&self, place: &Place) -> Option<i64> {
        place.folder.map(|index| self.0[index].updated_at)
    }
}

struct ComicRow {
    id: i64,
    library_id: i64,
    path: Key,
    place: Place,
}

struct ChapterRow {
    id: i64,
    comic_id: i64,
    path: Key,
    place: Place,
    /// When its progress was written, if it has any.
    progress: Option<i64>,
}

fn replace_paths(tx: &Transaction<'_>) -> Result<KeyMigrationReport, String> {
    let folders = Folders::load(tx)?;
    let mut report = KeyMigrationReport::default();

    let comics = rows(
        tx,
        "SELECT id, library_id, source_path FROM comics ORDER BY id",
        |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, Key>(2)?)),
    )?
    .into_iter()
    .map(|(id, library_id, path)| ComicRow {
        id,
        library_id,
        place: folders.place(&path, folders.by_id(library_id)),
        path,
    })
    .collect::<Vec<_>>();
    let home_of: HashMap<i64, Option<usize>> = comics
        .iter()
        .map(|comic| (comic.id, comic.place.folder))
        .collect();
    let chapters = rows(
        tx,
        r#"
      SELECT ch.id, ch.comic_id, ch.source_path, r.updated_at
      FROM chapters ch
      LEFT JOIN reading_progress r ON r.chapter_id = ch.id
      ORDER BY ch.id
      "#,
        |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, Key>(2)?, row.get(3)?)),
    )?
    .into_iter()
    .map(|(id, comic_id, path, progress)| ChapterRow {
        id,
        comic_id,
        place: folders.place(&path, home_of.get(&comic_id).copied().flatten()),
        path,
        progress,
    })
    .collect::<Vec<_>>();

    // Every merge comes first and every key after it, so UNIQUE(source_path)
    // never sees two rows with one key.
    let kept_comic = pick_comics(&folders, &comics, &chapters);
    let kept_chapters = merge_chapters(tx, &chapters, &kept_comic, &mut report)?;
    for comic in &comics {
        let kept = kept_comic[&comic.id];
        if kept == comic.id {
            continue;
        }
        // Chapters only this folder had move over; the rest are merged by
        // now, so deleting the comic takes nothing with it.
        run(
            tx,
            "UPDATE chapters SET comic_id = ?1 WHERE comic_id = ?2",
            params![kept, comic.id],
        )?;
        run(tx, "DELETE FROM comics WHERE id = ?1", params![comic.id])?;
        report.merged_comics += 1;
    }
    for comic in comics.iter().filter(|c| kept_comic[&c.id] == c.id) {
        let library_id = comic
            .place
            .folder
            .and_then(|index| folders.0[index].id)
            .unwrap_or(comic.library_id);
        run(
            tx,
            "UPDATE comics SET source_path = ?1, library_id = ?2 WHERE id = ?3",
            params![comic.place.key, library_id, comic.id],
        )?;
    }
    for chapter in chapters.iter().filter(|c| kept_chapters.contains(&c.id)) {
        run(
            tx,
            "UPDATE chapters SET source_path = ?1 WHERE id = ?2",
            params![chapter.place.key, chapter.id],
        )?;
    }

    // The tables below name comics and chapters by path alone. A path that
    // has a row above goes where that row went, so the two still match.
    let comic_places: HashMap<Key, Place> = comics
        .into_iter()
        .map(|comic| (comic.path, comic.place))
        .collect();
    let chapter_places: HashMap<Key, Place> = chapters
        .into_iter()
        .map(|chapter| (chapter.path, chapter.place))
        .collect();
    let place_comic = |path: &Key| {
        comic_places
            .get(path)
            .cloned()
            .unwrap_or_else(|| folders.place(path, None))
    };
    let place_chapter = |path: &Key| {
        chapter_places
            .get(path)
            .cloned()
            .unwrap_or_else(|| folders.place(path, None))
    };
    let place_either = |path: &Key| {
        comic_places
            .get(path)
            .or_else(|| chapter_places.get(path))
            .cloned()
            .unwrap_or_else(|| folders.place(path, None))
    };

    let left = &mut report.left_absolute;
    for (path, place) in comic_places.iter().chain(&chapter_places) {
        count_left(path, place, left);
    }
    report.merged_favorites = replace_named(
        tx,
        ("favorites", "comic_source_path", "created_at"),
        place_comic,
        |_, created_at, rowid| Reverse((created_at, rowid)),
        left,
    )?;
    report.merged_bookmarks = replace_named(
        tx,
        ("bookmarks", "chapter_source_path", "created_at"),
        place_chapter,
        |_, created_at, rowid| Reverse((created_at, rowid)),
        left,
    )?;
    for path in rows(
        tx,
        "SELECT DISTINCT comic_source_path FROM bookmarks",
        |row| row.get::<_, Key>(0),
    )? {
        let place = place_comic(&path);
        count_left(&path, &place, left);
        run(
            tx,
            "UPDATE bookmarks SET comic_source_path = ?1 WHERE comic_source_path = ?2",
            params![place.key, path],
        )?;
    }
    report.merged_comic_info = replace_named(
        tx,
        ("comic_info", "source_path", "modified_at"),
        place_either,
        |place, modified_at, rowid| (folders.is_current(place), modified_at, Reverse(rowid)),
        left,
    )?;
    report.merged_comic_meta = replace_named(
        tx,
        ("comic_meta", "comic_path", "0"),
        place_comic,
        |place, _, rowid| {
            (
                folders.is_current(place),
                folders.updated_at(place),
                Reverse(rowid),
            )
        },
        left,
    )?;
    Ok(report)
}

/// For every comic row, the row that stays for its key: the one of the folder
/// in use, else the one read last, else the one of the folder used last, else
/// the oldest.
fn pick_comics(
    folders: &Folders,
    comics: &[ComicRow],
    chapters: &[ChapterRow],
) -> HashMap<i64, i64> {
    let mut last_read: HashMap<i64, i64> = HashMap::new();
    for chapter in chapters {
        if let Some(progress) = chapter.progress {
            let newest = last_read.entry(chapter.comic_id).or_insert(progress);
            *newest = progress.max(*newest);
        }
    }
    let mut kept = HashMap::with_capacity(comics.len());
    for group in group_by_key(comics, |comic| &comic.place.key) {
        let stays = group.iter().max_by_key(|comic| {
            (
                folders.is_current(&comic.place),
                last_read.get(&comic.id).copied(),
                folders.updated_at(&comic.place),
                Reverse(comic.id),
            )
        });
        if let Some(stays) = stays {
            kept.extend(group.iter().map(|comic| (comic.id, stays.id)));
        }
    }
    kept
}

/// Merges chapters with the same key and returns the ids that stay: the
/// chapter of the comic that stays, else the one read last, else the oldest.
/// It gets the newest progress and the page bookmarks of all of them.
fn merge_chapters(
    tx: &Transaction<'_>,
    chapters: &[ChapterRow],
    kept_comic: &HashMap<i64, i64>,
    report: &mut KeyMigrationReport,
) -> Result<std::collections::HashSet<i64>, String> {
    let mut kept = std::collections::HashSet::with_capacity(chapters.len());
    for group in group_by_key(chapters, |chapter| &chapter.place.key) {
        let Some(stays) = group.iter().max_by_key(|chapter| {
            (
                kept_comic.get(&chapter.comic_id) == Some(&chapter.comic_id),
                chapter.progress,
                Reverse(chapter.id),
            )
        }) else {
            continue;
        };
        kept.insert(stays.id);
        if group.len() == 1 {
            continue;
        }

        let newest = group
            .iter()
            .filter(|chapter| chapter.progress.is_some())
            .max_by_key(|chapter| (chapter.progress, chapter.id == stays.id));
        if let Some(newest) = newest.filter(|chapter| chapter.id != stays.id) {
            run(
                tx,
                "DELETE FROM reading_progress WHERE chapter_id = ?1",
                params![stays.id],
            )?;
            run(
                tx,
                "UPDATE reading_progress SET chapter_id = ?1 WHERE chapter_id = ?2",
                params![stays.id, newest.id],
            )?;
        }
        report.merged_progress += group
            .iter()
            .filter(|chapter| chapter.progress.is_some())
            .count()
            .saturating_sub(1);

        for other in group.iter().filter(|chapter| chapter.id != stays.id) {
            run(
                tx,
                "UPDATE page_bookmarks SET chapter_id = ?1 WHERE chapter_id = ?2",
                params![stays.id, other.id],
            )?;
            // Its progress and stored page list go with it.
            run(tx, "DELETE FROM chapters WHERE id = ?1", params![other.id])?;
            report.merged_chapters += 1;
        }
        report.merged_page_bookmarks += run(
            tx,
            r#"
          DELETE FROM page_bookmarks WHERE id IN (
            SELECT id FROM (
              SELECT id, ROW_NUMBER() OVER (
                PARTITION BY page, note ORDER BY created_at, id
              ) AS copy
              FROM page_bookmarks WHERE chapter_id = ?1
            ) WHERE copy > 1
          )
          "#,
            params![stays.id],
        )?;
    }
    Ok(kept)
}

/// Replaces the paths in a table that has one row per path. Of the rows that
/// end up with one key, the one with the highest `rank` (of its place, the
/// value of the third column and its rowid) stays. Returns how many went.
fn replace_named<R: Ord>(
    tx: &Transaction<'_>,
    (table, path_column, value_column): (&str, &str, &str),
    place_of: impl Fn(&Key) -> Place,
    rank: impl Fn(&Place, i64, i64) -> R,
    left_absolute: &mut usize,
) -> Result<usize, String> {
    struct NamedRow {
        rowid: i64,
        value: i64,
        place: Place,
    }
    let mut named = Vec::new();
    for (rowid, path, value) in rows(
        tx,
        &format!("SELECT rowid, {path_column}, {value_column} FROM {table} ORDER BY rowid"),
        |row| Ok((row.get(0)?, row.get::<_, Key>(1)?, row.get(2)?)),
    )? {
        let place = place_of(&path);
        count_left(&path, &place, left_absolute);
        named.push(NamedRow {
            rowid,
            value,
            place,
        });
    }
    let mut kept = Vec::with_capacity(named.len());
    for group in group_by_key(&named, |row| &row.place.key) {
        let Some(stays) = group
            .iter()
            .max_by_key(|row| rank(&row.place, row.value, row.rowid))
        else {
            continue;
        };
        kept.push(*stays);
        for other in group.iter().filter(|row| row.rowid != stays.rowid) {
            run(
                tx,
                &format!("DELETE FROM {table} WHERE rowid = ?1"),
                params![other.rowid],
            )?;
        }
    }
    let update = format!("UPDATE {table} SET {path_column} = ?1 WHERE rowid = ?2");
    for row in &kept {
        run(tx, &update, params![row.place.key, row.rowid])?;
    }
    Ok(named.len() - kept.len())
}

/// Counts a path that is in no known folder, unless it is no absolute path to
/// begin with.
fn count_left(path: &Key, place: &Place, left_absolute: &mut usize) {
    if place.folder.is_none() && PathStyle::of(path.as_str()).is_some() {
        *left_absolute += 1;
    }
}

fn group_by_key<'a, T>(rows: &'a [T], key: impl Fn(&'a T) -> &'a Key) -> Vec<Vec<&'a T>> {
    let mut groups: BTreeMap<&Key, Vec<&T>> = BTreeMap::new();
    for row in rows {
        groups.entry(key(row)).or_default().push(row);
    }
    groups.into_values().collect()
}

fn rows<T>(
    conn: &Connection,
    sql: &str,
    read: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String> {
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| format!("failed preparing key migration query: {e}"))?;
    let rows = stmt
        .query_map([], read)
        .map_err(|e| format!("failed reading stored paths: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed reading stored paths: {e}"))
}

fn run(conn: &Connection, sql: &str, params: impl rusqlite::Params) -> Result<usize, String> {
    conn.prepare_cached(sql)
        .and_then(|mut stmt| stmt.execute(params))
        .map_err(|e| format!("failed replacing stored paths: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::schema::run_migrations;

    /// A database as version 2.x left it, with `sql` on top.
    fn old_database(sql: &str) -> Connection {
        let conn = Connection::open_in_memory().expect("open");
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .expect("foreign keys");
        run_migrations(&conn).expect("schema");
        conn.execute_batch(sql).expect("old rows");
        conn
    }

    fn library(conn: &Connection, path: &str) {
        conn.execute(
            "UPDATE app_settings SET value_json = ?1 WHERE key = 'library_source_input'",
            params![serde_json::to_string(path).expect("json")],
        )
        .expect("setting");
    }

    fn migrate(conn: &mut Connection) -> KeyMigrationReport {
        migrate_to_keys(conn, None)
            .expect("migrate")
            .expect("something to migrate")
    }

    /// Every row of a query, columns joined by `|`.
    fn dump(conn: &Connection, sql: &str) -> Vec<String> {
        rows(conn, sql, |row| {
            let columns = (0..row.as_ref().column_count())
                .map(|index| {
                    Ok(match row.get::<_, rusqlite::types::Value>(index)? {
                        rusqlite::types::Value::Null => "-".to_string(),
                        rusqlite::types::Value::Integer(number) => number.to_string(),
                        rusqlite::types::Value::Text(text) => text,
                        other => format!("{other:?}"),
                    })
                })
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(columns.join("|"))
        })
        .expect("dump")
    }

    const PATHS: &str = r#"
      SELECT 'comic', source_path FROM comics
      UNION ALL SELECT 'chapter', source_path FROM chapters
      UNION ALL SELECT 'favorite', comic_source_path FROM favorites
      UNION ALL SELECT 'bookmark', chapter_source_path || ' of ' || comic_source_path FROM bookmarks
      UNION ALL SELECT 'info', source_path FROM comic_info
      UNION ALL SELECT 'meta', comic_path FROM comic_meta
      ORDER BY 1, 2
    "#;

    #[test]
    fn every_stored_path_becomes_relative_to_its_library() {
        let mut conn = old_database(
            r#"
          INSERT INTO libraries VALUES (1, '/mnt/komik/', 1, 1);
          INSERT INTO comics (id, library_id, title, source_path, source_type, date_modified) VALUES
            (1, 1, 'A', '/mnt/komik/Comic A', 'folder', 1),
            (2, 1, 'B', '/mnt/komik/Comic B.cbz', 'cbz', 1);
          INSERT INTO chapters (id, comic_id, title, chapter_index, source_path, source_type, page_count, date_modified) VALUES
            (1, 1, '1', 1, '/mnt/komik/Comic A/Vol 1/1.cbz', 'cbz', 9, 1),
            (2, 2, 'Chapter 1', 1, '/mnt/komik/Comic B.cbz', 'cbz', 9, 1);
          INSERT INTO reading_progress VALUES (1, 3, 9, 0, 100);
          INSERT INTO page_bookmarks VALUES (1, 1, 3, 100, 'note');
          INSERT INTO favorites VALUES (1, '/mnt/komik/Comic A', 5), (2, '/mnt/komik/Never Opened', 6);
          INSERT INTO bookmarks VALUES (1, '/mnt/komik/Comic A/Vol 1/1.cbz', '/mnt/komik/Comic A', 5);
          INSERT INTO comic_info (source_path, modified_at, title) VALUES
            ('/mnt/komik/Comic A', 1, NULL), ('/mnt/komik/Comic A/Vol 1/1.cbz', 1, 'One');
          INSERT INTO comic_meta (comic_path, genres) VALUES ('/mnt/komik/Comic A', 'Drama');
          "#,
        );
        library(&conn, "/mnt/komik");

        assert_eq!(migrate(&mut conn), KeyMigrationReport::default());

        let paths = dump(&conn, PATHS);
        assert_eq!(
            paths,
            [
                "bookmark|Comic A/Vol 1/1.cbz of Comic A",
                "chapter|Comic A/Vol 1/1.cbz",
                "chapter|Comic B.cbz",
                "comic|Comic A",
                "comic|Comic B.cbz",
                "favorite|Comic A",
                "favorite|Never Opened",
                "info|Comic A",
                "info|Comic A/Vol 1/1.cbz",
                "meta|Comic A",
            ]
        );
        assert_eq!(
            dump(&conn, "SELECT * FROM reading_progress"),
            ["1|3|9|0|100"]
        );
        assert_eq!(
            dump(&conn, "SELECT * FROM page_bookmarks"),
            ["1|1|3|100|note"]
        );
        // The library folder is the one absolute path left.
        assert_eq!(dump(&conn, "SELECT path FROM libraries"), ["/mnt/komik/"]);

        // Once is enough, and once more would change nothing.
        assert_eq!(migrate_to_keys(&mut conn, None).expect("again"), None);
        conn.pragma_update(None, "user_version", 0).expect("reset");
        assert_eq!(migrate(&mut conn), KeyMigrationReport::default());
        assert_eq!(dump(&conn, PATHS), paths);
    }

    #[test]
    fn windows_paths_migrate_on_any_os() {
        let mut conn = old_database(
            r#"
          INSERT INTO libraries VALUES (1, 'D:\Komik', 1, 1), (2, '\\nas\Komik', 1, 1);
          INSERT INTO comics (id, library_id, title, source_path, source_type, date_modified) VALUES
            (1, 1, 'A', 'D:\Komik\Comic A', 'folder', 1),
            (2, 2, 'B', '\\nas\Komik\Comic B', 'folder', 1);
          INSERT INTO chapters (id, comic_id, title, chapter_index, source_path, source_type, page_count, date_modified) VALUES
            (1, 1, '1', 1, 'D:\Komik\Comic A\Chapter 1.cbz', 'cbz', 9, 1),
            (2, 2, '1', 1, '\\nas\Komik\Comic B\Chapter 1', 'folder', 9, 1);
          INSERT INTO favorites VALUES (1, 'd:/komik/Comic A', 5);
          INSERT INTO bookmarks VALUES (1, 'D:\Komik\Comic A\Chapter 1.cbz', 'D:\Komik\Comic A', 5);
          "#,
        );
        library(&conn, "D:\\Komik");

        assert_eq!(migrate(&mut conn), KeyMigrationReport::default());

        assert_eq!(
            dump(&conn, PATHS),
            [
                "bookmark|Comic A/Chapter 1.cbz of Comic A",
                "chapter|Comic A/Chapter 1.cbz",
                "chapter|Comic B/Chapter 1",
                "comic|Comic A",
                "comic|Comic B",
                "favorite|Comic A",
            ]
        );
    }

    #[test]
    fn a_comic_seen_in_two_libraries_becomes_one_and_keeps_what_was_read() {
        // The library was copied from /old to /new, which is in use. Chapter
        // 1 was read further in /old, chapter 2 in /new, chapter 3 only
        // exists in /old.
        let mut conn = old_database(
            r#"
          INSERT INTO libraries VALUES (1, '/old', 1, 900), (2, '/new', 1, 100);
          INSERT INTO comics (id, library_id, title, source_path, source_type, date_modified) VALUES
            (1, 1, 'old', '/old/Comic', 'folder', 1), (2, 2, 'new', '/new/Comic', 'folder', 1);
          INSERT INTO chapters (id, comic_id, title, chapter_index, source_path, source_type, page_count, date_modified) VALUES
            (11, 1, '1', 1, '/old/Comic/1', 'folder', 9, 1), (12, 1, '2', 2, '/old/Comic/2', 'folder', 9, 1),
            (13, 1, '3', 3, '/old/Comic/3', 'folder', 9, 1),
            (21, 2, '1', 1, '/new/Comic/1', 'folder', 9, 1), (22, 2, '2', 2, '/new/Comic/2', 'folder', 9, 1);
          INSERT INTO reading_progress VALUES
            (11, 8, 9, 1, 500), (12, 1, 9, 0, 510), (13, 2, 9, 0, 520),
            (21, 0, 9, 0, 400), (22, 7, 9, 0, 600);
          INSERT INTO page_bookmarks VALUES
            (1, 11, 4, 50, ''), (2, 21, 4, 60, ''), (3, 11, 5, 50, ''), (4, 21, 4, 70, 'same page'),
            (5, 13, 1, 50, '');
          INSERT INTO chapter_pages VALUES (11, 1, 1, '[]'), (21, 2, 2, '[]');
          INSERT INTO favorites VALUES (1, '/new/Comic', 80), (2, '/old/Comic', 70);
          INSERT INTO bookmarks VALUES
            (1, '/old/Comic/1', '/old/Comic', 70), (2, '/new/Comic/1', '/new/Comic', 80),
            (3, '/old/Comic/3', '/old/Comic', 70);
          INSERT INTO comic_info (source_path, modified_at, title) VALUES
            ('/old/Comic/1', 9, 'old'), ('/new/Comic/1', 3, 'new'), ('/old/Comic/3', 1, 'three');
          INSERT INTO comic_meta (comic_path, series) VALUES ('/old/Comic', 'old'), ('/new/Comic', 'new');
          "#,
        );
        library(&conn, "/new/");

        assert_eq!(
            migrate(&mut conn),
            KeyMigrationReport {
                merged_comics: 1,
                merged_chapters: 2,
                merged_progress: 2,
                merged_page_bookmarks: 1,
                merged_favorites: 1,
                merged_bookmarks: 1,
                merged_comic_info: 1,
                merged_comic_meta: 1,
                left_absolute: 0,
            }
        );

        assert_eq!(
            dump(
                &conn,
                "SELECT id, library_id, title, source_path FROM comics"
            ),
            ["2|2|new|Comic"]
        );
        assert_eq!(
            dump(
                &conn,
                r#"
              SELECT ch.id, ch.comic_id, ch.source_path, r.last_page, r.is_read, r.updated_at
              FROM chapters ch JOIN reading_progress r ON r.chapter_id = ch.id ORDER BY ch.id
              "#
            ),
            [
                "13|2|Comic/3|2|0|520",
                "21|2|Comic/1|8|1|500",
                "22|2|Comic/2|7|0|600"
            ]
        );
        assert_eq!(
            dump(
                &conn,
                "SELECT id, chapter_id, page, note FROM page_bookmarks ORDER BY id"
            ),
            ["1|21|4|", "3|21|5|", "4|21|4|same page", "5|13|1|"]
        );
        assert_eq!(dump(&conn, "SELECT chapter_id FROM chapter_pages"), ["21"]);
        assert_eq!(
            dump(&conn, "SELECT comic_source_path, created_at FROM favorites"),
            ["Comic|70"]
        );
        assert_eq!(
            dump(
                &conn,
                "SELECT chapter_source_path, comic_source_path, created_at FROM bookmarks ORDER BY 1"
            ),
            ["Comic/1|Comic|70", "Comic/3|Comic|70"]
        );
        assert_eq!(
            dump(
                &conn,
                "SELECT source_path, title FROM comic_info ORDER BY 1"
            ),
            ["Comic/1|new", "Comic/3|three"]
        );
        assert_eq!(
            dump(&conn, "SELECT comic_path, series FROM comic_meta"),
            ["Comic|new"]
        );
    }

    #[test]
    fn without_a_library_in_use_the_comic_read_last_stays() {
        let seed = |progress: &str| {
            let mut conn = old_database(&format!(
                r#"
              INSERT INTO libraries VALUES (1, '/a', 1, 100), (2, '/b', 1, 900);
              INSERT INTO comics (id, library_id, title, source_path, source_type, date_modified) VALUES
                (1, 1, 'a', '/a/Comic', 'folder', 1), (2, 2, 'b', '/b/Comic', 'folder', 1);
              INSERT INTO chapters (id, comic_id, title, chapter_index, source_path, source_type, page_count, date_modified) VALUES
                (1, 1, '1', 1, '/a/Comic/1', 'folder', 9, 1), (2, 2, '1', 1, '/b/Comic/1', 'folder', 9, 1);
              {progress}
              "#
            ));
            migrate(&mut conn);
            dump(
                &conn,
                "SELECT c.title, c.library_id, ch.id FROM comics c JOIN chapters ch ON ch.comic_id = c.id",
            )
        };
        assert_eq!(
            seed("INSERT INTO reading_progress VALUES (1, 1, 9, 0, 50), (2, 1, 9, 0, 40);"),
            ["a|1|1"]
        );
        // Only marked as read (time 0) still beats never touched.
        assert_eq!(
            seed("INSERT INTO reading_progress VALUES (1, 8, 9, 1, 0);"),
            ["a|1|1"]
        );
        // Nothing read: the library used last.
        assert_eq!(seed(""), ["b|2|2"]);
    }

    #[test]
    fn libraries_that_share_a_prefix_or_lie_in_each_other_stay_apart() {
        let mut conn = old_database(
            r#"
          INSERT INTO libraries VALUES (1, '/lib', 1, 1), (2, '/lib2', 1, 1), (3, '/lib/manga', 1, 1);
          INSERT INTO comics (id, library_id, title, source_path, source_type, date_modified) VALUES
            (1, 1, '', '/lib/Comic', 'folder', 1), (2, 2, '', '/lib2/Other', 'folder', 1),
            (3, 1, '', '/lib/manga', 'folder', 1), (4, 3, '', '/lib/manga/Deep', 'folder', 1);
          INSERT INTO chapters (id, comic_id, title, chapter_index, source_path, source_type, page_count, date_modified) VALUES
            (1, 3, '', 1, '/lib/manga/Flat.cbz', 'cbz', 1, 1), (2, 4, '', 1, '/lib/manga/Deep/1', 'folder', 1, 1);
          INSERT INTO favorites VALUES (1, '/lib2/Other', 1), (2, '/lib2/Unknown', 1), (3, '/lib/manga', 1);
          INSERT INTO bookmarks VALUES
            (1, '/lib/manga/Flat.cbz', '/lib/manga', 1), (2, '/lib/manga/Deep/1', '/lib/manga/Deep', 1);
          "#,
        );
        library(&conn, "/lib");

        assert_eq!(migrate(&mut conn), KeyMigrationReport::default());

        assert_eq!(
            dump(&conn, PATHS),
            [
                "bookmark|Deep/1 of Deep",
                // Follows its chapter's row, not the longer library.
                "bookmark|manga/Flat.cbz of manga",
                "chapter|Deep/1",
                "chapter|manga/Flat.cbz",
                "comic|Comic",
                "comic|Deep",
                "comic|Other",
                "comic|manga",
                "favorite|Other",
                "favorite|Unknown",
                "favorite|manga",
            ]
        );
    }

    #[test]
    fn a_path_in_no_known_library_stays_and_is_counted() {
        let mut conn = old_database(
            r#"
          INSERT INTO libraries VALUES (1, '/lib', 1, 1);
          INSERT INTO comics (id, library_id, title, source_path, source_type, date_modified) VALUES
            (1, 1, '', '/elsewhere/Comic', 'folder', 1);
          INSERT INTO favorites VALUES (1, 'E:\Gone\Comic', 1), (2, '/lib/Comic', 1);
          "#,
        );
        library(&conn, "/lib");

        assert_eq!(migrate(&mut conn).left_absolute, 2);
        assert_eq!(
            dump(&conn, PATHS),
            [
                "comic|/elsewhere/Comic",
                "favorite|Comic",
                "favorite|E:\\Gone\\Comic"
            ]
        );
    }

    #[test]
    fn a_name_with_a_backslash_survives_and_the_whole_filesystem_can_be_a_library() {
        let mut conn = old_database(
            r#"
          INSERT INTO libraries VALUES (1, '/', 1, 1);
          INSERT INTO comics (id, library_id, title, source_path, source_type, date_modified) VALUES
            (1, 1, '', '/AC\DC', 'folder', 1);
          INSERT INTO chapters (id, comic_id, title, chapter_index, source_path, source_type, page_count, date_modified) VALUES
            (1, 1, '', 1, '/AC\DC/K:\1.cbz', 'cbz', 1, 1);
          "#,
        );
        // Without a setting: the library row is enough.
        let report = migrate(&mut conn);
        assert_eq!(report.left_absolute, 0);
        if cfg!(windows) {
            // There a backslash always separates names.
            return;
        }
        assert_eq!(
            dump(&conn, PATHS),
            ["chapter|AC\\DC/K:\\1.cbz", "comic|AC\\DC"]
        );
    }

    #[test]
    fn a_migration_that_fails_half_way_leaves_every_path_as_it_was() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut conn = old_database(
            r#"
          INSERT INTO libraries VALUES (1, '/a', 1, 1), (2, '/b', 1, 1);
          INSERT INTO comics (id, library_id, title, source_path, source_type, date_modified) VALUES
            (1, 1, '', '/a/Comic', 'folder', 1), (2, 2, '', '/b/Comic', 'folder', 1);
          INSERT INTO favorites VALUES (1, '/a/Comic', 1);
          INSERT INTO comic_meta (comic_path) VALUES ('/a/Comic');
          -- The last table to be changed refuses.
          CREATE TRIGGER refuse BEFORE UPDATE ON comic_meta
          BEGIN SELECT RAISE(ABORT, 'refused'); END;
          "#,
        );
        let before = dump(&conn, PATHS);

        assert!(migrate_to_keys(&mut conn, None).is_err());
        assert_eq!(dump(&conn, PATHS), before);
        assert!(!holds_keys(&conn).expect("version"));

        // A copy that cannot be made stops it before anything changes.
        conn.execute_batch("DROP TRIGGER refuse;").expect("drop");
        let missing = temp.path().join("missing").join("comicrd.db");
        assert!(migrate_to_keys(&mut conn, Some(&missing)).is_err());
        assert_eq!(dump(&conn, PATHS), before);
        assert!(!holds_keys(&conn).expect("version"));

        // Nothing in the way any more: it goes through.
        assert_eq!(migrate(&mut conn).merged_comics, 1);
    }

    #[test]
    fn a_fresh_database_holds_keys_from_the_start() {
        let mut conn = old_database("");
        assert_eq!(migrate_to_keys(&mut conn, None).expect("fresh"), None);
        assert!(holds_keys(&conn).expect("version"));
    }
}
