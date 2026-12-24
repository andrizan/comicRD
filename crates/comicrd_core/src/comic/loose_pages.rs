//! The chapter made of the images that lie loose in a comic's folder.
//!
//! It has the comic's own key, and that is why it needs looking after: the
//! folder is there whatever becomes of the images. Two things are sorted out
//! here, wherever a comic is scanned, visited or opened.
//!
//! - **It is no chapter any more.** The images were moved, or are the comic's
//!   cover, which 2.x counted as a chapter. Optimize would keep the row, and
//!   the listing would go on counting a chapter that the comic's page does not
//!   show.
//! - **2.x stored it.** There it had the pages of every folder in the comic as
//!   well, so whoever began that "Chapter 1" had the whole comic before them.
//!   Its row has the type "folder" still, and its page numbers count those
//!   pages.
//!
//! Either way the place and the marked pages move to the chapter that has the
//! page. Folders that came after the comic was read are not in what its page
//! numbers count: how many pages there were then tells.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

use crate::ComicRdCore;
use crate::archive::chapter_size_bytes;
use crate::archive::folder::{LOOSE_PAGES, chapter_images};
use crate::comic::chapters::discover_chapter_entries_for_comic;
use crate::db::keys::{Key, LibraryRoot};

/// The stored chapter of loose pages.
struct Stored {
    id: i64,
    source_type: String,
    /// How many pages it had when it was read, or else when it was scanned.
    counted: i64,
    is_read: bool,
    /// The page it was read to, and when. A chapter that was only marked as
    /// read has none.
    read_to: Option<(i64, i64)>,
}

/// A page of a chapter.
struct Place {
    chapter: Key,
    page: i64,
    pages: i64,
}

/// A chapter as it is now, with its pages.
struct Chapter {
    path: String,
    key: Key,
    pages: Vec<PathBuf>,
}

impl ComicRdCore {
    /// Brings the stored chapter of a comic's loose pages in line with what it
    /// is now (see the top of this file). Returns whether anything changed.
    ///
    /// One lookup for a comic without such a chapter, and the comic's folder
    /// is read once more for one that has it. No file is read under the DB
    /// lock.
    pub(crate) fn settle_loose_pages(
        &self,
        root: &LibraryRoot,
        comic_source_path: &str,
    ) -> Result<bool, String> {
        let Some(comic) = root.key_of(comic_source_path) else {
            return Ok(false);
        };
        let Some(stored) = stored_loose_pages(&*self.db()?, &comic)? else {
            return Ok(false);
        };
        let entries = discover_chapter_entries_for_comic(comic_source_path)?;
        let is_chapter = entries.iter().any(|it| it.source_type == LOOSE_PAGES);
        // No chapters at all: the folder could not be read, which says nothing.
        if entries.is_empty() || (is_chapter && stored.source_type == LOOSE_PAGES) {
            return Ok(false);
        }

        let marked = marked_pages(&*self.db()?, stored.id)?;
        let comic_dir = Path::new(comic_source_path);
        let (mut pages, mut chapters) = (Vec::new(), Vec::new());
        // Nothing but the loose pages was there when it was read.
        let mut alone = false;
        if stored.read_to.is_some() || !marked.is_empty() {
            pages = chapter_images(comic_dir, &stored.source_type);
            if pages.len() as i64 != stored.counted {
                let loose = chapter_images(comic_dir, LOOSE_PAGES);
                alone = loose.len() as i64 == stored.counted;
                pages = if alone { loose } else { pages };
            }
            chapters = entries
                .into_iter()
                .filter_map(|entry| {
                    Some(Chapter {
                        key: root.key_of(&entry.source_path)?,
                        // An archive is no folder and has none.
                        pages: chapter_images(Path::new(&entry.source_path), &entry.source_type),
                        path: entry.source_path,
                    })
                })
                .collect();
        }
        let place = |page: &PathBuf| place_of(page, &chapters);
        let index = |page: i64| usize::try_from(page).ok().filter(|it| *it < pages.len());
        // A cover may lie on the page itself: the one before it will do.
        let read_to = stored.read_to.and_then(|(page, at)| {
            let read = &pages[..=index(page)?];
            Some((read.iter().rev().find_map(place)?, at))
        });
        let marked = marked
            .into_iter()
            .filter_map(|(mark, page)| Some((mark, place(&pages[index(page)?])?)))
            .collect::<Vec<_>>();
        // The loose pages themselves were read when the place is in a chapter
        // after them.
        let own = chapters.iter().find(|it| it.key == comic);
        let is_read = own.zip(read_to.as_ref()).is_some_and(|(own, (place, _))| {
            let last = own.pages.last().and_then(|last| position(&pages, last));
            let read = stored.read_to.and_then(|(page, _)| index(page));
            place.chapter != comic && last < read
        });
        let is_read = is_read || (alone && stored.is_read);
        let now = is_chapter.then(|| {
            (
                chapter_images(comic_dir, LOOSE_PAGES).len() as i64,
                chapter_size_bytes(comic_dir, LOOSE_PAGES),
            )
        });

        let mut conn = self.db()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("failed starting to settle loose pages: {e}"))?;
        // Somebody else may have been here meanwhile.
        if stored_loose_pages(&tx, &comic)?.is_none_or(|it| it.source_type != stored.source_type) {
            return Ok(false);
        }
        if let Some((place, at)) = &read_to {
            move_progress(&tx, stored.id, place, *at, is_read)?;
        }
        for (mark, place) in &marked {
            move_mark(&tx, *mark, place, &comic)?;
        }
        match now {
            Some((pages, size)) => keep_chapter(&tx, stored.id, &comic, pages, size)?,
            None => drop_chapter(&tx, stored.id, &comic)?,
        }
        tx.commit()
            .map_err(|e| format!("failed saving loose pages: {e}"))?;
        drop(conn);
        // The page source kept for the chapter has the old pages.
        self.page_cache.release_chapter(stored.id);
        self.clear_library_list_cache();
        Ok(true)
    }
}

fn position(pages: &[PathBuf], page: &Path) -> Option<usize> {
    pages.iter().position(|it| it == page)
}

/// Where a page is now. Loose pages have the comic's folder for a path, which
/// every page starts with, so the pages themselves decide.
fn place_of(page: &Path, chapters: &[Chapter]) -> Option<Place> {
    chapters
        .iter()
        .filter(|chapter| page.starts_with(&chapter.path))
        .find_map(|chapter| {
            Some(Place {
                chapter: chapter.key.clone(),
                page: position(&chapter.pages, page)? as i64,
                pages: chapter.pages.len() as i64,
            })
        })
}

/// The row of a comic's loose pages. An archive has the comic's key as well,
/// but another type.
fn stored_loose_pages(conn: &Connection, comic: &Key) -> Result<Option<Stored>, String> {
    conn.query_row(
        r#"
      SELECT ch.id, ch.source_type, r.last_page, r.updated_at,
        COALESCE(r.total_pages, ch.page_count), COALESCE(r.is_read, 0)
      FROM chapters ch
      LEFT JOIN reading_progress r ON r.chapter_id = ch.id AND r.updated_at > 0
      WHERE ch.source_path = ?1 AND ch.source_type IN ('folder', ?2)
      "#,
        params![comic, LOOSE_PAGES],
        |row| {
            Ok(Stored {
                id: row.get(0)?,
                source_type: row.get(1)?,
                counted: row.get(4)?,
                is_read: row.get(5)?,
                read_to: row.get::<_, Option<i64>>(2)?.zip(row.get(3)?),
            })
        },
    )
    .optional()
    .map_err(|e| format!("failed looking up loose pages: {e}"))
}

/// The marked pages of a chapter: the marks and their pages.
fn marked_pages(conn: &Connection, chapter: i64) -> Result<Vec<(i64, i64)>, String> {
    conn.prepare("SELECT id, page FROM page_bookmarks WHERE chapter_id = ?1")
        .and_then(|mut stmt| {
            stmt.query_map(params![chapter], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .map_err(|e| format!("failed loading marked pages: {e}"))
}

/// Takes the progress away from chapter `from` and gives it to the one of
/// `place`, with its time. One that chapter has from later stays. `is_read`
/// leaves `from` marked as read, which "Continue" and the history skip.
fn move_progress(
    conn: &Connection,
    from: i64,
    place: &Place,
    at: i64,
    is_read: bool,
) -> Result<(), String> {
    let old = if is_read {
        "UPDATE reading_progress SET is_read = 1, updated_at = 0 WHERE chapter_id = ?1"
    } else {
        "DELETE FROM reading_progress WHERE chapter_id = ?1"
    };
    conn.execute(old, params![from])
        .and_then(|_| {
            conn.execute(
                r#"
              INSERT INTO reading_progress (chapter_id, last_page, total_pages, is_read, updated_at)
              SELECT id, ?1, ?2, ?1 + 1 >= ?2, ?3 FROM chapters WHERE source_path = ?4
              ON CONFLICT(chapter_id) DO UPDATE SET
                last_page = excluded.last_page,
                total_pages = excluded.total_pages,
                is_read = MAX(is_read, excluded.is_read),
                updated_at = excluded.updated_at
              WHERE excluded.updated_at > updated_at
              "#,
                params![place.page, place.pages, at, place.chapter],
            )
        })
        .map_err(|e| format!("failed moving progress: {e}"))?;
    Ok(())
}

/// Moves a marked page to `place`. Its chapter is bookmarked with it, as it is
/// whenever a page is.
fn move_mark(conn: &Connection, mark: i64, place: &Place, comic: &Key) -> Result<(), String> {
    conn.execute(
        r#"
      UPDATE page_bookmarks SET page = ?1, chapter_id = ch.id
      FROM (SELECT id FROM chapters WHERE source_path = ?2) AS ch
      WHERE page_bookmarks.id = ?3
      "#,
        params![place.page, place.chapter, mark],
    )
    .and_then(|_| {
        conn.execute(
            r#"
          INSERT OR IGNORE INTO bookmarks (chapter_source_path, comic_source_path, created_at)
          SELECT ?1, ?2, created_at FROM page_bookmarks WHERE id = ?3
          "#,
            params![place.chapter, comic, mark],
        )
    })
    .map_err(|e| format!("failed moving a marked page: {e}"))?;
    Ok(())
}

/// From now on the chapter has its own pages only.
fn keep_chapter(
    conn: &Connection,
    id: i64,
    comic: &Key,
    pages: i64,
    size: i64,
) -> Result<(), String> {
    conn.execute(
        r#"
      UPDATE comics
      SET size_bytes = size_bytes + ?1 - (SELECT size_bytes FROM chapters WHERE id = ?2)
      WHERE source_path = ?3
      "#,
        params![size, id, comic],
    )
    .and_then(|_| {
        conn.execute(
            "UPDATE chapters SET source_type = ?1, page_count = ?2, size_bytes = ?3 WHERE id = ?4",
            params![LOOSE_PAGES, pages, size, id],
        )
    })
    .map_err(|e| format!("failed updating loose pages: {e}"))?;
    Ok(())
}

fn drop_chapter(conn: &Connection, id: i64, comic: &Key) -> Result<(), String> {
    conn.execute("DELETE FROM chapters WHERE id = ?1", params![id])
        .and_then(|_| {
            conn.execute(
                "DELETE FROM bookmarks WHERE chapter_source_path = ?1",
                params![comic],
            )
        })
        .map_err(|e| format!("failed removing loose pages: {e}"))?;
    Ok(())
}
