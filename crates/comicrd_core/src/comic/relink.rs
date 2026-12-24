//! Comics and chapters that were renamed on disk.
//!
//! The database knows a comic by its name, so a renamed one looks like one
//! comic that is gone and another that is new. When the new one holds the same
//! files as one that is gone, what is stored moves to the new name.
//!
//! That is a guess, and a wrong one moves someone's progress onto another
//! comic. So only a strong match counts, of files by name and size, and only
//! when there is exactly one (see [`MissingComics::take`]).
//!
//! Three places look: the comic's page when it is visited, opening or marking
//! a chapter, and a scan. Finding a rename ([`Renames::find`]) measures files
//! and needs no database, writing it ([`Renames::apply`]) is database work
//! alone, so the lock does not have to be held for the first.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use rusqlite::{Connection, params};

use crate::ComicRdCore;
use crate::archive::folder::LOOSE_PAGES;
use crate::archive::{chapter_size_bytes, source_type_for_path};
use crate::comic::chapters::ChapterEntry;
use crate::comic::chapters::comic_title_for_path;
use crate::comic::store::update_stored_names;
use crate::db::keys::{Key, LibraryRoot};
use crate::library::{available_library_roots, list_libraries_conn};

impl ComicRdCore {
    /// Looks for a visited comic, and for chapters of it, under an older name
    /// and renames those rows. Nothing is written for a comic that is new.
    ///
    /// For a comic that is known and has all its chapters this is a lookup of
    /// its rows and nothing on disk but a `stat` of the comic. The library
    /// folders are only listed for a comic without a row, and files only
    /// measured when they could be ones that are gone; neither happens under
    /// the DB lock.
    pub(crate) fn relink_visited_comic(
        &self,
        root: &LibraryRoot,
        comic_source_path: &str,
        discovered: &[ChapterEntry],
    ) -> Result<bool, String> {
        let comic = root.require_key(comic_source_path)?;
        let chapters = discovered
            .iter()
            .map(|entry| Ok((root.require_key(&entry.source_path)?, entry)))
            .collect::<Result<Vec<_>, String>>()?;
        let chapter_keys = chapters
            .iter()
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        let (stored, libraries) = {
            let conn = self.db()?;
            let stored = stored_chapters(&conn, &comic)?;
            let libraries = match stored {
                Some(_) => Vec::new(),
                None => list_libraries_conn(&conn)?,
            };
            (stored, libraries)
        };
        let mut missing = MissingComics::default();
        if stored.is_none() {
            let folders = available_library_roots(&libraries, Some(root.clone()));
            if let Some(names) = names_at_hand(&folders) {
                let conn = self.db()?;
                missing = MissingComics::find(&conn, &names)?;
            }
        }
        let comic_source = Path::new(comic_source_path);
        let source_type = source_type_for_path(comic_source);
        let mut measured = HashMap::new();
        let renames = Renames::find(
            &comic,
            &source_type,
            &chapter_keys,
            stored,
            &mut missing,
            &mut |key| measure_once(&mut measured, root, key),
        );
        if renames.is_empty() {
            return Ok(false);
        }

        let title = comic_title_for_path(comic_source);
        let mut conn = self.db()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("failed starting rename transaction: {e}"))?;
        let renamed = renames.apply(&tx, &comic)?;
        if renamed {
            update_stored_names(&tx, &comic, &title, &source_type, &chapters)?;
        }
        tx.commit()
            .map_err(|e| format!("failed saving renamed comic: {e}"))?;
        drop(conn);
        if renamed {
            // The listing carries the read counts.
            self.clear_library_list_cache();
        }
        Ok(renamed)
    }
}

/// The size of a chapter on disk, remembered in `measured`.
pub(crate) fn measure_once(
    measured: &mut std::collections::HashMap<Key, i64>,
    root: &LibraryRoot,
    key: &Key,
) -> i64 {
    if let Some(size) = measured.get(key) {
        return *size;
    }
    let path = root.path_of(key);
    let path = Path::new(&path);
    // A comic's folder is only a chapter for the pages that lie loose in it.
    let size = if key.is_comic() && path.is_dir() {
        chapter_size_bytes(path, LOOSE_PAGES)
    } else {
        chapter_size_bytes(path, &source_type_for_path(path))
    };
    measured.insert(key.clone(), size);
    size
}

/// A comic somebody read or marked whose name no library folder has any more.
struct MissingComic {
    id: i64,
    key: Key,
    source_type: String,
    size_bytes: i64,
    /// Every chapter with its size.
    chapters: Vec<(Key, i64)>,
}

/// The comics a new one may turn out to be. A scan looks them up once.
#[derive(Default)]
pub(crate) struct MissingComics(Vec<MissingComic>);

/// The names at the top of the given library folders, which are all there (a
/// folder that is gone says nothing: its library may have moved, and that is
/// when renamed comics have to be found).
///
/// `None` when one of them is there but cannot be read, which stops all
/// relinking. A comic is missing when no folder has its name, and the comic
/// could well be in that one: a drive that is failing or a share that lost its
/// permissions would make every comic on it look gone, and the first copy of
/// one elsewhere would take its progress away.
pub(crate) fn names_at_hand(folders: &[LibraryRoot]) -> Option<HashSet<Key>> {
    let mut names = HashSet::new();
    for root in folders {
        let folder = Path::new(root.as_str());
        for entry in fs::read_dir(folder).ok()? {
            let path = folder.join(entry.ok()?.file_name());
            names.extend(root.key_of(&path.to_string_lossy()));
        }
    }
    Some(names)
}

impl MissingComics {
    pub(crate) fn find(conn: &Connection, at_hand: &HashSet<Key>) -> Result<Self, String> {
        // Comics nobody read or marked have nothing to move.
        let comics = rows(
            conn,
            r#"
          SELECT c.id, c.source_path, c.source_type, c.size_bytes
          FROM comics c
          WHERE EXISTS (SELECT 1 FROM chapters ch
                        INNER JOIN reading_progress r ON r.chapter_id = ch.id
                        WHERE ch.comic_id = c.id)
             OR EXISTS (SELECT 1 FROM chapters ch
                        INNER JOIN page_bookmarks p ON p.chapter_id = ch.id
                        WHERE ch.comic_id = c.id)
             OR EXISTS (SELECT 1 FROM favorites f WHERE f.comic_source_path = c.source_path)
             OR EXISTS (SELECT 1 FROM bookmarks b WHERE b.comic_source_path = c.source_path)
          ORDER BY c.id
          "#,
            params![],
            |row| {
                Ok(MissingComic {
                    id: row.get(0)?,
                    key: row.get(1)?,
                    source_type: row.get(2)?,
                    size_bytes: row.get(3)?,
                    chapters: Vec::new(),
                })
            },
        )?;
        let mut missing = Vec::new();
        for mut comic in comics {
            // The entries of the library folder are all `at_hand` tells about.
            if !comic.key.is_comic() || at_hand.contains(&comic.key) {
                continue;
            }
            comic.chapters = rows(
                conn,
                "SELECT source_path, size_bytes FROM chapters WHERE comic_id = ?1",
                params![comic.id],
                |row| Ok((row.get::<_, Key>(0)?, row.get::<_, i64>(1)?)),
            )?;
            missing.push(comic);
        }
        Ok(Self(missing))
    }

    /// Takes out the one missing comic that has the files of a new one.
    ///
    /// Exactly one: when two match (the same chapters were in the library
    /// twice, and both are gone), nothing on disk tells which of them this
    /// was, and each has progress and marks of its own. Taking either is a
    /// coin toss that cannot be undone, because its old name is overwritten;
    /// taking none loses nothing, both stay as they are.
    fn take(
        &mut self,
        comic: &Key,
        source_type: &str,
        chapters: &[Key],
        size_of: &mut dyn FnMut(&Key) -> i64,
    ) -> Option<MissingComic> {
        let on_disk: HashSet<&Key> = chapters.iter().collect();
        let mut matches = Vec::new();
        for (index, old) in self.0.iter().enumerate() {
            let is_match = if source_type == "folder" {
                old.source_type == "folder" && has_same_chapters(old, comic, &on_disk, size_of)
            } else {
                old.source_type.eq_ignore_ascii_case(source_type)
                    && old.size_bytes > 0
                    && old.size_bytes == size_of(comic)
            };
            if is_match {
                matches.push(index);
            }
        }
        let [index] = matches[..] else {
            return None;
        };
        Some(self.0.remove(index))
    }
}

/// At least two chapters, and three in five of the old comic's, are there
/// under the same name with the same size. A size of zero is an unknown one.
///
/// Names cost nothing and measuring a folder chapter stats every page of it,
/// so files are only measured for a comic with enough of the names, and only
/// until too many turn out to differ.
fn has_same_chapters(
    old: &MissingComic,
    comic: &Key,
    on_disk: &HashSet<&Key>,
    size_of: &mut dyn FnMut(&Key) -> i64,
) -> bool {
    let is_enough = |same: usize| same >= 2 && same * 5 >= old.chapters.len() * 3;
    let same_name = old
        .chapters
        .iter()
        .filter_map(|(key, size)| Some((key.rebased(&old.key, comic)?, *size)))
        .filter(|(key, size)| *size > 0 && on_disk.contains(key))
        .collect::<Vec<_>>();
    let mut same = same_name.len();
    for (key, size) in &same_name {
        if !is_enough(same) {
            return false;
        }
        if size_of(key) != *size {
            same -= 1;
        }
    }
    is_enough(same)
}

/// Pairs chapters that are new in a comic with ones that are gone from it, by
/// a size that no other chapter of either has. Returns old and new names.
fn pair_chapters(
    stored: &[(Key, i64)],
    chapters: &[Key],
    size_of: &mut dyn FnMut(&Key) -> i64,
) -> Vec<(Key, Key)> {
    let on_disk: HashSet<&Key> = chapters.iter().collect();
    let mut gone: HashMap<i64, &Key> = stored
        .iter()
        .filter(|(key, size)| *size > 0 && !on_disk.contains(key))
        .map(|(key, size)| (*size, key))
        .collect();
    gone.retain(|gone_size, _| stored.iter().filter(|(_, size)| size == gone_size).count() == 1);
    if gone.is_empty() {
        return Vec::new();
    }
    let known: HashSet<&Key> = stored.iter().map(|(key, _)| key).collect();
    let mut new: HashMap<i64, Vec<&Key>> = HashMap::new();
    for key in chapters.iter().filter(|key| !known.contains(key)) {
        new.entry(size_of(key)).or_default().push(key);
    }
    gone.into_iter()
        .filter_map(|(size, old)| match new.get(&size)?[..] {
            [only] => Some((old.clone(), only.clone())),
            _ => None,
        })
        .collect()
}

/// What of a comic on disk is in the database under an older name.
#[derive(Default)]
pub(crate) struct Renames {
    /// The comic itself.
    comic: Option<MissingComic>,
    /// Chapters: the old name, already below the comic's new one, and the new.
    chapters: Vec<(Key, Key)>,
}

impl Renames {
    /// Looks for a comic found on disk among the `missing` ones when it has
    /// no row (`stored` is none, see [`stored_chapters`]), then for chapters
    /// of it among its own that are gone.
    ///
    /// `size_of` measures one chapter of the comic. It is only asked about
    /// chapters the database does not know, and not at all when nothing is
    /// gone.
    pub(crate) fn find(
        comic: &Key,
        source_type: &str,
        chapters: &[Key],
        stored: Option<Vec<(Key, i64)>>,
        missing: &mut MissingComics,
        size_of: &mut dyn FnMut(&Key) -> i64,
    ) -> Self {
        let mut old_comic = None;
        let stored = stored.unwrap_or_else(|| {
            old_comic = missing.take(comic, source_type, chapters, size_of);
            old_comic
                .iter()
                .flat_map(|old| old.chapters.iter().map(|chapter| (&old.key, chapter)))
                .filter_map(|(old, (key, size))| Some((key.rebased(old, comic)?, *size)))
                .collect()
        });
        Self {
            comic: old_comic,
            chapters: pair_chapters(&stored, chapters, size_of),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.comic.is_none() && self.chapters.is_empty()
    }

    /// Writes the renames, inside the caller's transaction. Returns whether
    /// any row was renamed: what changed in the database since they were
    /// found (someone else opened the comic) is left as it is.
    pub(crate) fn apply(&self, conn: &Connection, comic: &Key) -> Result<bool, String> {
        let mut renamed = match &self.comic {
            Some(old) => rename_comic(conn, old, comic)?,
            None => false,
        };
        for (old, new) in &self.chapters {
            let updated = run(
                conn,
                "UPDATE OR IGNORE chapters SET source_path = ?1 WHERE source_path = ?2",
                params![new, old],
            )?;
            if updated > 0 {
                rename_in(conn, "bookmarks", "chapter_source_path", old, new)?;
                rename_in(conn, "comic_info", "source_path", old, new)?;
                renamed = true;
            }
        }
        Ok(renamed)
    }
}

/// The chapters the database has for a comic, with their sizes. `None` for a
/// comic without a row: only such a one can be a renamed comic.
pub(crate) fn stored_chapters(
    conn: &Connection,
    comic: &Key,
) -> Result<Option<Vec<(Key, i64)>>, String> {
    let is_known: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM comics WHERE source_path = ?1)",
            params![comic],
            |row| row.get(0),
        )
        .map_err(|e| format!("failed looking up comic: {e}"))?;
    if !is_known {
        return Ok(None);
    }
    rows(
        conn,
        r#"
      SELECT ch.source_path, ch.size_bytes
      FROM chapters ch INNER JOIN comics c ON c.id = ch.comic_id
      WHERE c.source_path = ?1
      "#,
        params![comic],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .map(Some)
}

/// Gives a comic, its chapters and everything stored about them a new name.
fn rename_comic(conn: &Connection, old: &MissingComic, to: &Key) -> Result<bool, String> {
    let from = &old.key;
    // It was looked up a while ago (a scan does that once, at its start). It
    // may have another name since, or the new name a row of its own.
    let updated = run(
        conn,
        "UPDATE OR IGNORE comics SET source_path = ?1 WHERE id = ?2 AND source_path = ?3",
        params![to, old.id, from],
    )?;
    if updated == 0 {
        return Ok(false);
    }
    let renames = |sql: &str| -> Result<Vec<(Key, Key)>, String> {
        let paths = rows(conn, sql, params![from], |row| row.get::<_, Key>(0))?;
        Ok(paths
            .into_iter()
            .filter_map(|path| {
                let renamed = path.rebased(from, to)?;
                Some((path, renamed))
            })
            .collect())
    };
    for (old_key, new_key) in renames(
        r#"
      SELECT ch.source_path FROM chapters ch
      WHERE ch.source_path = ?1 OR substr(ch.source_path, 1, length(?1) + 1) = ?1 || '/'
      "#,
    )? {
        run(
            conn,
            "UPDATE OR IGNORE chapters SET source_path = ?1 WHERE source_path = ?2",
            params![new_key, old_key],
        )?;
    }
    for (old_key, new_key) in
        renames("SELECT chapter_source_path FROM bookmarks WHERE comic_source_path = ?1")?
    {
        rename_in(conn, "bookmarks", "chapter_source_path", &old_key, &new_key)?;
    }
    run(
        conn,
        "UPDATE bookmarks SET comic_source_path = ?1 WHERE comic_source_path = ?2",
        params![to, from],
    )?;
    for (old_key, new_key) in renames(
        r#"
      SELECT source_path FROM comic_info
      WHERE source_path = ?1 OR substr(source_path, 1, length(?1) + 1) = ?1 || '/'
      "#,
    )? {
        rename_in(conn, "comic_info", "source_path", &old_key, &new_key)?;
    }
    rename_in(conn, "favorites", "comic_source_path", from, to)?;
    rename_in(conn, "comic_meta", "comic_path", from, to)?;
    Ok(true)
}

/// Renames the row of a table that has one row per name. The new name may have
/// one already (a comic can be marked and its ComicInfo.xml read before the
/// old one is gone): that one stays and the old one goes.
fn rename_in(
    conn: &Connection,
    table: &str,
    column: &str,
    from: &Key,
    to: &Key,
) -> Result<(), String> {
    run(
        conn,
        &format!("UPDATE OR IGNORE {table} SET {column} = ?1 WHERE {column} = ?2"),
        params![to, from],
    )?;
    run(
        conn,
        &format!("DELETE FROM {table} WHERE {column} = ?1"),
        params![from],
    )?;
    Ok(())
}

fn rows<T>(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
    read: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String> {
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| format!("failed preparing rename query: {e}"))?;
    let rows = stmt
        .query_map(params, read)
        .map_err(|e| format!("failed querying renamed comics: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed reading renamed comics: {e}"))
}

fn run(conn: &Connection, sql: &str, params: impl rusqlite::Params) -> Result<usize, String> {
    conn.execute(sql, params)
        .map_err(|e| format!("failed renaming comic: {e}"))
}
