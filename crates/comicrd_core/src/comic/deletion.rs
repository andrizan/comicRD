//! Deleting comics and chapters: their files, then what is stored about them.
//!
//! The core destroys nothing itself. Whoever calls hands in `discard`, which
//! takes a file or folder away to where the user can get it back from. What is
//! stored is forgotten only once the file is gone, by the rule of Optimize:
//! not while another library folder has it.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use rusqlite::{Connection, params};

use crate::ComicRdCore;
use crate::comic::chapters::discover_chapter_entries_for_comic;
use crate::db::keys::{Key, LibraryRoot};
use crate::library::{available_library_roots, library_root, list_libraries_conn};

impl ComicRdCore {
    /// Deletes a comic with every chapter in it, and its progress, bookmarks
    /// and favourite mark.
    pub fn delete_comic(
        &self,
        comic_source_path: &str,
        discard: impl Fn(&Path) -> Result<(), String>,
    ) -> Result<(), String> {
        let (root, comic) = self.comic_to_delete(comic_source_path)?;
        self.release_chapters_of(&comic)?;
        take_away(Path::new(&root.path_of(&comic)), &discard)?;

        let elsewhere = self.is_elsewhere(&comic)?;
        if !elsewhere {
            let mut conn = self.db()?;
            forget_comic(&mut conn, &comic)?;
        }
        self.purge_caches();
        Ok(())
    }

    /// Deletes chapters of a comic with their progress and bookmarks. Answers
    /// why, for each one that is still there.
    ///
    /// Only what has a file or folder to itself can go: not the images that
    /// lie loose in the comic's folder, not the chapter of a comic that is one
    /// archive, and not a folder that holds chapters which are to stay.
    pub fn delete_chapters(
        &self,
        comic_source_path: &str,
        chapter_source_paths: &[String],
        discard: impl Fn(&Path) -> Result<(), String>,
    ) -> Result<Vec<String>, String> {
        let (root, comic) = self.comic_to_delete(comic_source_path)?;
        let mut there: HashSet<Key> = discover_chapter_entries_for_comic(&root.path_of(&comic))?
            .iter()
            .filter_map(|chapter| root.key_of(&chapter.source_path))
            .collect();
        let mut wanted: Vec<Key> = chapter_source_paths
            .iter()
            .map(|path| root.require_key(path))
            .collect::<Result<_, _>>()?;
        // What lies inside another one goes first.
        wanted.sort_by_key(|key| std::cmp::Reverse(key.as_str().matches('/').count()));
        self.release_chapters_of(&comic)?;

        let (mut gone, mut problems) = (Vec::new(), Vec::new());
        for chapter in wanted {
            let path = root.path_of(&chapter);
            let result = if !there.contains(&chapter) {
                Err("it is not a chapter of this comic".to_string())
            } else if chapter == comic {
                Err("it has no folder or file of its own".to_string())
            } else if there
                .iter()
                .any(|other| *other != chapter && other.below(&chapter).is_some())
            {
                Err("other chapters are in the same folder".to_string())
            } else {
                take_away(Path::new(&path), &discard)
            };
            match result {
                Ok(()) => {
                    there.remove(&chapter);
                    gone.push(chapter);
                }
                Err(reason) => {
                    let name = chapter.below(&comic).filter(|name| !name.is_empty());
                    problems.push(format!("{}: {reason}", name.unwrap_or(chapter.as_str())));
                }
            }
        }

        let mut forgotten = Vec::with_capacity(gone.len());
        for chapter in gone {
            if !self.is_elsewhere(&chapter)? {
                forgotten.push(chapter);
            }
        }
        {
            let mut conn = self.db()?;
            forget_chapters(&mut conn, &comic, &forgotten)?;
        }
        self.purge_caches();
        Ok(problems)
    }

    /// The comic a path stands for. Never the library folder, and never
    /// something further down.
    fn comic_to_delete(&self, comic_source_path: &str) -> Result<(LibraryRoot, Key), String> {
        let root = library_root(&*self.db()?)?;
        let comic = root.require_key(comic_source_path)?;
        if !comic.is_comic() {
            return Err("not a comic of the library".to_string());
        }
        Ok((root, comic))
    }

    /// Lets go of open archives and extracted pages: Windows keeps files that
    /// are in use.
    fn release_chapters_of(&self, comic: &Key) -> Result<(), String> {
        let ids: Vec<i64> = {
            let conn = self.db()?;
            let mut stmt = conn
                .prepare(
                    r#"
                  SELECT ch.id FROM chapters ch
                  INNER JOIN comics c ON c.id = ch.comic_id
                  WHERE c.source_path = ?1
                  "#,
                )
                .map_err(|e| format!("failed preparing chapters to release: {e}"))?;
            let rows = stmt
                .query_map(params![comic], |row| row.get(0))
                .map_err(|e| format!("failed querying chapters to release: {e}"))?;
            rows.collect::<Result<_, _>>()
                .map_err(|e| format!("failed collecting chapters to release: {e}"))?
        };
        for id in ids {
            self.release_chapter(id);
        }
        Ok(())
    }

    /// Whether some library folder at hand has this comic or chapter.
    fn is_elsewhere(&self, key: &Key) -> Result<bool, String> {
        let (libraries, current) = {
            let conn = self.db()?;
            (list_libraries_conn(&conn)?, library_root(&conn).ok())
        };
        Ok(available_library_roots(&libraries, current)
            .iter()
            .any(|root| is_there(Path::new(&root.path_of(key)))))
    }
}

/// Without following links: one that leads nowhere is still an entry.
fn is_there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn take_away(path: &Path, discard: &impl Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    if !is_there(path) {
        return Err("it is not there".to_string());
    }
    discard(path)?;
    if is_there(path) {
        return Err("it could not be taken away".to_string());
    }
    Ok(())
}

/// Its chapters leave with it, and their progress, page bookmarks and page
/// lists with them (ON DELETE CASCADE).
fn forget_comic(conn: &mut Connection, comic: &Key) -> Result<(), String> {
    forget(conn, |tx| {
        for sql in [
            "DELETE FROM comics WHERE source_path = ?1",
            "DELETE FROM bookmarks WHERE comic_source_path = ?1",
            "DELETE FROM favorites WHERE comic_source_path = ?1",
            "DELETE FROM comic_meta WHERE comic_path = ?1",
            "DELETE FROM comic_info WHERE source_path = ?1
               OR substr(source_path, 1, length(?1) + 1) = ?1 || '/'",
        ] {
            tx.execute(sql, params![comic])?;
        }
        Ok(())
    })
}

fn forget_chapters(conn: &mut Connection, comic: &Key, chapters: &[Key]) -> Result<(), String> {
    forget(conn, |tx| {
        for chapter in chapters {
            for sql in [
                "DELETE FROM chapters WHERE source_path = ?1",
                "DELETE FROM bookmarks WHERE chapter_source_path = ?1",
                "DELETE FROM comic_info WHERE source_path = ?1",
            ] {
                tx.execute(sql, params![chapter])?;
            }
        }
        tx.execute(
            r#"
          UPDATE comics SET size_bytes = (
            SELECT COALESCE(SUM(size_bytes), 0) FROM chapters WHERE comic_id = comics.id
          )
          WHERE source_path = ?1
          "#,
            params![comic],
        )?;
        Ok(())
    })
}

fn forget(
    conn: &mut Connection,
    work: impl FnOnce(&Connection) -> rusqlite::Result<()>,
) -> Result<(), String> {
    let tx = conn
        .transaction()
        .map_err(|e| format!("failed starting to forget what was deleted: {e}"))?;
    work(&tx).map_err(|e| format!("failed forgetting what was deleted: {e}"))?;
    tx.commit()
        .map_err(|e| format!("failed forgetting what was deleted: {e}"))
}
