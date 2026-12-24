//! ComicInfo.xml, the ComicRack metadata most downloaders put in CBZ files
//! (and some in chapter or comic folders): series, summary, genres, credits
//! and each chapter's own title and number.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use crate::ComicRdCore;
use crate::archive::comic_info::comic_info_bytes;
use crate::comic::chapters::discover_chapter_entries_for_comic;
use crate::db::file_modified_ts;
use crate::db::keys::{Key, LibraryRoot};
use crate::library::{library_root, stored_key};

impl ComicRdCore {
    /// Brings what is stored about a comic in line with its files when its
    /// page is visited. Returns whether anything shown changed, in the chapter
    /// list as well.
    ///
    /// A comic or chapter that was renamed gets its progress and marks back
    /// first (see relink.rs), and a chapter that never was one leaves (see
    /// loose_pages.rs). Then the ComicInfo.xml of the comic and its
    /// chapters is read where it changed since last time (one small read per
    /// changed source, outside the DB lock), for the comic page and the genre
    /// filter.
    pub fn refresh_comic_info(&self, comic_source_path: &str) -> Result<bool, String> {
        let root = {
            let conn = self.db()?;
            library_root(&conn).ok()
        };
        // Nothing is stored about a comic outside the library.
        let Some(root) = root.filter(|root| root.key_of(comic_source_path).is_some()) else {
            return Ok(false);
        };
        let chapters = match self.get_cached_chapter_discovery(comic_source_path) {
            Some(cached) => cached,
            None => discover_chapter_entries_for_comic(comic_source_path)?,
        };
        // Before the metadata, which is stored by name as well: what was read
        // under the old name is still good.
        let renamed = self.relink_visited_comic(&root, comic_source_path, &chapters)?;
        let chapter_paths = chapters
            .into_iter()
            .map(|chapter| chapter.source_path)
            .collect::<Vec<_>>();
        let dropped = self.forget_loose_pages(&root, comic_source_path, &chapter_paths)?;
        let changed = self.refresh_comic_info_with(&root, comic_source_path, &chapter_paths);
        // The progress moved whether or not the metadata could be read.
        if renamed || dropped {
            return Ok(true);
        }
        changed
    }

    pub(crate) fn refresh_comic_info_with(
        &self,
        root: &LibraryRoot,
        comic_source_path: &str,
        chapter_paths: &[String],
    ) -> Result<bool, String> {
        let comic = root.require_key(comic_source_path)?;
        let chapters = chapter_paths
            .iter()
            .map(|path| root.require_key(path))
            .collect::<Result<Vec<_>, _>>()?;
        // A folder comic may carry its own ComicInfo.xml; an archive comic is
        // its own (only) chapter.
        let mut sources = vec![comic.clone()];
        if Path::new(comic_source_path).is_dir() {
            sources.extend(chapters.iter().filter(|key| **key != comic).cloned());
        }
        let stored = {
            let conn = self.db()?;
            stored_info_times(&conn, &sources)?
        };
        let read = sources
            .iter()
            .filter_map(|source| {
                let path = root.path_of(source);
                let modified = file_modified_ts(Path::new(&path));
                (stored.get(source) != Some(&modified)).then(|| {
                    let info = comic_info_bytes(Path::new(&path))
                        .and_then(|bytes| parse_comic_info(&bytes));
                    (source.clone(), modified, info)
                })
            })
            .collect::<Vec<_>>();

        let mut conn = self.db()?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("failed starting comic info transaction: {e}"))?;
        let read_sources = read
            .iter()
            .map(|(source, _, _)| source.clone())
            .collect::<Vec<_>>();
        let before = load_comic_infos(&tx, &read_sources)?;
        let mut changed = false;
        for (source, modified, info) in &read {
            changed |= before.get(source) != info.as_ref();
            store_comic_info(&tx, source, *modified, info.as_ref())?;
        }
        let infos = load_comic_infos(&tx, &sources)?;
        let own = infos.get(&comic);
        let first_chapter = chapters.iter().find_map(|key| infos.get(key));
        let meta = merge_comic_meta(own, first_chapter);
        let meta_changed = load_comic_meta(&tx, &comic)? != meta;
        if meta_changed {
            store_comic_meta(&tx, &comic, meta.as_ref())?;
        }
        tx.commit()
            .map_err(|e| format!("failed saving comic info: {e}"))?;
        drop(conn);
        if meta_changed {
            // The listing carries the genres.
            self.clear_library_list_cache();
        }
        Ok(changed || meta_changed)
    }

    /// What ComicInfo.xml says about a comic, once it was read.
    pub fn get_comic_info(&self, comic_source_path: &str) -> Result<Option<ComicMeta>, String> {
        let conn = self.db()?;
        match stored_key(&conn, comic_source_path) {
            Some(comic) => load_comic_meta(&conn, &comic),
            None => Ok(None),
        }
    }
}

/// Gives each listed chapter the title its ComicInfo.xml makes for it (see
/// `chapter_display_title`). `path_and_title` points out the two fields.
pub(crate) fn retitle_from_comic_info<T>(
    conn: &Connection,
    root: &LibraryRoot,
    chapters: &mut [T],
    path_and_title: impl Fn(&mut T) -> (&String, &mut String),
) -> Result<(), String> {
    let keys = chapters
        .iter_mut()
        .filter_map(|chapter| root.key_of(path_and_title(chapter).0))
        .collect::<Vec<_>>();
    let infos = load_comic_infos(conn, &keys)?;
    for chapter in chapters {
        let (path, title) = path_and_title(chapter);
        let info = root.key_of(path).and_then(|key| infos.get(&key));
        if info.is_some() {
            *title = chapter_display_title(title, info);
        }
    }
    Ok(())
}

/// One ComicInfo.xml, the fields ComicRD shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComicInfo {
    pub title: Option<String>,
    pub number: Option<String>,
    pub series: Option<String>,
    pub summary: Option<String>,
    /// `Genre` then `Tags`, split on `,`/`;`, without repeats (case ignored).
    pub genres: Vec<String>,
    pub writer: Option<String>,
    /// `Penciller`, else `CoverArtist`.
    pub artist: Option<String>,
    pub publisher: Option<String>,
    pub year: Option<i64>,
}

/// What the comic page and the genre filter show about a comic: its own
/// ComicInfo.xml, else the first chapter's, field by field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComicMeta {
    pub series: Option<String>,
    pub summary: Option<String>,
    pub genres: Vec<String>,
    pub writer: Option<String>,
    pub artist: Option<String>,
    pub publisher: Option<String>,
    pub year: Option<i64>,
}

impl ComicMeta {
    fn is_empty(&self) -> bool {
        self == &ComicMeta::default()
    }
}

/// Parses ComicInfo.xml; None when it is not one (or not XML at all).
pub(crate) fn parse_comic_info(bytes: &[u8]) -> Option<ComicInfo> {
    let text = String::from_utf8_lossy(bytes);
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}')).ok()?;
    let root = doc.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("ComicInfo") {
        return None;
    }
    let mut info = ComicInfo::default();
    let mut genres = Vec::new();
    let mut tags = Vec::new();
    let mut penciller = None;
    let mut cover_artist = None;
    for node in root.children().filter(|node| node.is_element()) {
        let Some(value) = node
            .text()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
        else {
            continue;
        };
        match node.tag_name().name() {
            "Title" => info.title = Some(value),
            "Number" => info.number = Some(value),
            "Series" => info.series = Some(value),
            "Summary" => info.summary = Some(value),
            "Genre" => genres.extend(split_list(&value)),
            "Tags" => tags.extend(split_list(&value)),
            "Writer" => info.writer = Some(value),
            "Penciller" => penciller = Some(value),
            "CoverArtist" => cover_artist = Some(value),
            "Publisher" => info.publisher = Some(value),
            "Year" => info.year = value.parse::<i64>().ok().filter(|year| *year > 0),
            _ => {}
        }
    }
    for genre in genres.into_iter().chain(tags) {
        if !info
            .genres
            .iter()
            .any(|known| known.eq_ignore_ascii_case(&genre))
        {
            info.genres.push(genre);
        }
    }
    info.artist = penciller.or(cover_artist);
    Some(info)
}

fn split_list(value: &str) -> impl Iterator<Item = String> + '_ {
    value
        .split([',', ';'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_string)
}

/// The comic's summary: its own ComicInfo.xml where it says something, else
/// the first chapter's.
pub(crate) fn merge_comic_meta(
    own: Option<&ComicInfo>,
    first_chapter: Option<&ComicInfo>,
) -> Option<ComicMeta> {
    let pick = |field: fn(&ComicInfo) -> Option<String>| {
        own.and_then(field)
            .or_else(|| first_chapter.and_then(field))
    };
    let meta = ComicMeta {
        series: pick(|info| info.series.clone()),
        summary: pick(|info| info.summary.clone()),
        genres: own
            .map(|info| info.genres.clone())
            .filter(|genres| !genres.is_empty())
            .or_else(|| first_chapter.map(|info| info.genres.clone()))
            .unwrap_or_default(),
        writer: pick(|info| info.writer.clone()),
        artist: pick(|info| info.artist.clone()),
        publisher: pick(|info| info.publisher.clone()),
        year: own
            .and_then(|info| info.year)
            .or_else(|| first_chapter.and_then(|info| info.year)),
    };
    (!meta.is_empty()).then_some(meta)
}

/// The title a chapter is listed under: a file named only by its number
/// ("012", "12.5") becomes "Ch. 12 — <ComicInfo title>" when its ComicInfo
/// has a title; every other name stays as it is.
pub(crate) fn chapter_display_title(discovered: &str, info: Option<&ComicInfo>) -> String {
    let Some(title) = info.and_then(|info| info.title.as_deref()) else {
        return discovered.to_string();
    };
    let name = discovered.trim();
    let number_only = name.chars().any(|c| c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '_' | ' '));
    if !number_only {
        return discovered.to_string();
    }
    let number = info
        .and_then(|info| info.number.clone())
        .unwrap_or_else(|| {
            let trimmed = name.trim_start_matches('0');
            if trimmed.is_empty() || trimmed.starts_with('.') {
                format!("0{trimmed}")
            } else {
                trimmed.to_string()
            }
        });
    format!("Ch. {number} — {title}")
}

/// Stored modified times per source, for the sources that have a row.
pub(crate) fn stored_info_times(
    conn: &Connection,
    sources: &[Key],
) -> Result<HashMap<Key, i64>, String> {
    let mut times = HashMap::with_capacity(sources.len());
    let mut stmt = conn
        .prepare("SELECT modified_at FROM comic_info WHERE source_path = ?1")
        .map_err(|e| format!("failed preparing comic info query: {e}"))?;
    for source in sources {
        if let Some(modified) = stmt
            .query_row(params![source], |row| row.get::<_, i64>(0))
            .optional()
            .map_err(|e| format!("failed reading comic info: {e}"))?
        {
            times.insert(source.clone(), modified);
        }
    }
    Ok(times)
}

pub(crate) fn store_comic_info(
    conn: &Connection,
    source: &Key,
    modified_at: i64,
    info: Option<&ComicInfo>,
) -> Result<(), String> {
    let empty = ComicInfo::default();
    let info = info.unwrap_or(&empty);
    conn.execute(
        r#"
      INSERT INTO comic_info
        (source_path, modified_at, title, number, series, summary, genres,
         writer, artist, publisher, year)
      VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
      ON CONFLICT(source_path) DO UPDATE SET
        modified_at = excluded.modified_at, title = excluded.title,
        number = excluded.number, series = excluded.series,
        summary = excluded.summary, genres = excluded.genres,
        writer = excluded.writer, artist = excluded.artist,
        publisher = excluded.publisher, year = excluded.year
      "#,
        params![
            source,
            modified_at,
            info.title,
            info.number,
            info.series,
            info.summary,
            join_genres(&info.genres),
            info.writer,
            info.artist,
            info.publisher,
            info.year,
        ],
    )
    .map_err(|e| format!("failed storing comic info: {e}"))?;
    Ok(())
}

/// The stored ComicInfo of each source that had one.
pub(crate) fn load_comic_infos(
    conn: &Connection,
    sources: &[Key],
) -> Result<HashMap<Key, ComicInfo>, String> {
    let mut infos = HashMap::new();
    let mut stmt = conn
        .prepare(
            r#"
          SELECT title, number, series, summary, genres, writer, artist,
                 publisher, year
          FROM comic_info WHERE source_path = ?1
          "#,
        )
        .map_err(|e| format!("failed preparing comic info query: {e}"))?;
    for source in sources {
        let info = stmt
            .query_row(params![source], |row| {
                Ok(ComicInfo {
                    title: row.get(0)?,
                    number: row.get(1)?,
                    series: row.get(2)?,
                    summary: row.get(3)?,
                    genres: split_genres(row.get::<_, Option<String>>(4)?),
                    writer: row.get(5)?,
                    artist: row.get(6)?,
                    publisher: row.get(7)?,
                    year: row.get(8)?,
                })
            })
            .optional()
            .map_err(|e| format!("failed reading comic info: {e}"))?;
        if let Some(info) = info.filter(|info| info != &ComicInfo::default()) {
            infos.insert(source.clone(), info);
        }
    }
    Ok(infos)
}

pub(crate) fn store_comic_meta(
    conn: &Connection,
    comic: &Key,
    meta: Option<&ComicMeta>,
) -> Result<(), String> {
    let Some(meta) = meta else {
        conn.execute(
            "DELETE FROM comic_meta WHERE comic_path = ?1",
            params![comic],
        )
        .map_err(|e| format!("failed clearing comic meta: {e}"))?;
        return Ok(());
    };
    conn.execute(
        r#"
      INSERT INTO comic_meta
        (comic_path, series, summary, genres, writer, artist, publisher, year)
      VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
      ON CONFLICT(comic_path) DO UPDATE SET
        series = excluded.series, summary = excluded.summary,
        genres = excluded.genres, writer = excluded.writer,
        artist = excluded.artist, publisher = excluded.publisher,
        year = excluded.year
      "#,
        params![
            comic,
            meta.series,
            meta.summary,
            join_genres(&meta.genres),
            meta.writer,
            meta.artist,
            meta.publisher,
            meta.year,
        ],
    )
    .map_err(|e| format!("failed storing comic meta: {e}"))?;
    Ok(())
}

pub(crate) fn load_comic_meta(conn: &Connection, comic: &Key) -> Result<Option<ComicMeta>, String> {
    conn.query_row(
        r#"
      SELECT series, summary, genres, writer, artist, publisher, year
      FROM comic_meta WHERE comic_path = ?1
      "#,
        params![comic],
        |row| {
            Ok(ComicMeta {
                series: row.get(0)?,
                summary: row.get(1)?,
                genres: split_genres(row.get::<_, Option<String>>(2)?),
                writer: row.get(3)?,
                artist: row.get(4)?,
                publisher: row.get(5)?,
                year: row.get(6)?,
            })
        },
    )
    .optional()
    .map_err(|e| format!("failed reading comic meta: {e}"))
}

/// Genres of each listed comic that has any (for the library's filter).
pub(crate) fn load_genres(
    conn: &Connection,
    comics: &[Key],
) -> Result<HashMap<Key, Vec<String>>, String> {
    let mut genres = HashMap::new();
    let mut stmt = conn
        .prepare("SELECT genres FROM comic_meta WHERE comic_path = ?1")
        .map_err(|e| format!("failed preparing genre query: {e}"))?;
    for comic in comics {
        let found = stmt
            .query_row(params![comic], |row| row.get::<_, Option<String>>(0))
            .optional()
            .map_err(|e| format!("failed reading genres: {e}"))?
            .flatten();
        let list = split_genres(found);
        if !list.is_empty() {
            genres.insert(comic.clone(), list);
        }
    }
    Ok(genres)
}

fn join_genres(genres: &[String]) -> Option<String> {
    (!genres.is_empty()).then(|| genres.join("\n"))
}

fn split_genres(stored: Option<String>) -> Vec<String> {
    stored
        .map(|stored| {
            stored
                .lines()
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<ComicInfo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <Title>The Door Never Opened</Title>
  <Series>Twilight Keeper</Series>
  <Number>27</Number>
  <Summary>A keeper of the lighthouse &amp; her last letter.</Summary>
  <Genre>Drama, Mystery; drama</Genre>
  <Tags>Slow Burn, Mystery</Tags>
  <Writer>A. Writer</Writer>
  <CoverArtist>C. Artist</CoverArtist>
  <Publisher>Night Press</Publisher>
  <Year>2024</Year>
  <Manga>YesAndRightToLeft</Manga>
</ComicInfo>"#;

    #[test]
    fn parses_the_fields_comicrd_shows() {
        let info = parse_comic_info(SAMPLE.as_bytes()).expect("parse");
        assert_eq!(info.title.as_deref(), Some("The Door Never Opened"));
        assert_eq!(info.number.as_deref(), Some("27"));
        assert_eq!(info.series.as_deref(), Some("Twilight Keeper"));
        assert_eq!(
            info.summary.as_deref(),
            Some("A keeper of the lighthouse & her last letter.")
        );
        assert_eq!(info.genres, ["Drama", "Mystery", "Slow Burn"]);
        assert_eq!(info.writer.as_deref(), Some("A. Writer"));
        assert_eq!(info.artist.as_deref(), Some("C. Artist"));
        assert_eq!(info.publisher.as_deref(), Some("Night Press"));
        assert_eq!(info.year, Some(2024));
    }

    #[test]
    fn rejects_other_xml_and_garbage() {
        assert!(parse_comic_info(b"<rss><title>x</title></rss>").is_none());
        assert!(parse_comic_info(b"not xml at all").is_none());
        // A byte order mark is fine.
        let with_bom = format!("\u{feff}{SAMPLE}");
        assert!(parse_comic_info(with_bom.as_bytes()).is_some());
    }

    #[test]
    fn number_only_file_names_take_the_comicinfo_title() {
        let info = ComicInfo {
            title: Some("Pertemuan".to_string()),
            ..ComicInfo::default()
        };
        assert_eq!(
            chapter_display_title("012", Some(&info)),
            "Ch. 12 — Pertemuan"
        );
        assert_eq!(
            chapter_display_title("12.5", Some(&info)),
            "Ch. 12.5 — Pertemuan"
        );
        assert_eq!(
            chapter_display_title("000", Some(&info)),
            "Ch. 0 — Pertemuan"
        );
        let numbered = ComicInfo {
            number: Some("7".to_string()),
            ..info.clone()
        };
        assert_eq!(
            chapter_display_title("07", Some(&numbered)),
            "Ch. 7 — Pertemuan"
        );
        // Named files keep their name; no title keeps the number.
        assert_eq!(
            chapter_display_title("Chapter 12", Some(&info)),
            "Chapter 12"
        );
        assert_eq!(chapter_display_title("012", None), "012");
    }

    #[test]
    fn the_comic_falls_back_to_its_first_chapter_field_by_field() {
        let own = ComicInfo {
            series: Some("Own Series".to_string()),
            ..ComicInfo::default()
        };
        let first = ComicInfo {
            series: Some("Chapter Series".to_string()),
            summary: Some("From the chapter".to_string()),
            genres: vec!["Action".to_string()],
            ..ComicInfo::default()
        };
        let meta = merge_comic_meta(Some(&own), Some(&first)).expect("meta");
        assert_eq!(meta.series.as_deref(), Some("Own Series"));
        assert_eq!(meta.summary.as_deref(), Some("From the chapter"));
        assert_eq!(meta.genres, ["Action"]);
        assert!(merge_comic_meta(None, None).is_none());
    }
}
