//! ComicInfo.xml, the ComicRack metadata most downloaders put in CBZ files
//! (and some in chapter or comic folders): series, summary, genres, credits
//! and each chapter's own title and number.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};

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
    sources: &[String],
) -> Result<HashMap<String, i64>, String> {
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
    source: &str,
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
    sources: &[String],
) -> Result<HashMap<String, ComicInfo>, String> {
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
    comic_path: &str,
    meta: Option<&ComicMeta>,
) -> Result<(), String> {
    let Some(meta) = meta else {
        conn.execute(
            "DELETE FROM comic_meta WHERE comic_path = ?1",
            params![comic_path],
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
            comic_path,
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

pub(crate) fn load_comic_meta(
    conn: &Connection,
    comic_path: &str,
) -> Result<Option<ComicMeta>, String> {
    conn.query_row(
        r#"
      SELECT series, summary, genres, writer, artist, publisher, year
      FROM comic_meta WHERE comic_path = ?1
      "#,
        params![comic_path],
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
    comic_paths: &[String],
) -> Result<HashMap<String, Vec<String>>, String> {
    let mut genres = HashMap::new();
    let mut stmt = conn
        .prepare("SELECT genres FROM comic_meta WHERE comic_path = ?1")
        .map_err(|e| format!("failed preparing genre query: {e}"))?;
    for path in comic_paths {
        let found = stmt
            .query_row(params![path], |row| row.get::<_, Option<String>>(0))
            .optional()
            .map_err(|e| format!("failed reading genres: {e}"))?
            .flatten();
        let list = split_genres(found);
        if !list.is_empty() {
            genres.insert(path.clone(), list);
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
