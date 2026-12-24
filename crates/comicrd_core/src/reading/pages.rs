//! The page list of a chapter, kept in the database between sessions.
//!
//! Listing a chapter opens its archive (or walks its folder) and reads the
//! header of every image: dozens of seeks on a hard disk, each time the
//! chapter is opened or chained into the reader's strip. The list is stored
//! with what its source looked like, and served again while the source still
//! looks the same.

use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::ComicRdCore;
use crate::archive::contents::file_kinds;
use crate::archive::folder::{LOOSE_PAGES, chapter_images};
use crate::archive::session::ensure_session;
use crate::archive::uses_extract_session;
use crate::archive::zip::zip_image_entries_with_dimensions;
use crate::db::file_modified_ts;
use crate::db::keys::LibraryRoot;
use crate::imaging::probe::image_dimensions_from_path;
use crate::library::library_root;
use crate::model::{FileKind, PageInfo};

impl ComicRdCore {
    pub fn get_chapter_pages(&self, chapter_id: i64) -> Result<Vec<PageInfo>, String> {
        // Short scoped lock for the DB row and the page list stored with it;
        // the slow listing (archive scans, dimension probes, extraction)
        // runs lock-free. Never hold the DB mutex across IO.
        let row = {
            let conn = self.db()?;
            chapter_pages_row(&conn, &library_root(&conn)?, chapter_id)?
        };
        let (source_path, source_type) = (row.source_path.as_str(), row.source_type.as_str());
        // The list stored last time is good while the source still looks the
        // same. Finding that out is one `stat` for an archive (a walk that
        // stats every page for a folder); no archive is opened or extracted,
        // which is what makes a neighbour chapter cheap to chain into the
        // reader. The stamp is taken before the listing: a change while it
        // runs leaves a newer one behind, so the next call lists again.
        let stamp = SourceStamp::read(source_path, source_type);
        if let Some(pages) = stamp.and_then(|stamp| row.pages_for(stamp)) {
            self.page_cache.count_page_list(true);
            if row.page_count != pages.len() as i64 {
                let conn = self.db()?;
                update_chapter_page_count(&conn, chapter_id, source_path, pages.len() as i64);
            }
            return Ok(pages);
        }
        // Rar/cbr, 7z/cb7 and tar/cbt cannot probe headers without full
        // extraction: the first listing extracts once into a session dir and
        // probes from disk. Zip/cbz keep the cheap leading-bytes probe path.
        let pages = if uses_extract_session(source_type) {
            let session = ensure_session(&self.page_cache, chapter_id, source_path)?;
            extracted_page_list(&session.entries, &session.files)
        } else {
            build_page_list(source_path, source_type)?
        };
        self.page_cache.count_page_list(false);
        {
            let conn = self.db()?;
            update_chapter_page_count(&conn, chapter_id, source_path, pages.len() as i64);
            if let Some(stamp) = stamp {
                store_chapter_pages(&conn, chapter_id, stamp, &pages);
            }
        }
        Ok(pages)
    }

    /// The kinds of files in a chapter, the most frequent first: what to tell
    /// about one that has no pages.
    pub fn chapter_file_kinds(&self, chapter_id: i64) -> Result<Vec<FileKind>, String> {
        let (source_path, source_type) = chapter_source(&*self.db()?, chapter_id)?;
        file_kinds(Path::new(&source_path), &source_type)
    }
}

/// Where the pages of a chapter are on disk (its path in the library in use)
/// and what kind of source that is.
pub(crate) fn chapter_source(
    conn: &Connection,
    chapter_id: i64,
) -> Result<(String, String), String> {
    let root = library_root(conn)?;
    conn.query_row(
        "SELECT source_path, source_type FROM chapters WHERE id = ?1",
        params![chapter_id],
        |row| Ok((root.path_of(&row.get(0)?), row.get::<_, String>(1)?)),
    )
    .map_err(|e| format!("failed loading chapter source: {e}"))
}

/// The pages of an extracted chapter: fast header probes from disk instead of
/// per-entry decompression. `entries` (archive names, list order) and `files`
/// (extracted paths) are parallel, both from one `ensure_session` call.
pub(crate) fn extracted_page_list(entries: &[String], files: &[PathBuf]) -> Vec<PageInfo> {
    page_infos(
        entries
            .iter()
            .zip(files)
            .map(|(name, file)| (name.clone(), image_dimensions_from_path(file))),
    )
}

/// The pages of a folder or zip chapter, with their sizes where a header says
/// so. Slow IO: never call it with the DB mutex held.
pub(crate) fn build_page_list(
    source_path: &str,
    source_type: &str,
) -> Result<Vec<PageInfo>, String> {
    match source_type {
        "folder" | LOOSE_PAGES => Ok(page_infos(
            chapter_images(Path::new(source_path), source_type)
                .into_iter()
                .map(|path| {
                    let name = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or_default();
                    (name.to_string(), image_dimensions_from_path(&path))
                }),
        )),
        "zip" | "cbz" => Ok(page_infos(zip_image_entries_with_dimensions(Path::new(
            source_path,
        ))?)),
        other => Err(format!("unsupported source type: {other}")),
    }
}

/// Numbers pages in the order they come.
pub(crate) fn page_infos(
    pages: impl IntoIterator<Item = (String, Option<(u32, u32)>)>,
) -> Vec<PageInfo> {
    pages
        .into_iter()
        .enumerate()
        .map(|(index, (name, size))| PageInfo {
            index,
            name,
            width: size.map(|(width, _)| width),
            height: size.map(|(_, height)| height),
        })
        .collect()
}

/// Stats write after listing. Lenient by design: a failed stats write must
/// never fail the listing itself (mirrors the old inline `let _ =`).
pub(crate) fn update_chapter_page_count(
    conn: &Connection,
    chapter_id: i64,
    source_path: &str,
    page_count: i64,
) {
    let modified_at = file_modified_ts(Path::new(source_path));
    let _ = conn.execute(
        "UPDATE chapters SET page_count = ?1, date_modified = ?2 WHERE id = ?3",
        params![page_count, modified_at, chapter_id],
    );
}

/// What a chapter's source looked like when its pages were listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SourceStamp {
    /// An archive's modified time in nanoseconds. For a folder, a fingerprint
    /// of every page's path, size and modified time: a page replaced in
    /// place, or changed in a nested folder, leaves the folder's own time
    /// alone.
    stamp: i64,
    /// Bytes of the archive, or of all pages of a folder.
    size: i64,
}

impl SourceStamp {
    /// Reads the stamp from disk: one `stat` for an archive, a walk that
    /// stats every page for a folder. No file is opened either way.
    ///
    /// `None` while the stamp cannot vouch for the source: it is unreadable,
    /// or it changed less than a second ago. The kernel stamps changes from a
    /// coarse clock, so one more change within the same tick would leave the
    /// time as it is (the rule chapter discovery follows, after git's racily
    /// clean index entries).
    pub(crate) fn read(source_path: &str, source_type: &str) -> Option<Self> {
        let now = SystemTime::now();
        if !matches!(source_type, "folder" | LOOSE_PAGES) {
            let meta = fs::metadata(source_path).ok()?;
            return Some(Self {
                stamp: settled_nanos(meta.modified().ok()?, now)?,
                size: i64::try_from(meta.len()).ok()?,
            });
        }
        let root = Path::new(source_path);
        let mut fingerprint = Fnv::new();
        let mut size = 0_i64;
        for page in chapter_images(root, source_type) {
            let meta = fs::metadata(&page).ok()?;
            let modified = settled_nanos(meta.modified().ok()?, now)?;
            let relative = page.strip_prefix(root).unwrap_or(&page);
            fingerprint.write(relative.as_os_str().as_encoded_bytes());
            // Ends the name, so "a" + "bc" and "ab" + "c" differ.
            fingerprint.write(&[0]);
            fingerprint.write(&meta.len().to_le_bytes());
            fingerprint.write(&modified.to_le_bytes());
            size = size.saturating_add(i64::try_from(meta.len()).ok()?);
        }
        Some(Self {
            stamp: fingerprint.finish(),
            size,
        })
    }
}

/// A modified time as nanoseconds since the epoch, once it is old enough to
/// trust (see [`SourceStamp::read`]). A time in the future never is.
fn settled_nanos(modified: SystemTime, now: SystemTime) -> Option<i64> {
    if now.duration_since(modified).ok()? < Duration::from_secs(1) {
        return None;
    }
    i64::try_from(modified.duration_since(UNIX_EPOCH).ok()?.as_nanos()).ok()
}

/// FNV-1a, 64 bit: small and fixed, so a stored fingerprint means the same in
/// every build (`DefaultHasher` makes no such promise).
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    fn finish(&self) -> i64 {
        self.0.cast_signed()
    }
}

/// One page as stored: name, width, height.
#[derive(Serialize, Deserialize)]
struct StoredPage<'a>(#[serde(borrow)] Cow<'a, str>, Option<u32>, Option<u32>);

/// A chapter's source and the page list stored for it, if any.
pub(crate) struct ChapterPagesRow {
    pub(crate) source_path: String,
    pub(crate) source_type: String,
    /// The page count the chapter row carries.
    pub(crate) page_count: i64,
    stored: Option<(SourceStamp, String)>,
}

impl ChapterPagesRow {
    /// The stored page list, when it was listed from a source that looked
    /// like `stamp`. A stored list that no longer parses counts as none.
    pub(crate) fn pages_for(&self, stamp: SourceStamp) -> Option<Vec<PageInfo>> {
        let (stored, json) = self.stored.as_ref()?;
        if *stored != stamp {
            return None;
        }
        let pages: Vec<StoredPage<'_>> = serde_json::from_str(json).ok()?;
        Some(page_infos(pages.into_iter().map(
            |StoredPage(name, width, height)| (name.into_owned(), width.zip(height)),
        )))
    }
}

/// One read for everything `get_chapter_pages` needs from the database
/// before it touches the disk.
pub(crate) fn chapter_pages_row(
    conn: &Connection,
    root: &LibraryRoot,
    chapter_id: i64,
) -> Result<ChapterPagesRow, String> {
    conn.query_row(
        r#"
      SELECT ch.source_path, ch.source_type, ch.page_count,
             cp.source_stamp, cp.source_size, cp.pages
      FROM chapters ch
      LEFT JOIN chapter_pages cp ON cp.chapter_id = ch.id
      WHERE ch.id = ?1
      "#,
        params![chapter_id],
        |row| {
            let stored = match (
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<i64>>(4)?,
                row.get::<_, Option<String>>(5)?,
            ) {
                (Some(stamp), Some(size), Some(pages)) => {
                    Some((SourceStamp { stamp, size }, pages))
                }
                _ => None,
            };
            Ok(ChapterPagesRow {
                source_path: root.path_of(&row.get(0)?),
                source_type: row.get(1)?,
                page_count: row.get(2)?,
                stored,
            })
        },
    )
    .map_err(|e| format!("failed loading chapter source: {e}"))
}

/// Remembers `pages` as the list of a source that looked like `stamp`.
/// Lenient like the page-count write next to it: a failed write only means
/// the next listing reads the source again.
pub(crate) fn store_chapter_pages(
    conn: &Connection,
    chapter_id: i64,
    stamp: SourceStamp,
    pages: &[PageInfo],
) {
    let stored = pages
        .iter()
        .map(|page| StoredPage(Cow::Borrowed(page.name.as_str()), page.width, page.height))
        .collect::<Vec<_>>();
    let Ok(json) = serde_json::to_string(&stored) else {
        return;
    };
    let _ = conn.execute(
        r#"
      INSERT INTO chapter_pages (chapter_id, source_stamp, source_size, pages)
      VALUES (?1, ?2, ?3, ?4)
      ON CONFLICT(chapter_id) DO UPDATE SET
        source_stamp = excluded.source_stamp,
        source_size = excluded.source_size,
        pages = excluded.pages
      "#,
        params![chapter_id, stamp.stamp, stamp.size, json],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv_matches_the_published_test_vectors() {
        let hash = |text: &str| {
            let mut fnv = Fnv::new();
            fnv.write(text.as_bytes());
            fnv.0
        };
        assert_eq!(hash(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(hash("foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn a_modified_time_is_trusted_once_it_is_a_second_old() {
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let ago = |millis| now - Duration::from_millis(millis);
        assert_eq!(settled_nanos(ago(0), now), None);
        assert_eq!(settled_nanos(ago(999), now), None);
        assert_eq!(
            settled_nanos(ago(1000), now),
            Some(1_699_999_999_000_000_000)
        );
        // Stamped by a clock ahead of this one: waiting would not help.
        assert_eq!(settled_nanos(now + Duration::from_secs(5), now), None);
    }

    #[test]
    fn stored_pages_are_names_and_sizes() {
        let pages = vec![
            PageInfo {
                index: 0,
                name: "001.jpg".to_string(),
                width: Some(800),
                height: Some(3000),
            },
            PageInfo {
                index: 1,
                name: "sub/\"odd\".gif".to_string(),
                width: Some(500),
                height: Some(4000),
            },
            PageInfo {
                index: 2,
                name: "broken.png".to_string(),
                width: None,
                height: None,
            },
        ];
        let stored = pages
            .iter()
            .map(|page| StoredPage(Cow::Borrowed(page.name.as_str()), page.width, page.height))
            .collect::<Vec<_>>();
        let json = serde_json::to_string(&stored).expect("encode");
        assert_eq!(
            json,
            r#"[["001.jpg",800,3000],["sub/\"odd\".gif",500,4000],["broken.png",null,null]]"#
        );

        let stamp = SourceStamp { stamp: 7, size: 9 };
        let row = ChapterPagesRow {
            source_path: String::new(),
            source_type: "cbz".to_string(),
            page_count: 3,
            stored: Some((stamp, json)),
        };
        assert_eq!(row.pages_for(stamp), Some(pages));
        // Any difference in the source is a miss, and so is a list this
        // version cannot read.
        assert_eq!(row.pages_for(SourceStamp { stamp: 8, size: 9 }), None);
        assert_eq!(row.pages_for(SourceStamp { stamp: 7, size: 10 }), None);
        let unreadable = ChapterPagesRow {
            stored: Some((stamp, "{}".to_string())),
            ..row
        };
        assert_eq!(unreadable.pages_for(stamp), None);
    }
}
