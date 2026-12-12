use comicrd_core::{ComicRdCore, OpenChapterPayload, SaveProgressPayload, SortBy, SortDir};
use std::fs;
use std::io::Write;
use std::path::Path;
use tempfile::tempdir;

fn comic_info(fields: &[(&str, &str)]) -> String {
    let body: String = fields
        .iter()
        .map(|(tag, value)| format!("  <{tag}>{value}</{tag}>\n"))
        .collect();
    format!("<?xml version=\"1.0\"?>\n<ComicInfo>\n{body}</ComicInfo>\n")
}

/// A cbz chapter with one page and, when given, a ComicInfo.xml.
fn write_cbz(path: &Path, info: Option<&str>) {
    let file = fs::File::create(path).expect("create cbz");
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("001.png", options).expect("page");
    zip.write_all(b"page").expect("page bytes");
    if let Some(info) = info {
        zip.start_file("ComicInfo.xml", options).expect("info");
        zip.write_all(info.as_bytes()).expect("info bytes");
    }
    zip.finish().expect("finish cbz");
}

fn open_library(root: &Path) -> (ComicRdCore, std::path::PathBuf) {
    let library = root.join("library");
    fs::create_dir_all(&library).expect("library");
    let core = ComicRdCore::open(root.join("app-data")).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    core.add_library(&library.to_string_lossy())
        .expect("add library");
    (core, library)
}

fn titles(core: &ComicRdCore, comic: &Path) -> Vec<String> {
    core.list_comic_chapters_raw(&comic.to_string_lossy())
        .expect("chapters")
        .into_iter()
        .map(|chapter| chapter.title)
        .collect()
}

#[test]
fn chapter_comicinfo_titles_number_only_files_and_describes_the_comic() {
    let temp = tempdir().expect("tempdir");
    let (core, library) = open_library(temp.path());
    let comic = library.join("Twilight Keeper");
    fs::create_dir_all(&comic).expect("comic");
    write_cbz(
        &comic.join("001.cbz"),
        Some(&comic_info(&[
            ("Title", "The Pier"),
            ("Number", "1"),
            ("Series", "Twilight Keeper"),
            ("Summary", "A lighthouse keeper &amp; her letters."),
            ("Genre", "Drama, Mystery"),
            ("Writer", "A. Writer"),
            ("Penciller", "P. Artist"),
            ("Publisher", "Night Press"),
            ("Year", "2024"),
        ])),
    );
    write_cbz(
        &comic.join("002.cbz"),
        Some(&comic_info(&[("Title", "The Door Never Opened")])),
    );
    write_cbz(
        &comic.join("Extra Story.cbz"),
        Some(&comic_info(&[("Title", "Ignored")])),
    );
    let comic_path = comic.to_string_lossy().to_string();

    // Before anything was read: the file names.
    assert_eq!(titles(&core, &comic), ["001", "002", "Extra Story"]);
    assert!(core.get_comic_info(&comic_path).expect("info").is_none());

    assert!(core.refresh_comic_info(&comic_path).expect("refresh"));

    assert_eq!(
        titles(&core, &comic),
        [
            "Ch. 1 — The Pier",
            "Ch. 2 — The Door Never Opened",
            "Extra Story"
        ]
    );
    let meta = core
        .get_comic_info(&comic_path)
        .expect("info")
        .expect("meta from the first chapter");
    assert_eq!(meta.series.as_deref(), Some("Twilight Keeper"));
    assert_eq!(
        meta.summary.as_deref(),
        Some("A lighthouse keeper & her letters.")
    );
    assert_eq!(meta.genres, ["Drama", "Mystery"]);
    assert_eq!(meta.writer.as_deref(), Some("A. Writer"));
    assert_eq!(meta.artist.as_deref(), Some("P. Artist"));
    assert_eq!(meta.publisher.as_deref(), Some("Night Press"));
    assert_eq!(meta.year, Some(2024));

    // Nothing changed on disk: nothing is read again, nothing to reload.
    assert!(!core.refresh_comic_info(&comic_path).expect("refresh again"));

    // The reader and the history use the same titles.
    let chapter_id = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: comic_path.clone(),
            chapter_source_path: comic.join("002.cbz").to_string_lossy().to_string(),
        })
        .expect("open chapter");
    let context = core
        .get_chapter_context(chapter_id)
        .expect("context")
        .expect("context row");
    assert_eq!(context.title, "Ch. 2 — The Door Never Opened");
    core.save_progress(SaveProgressPayload {
        chapter_id,
        last_page: 0,
        total_pages: 1,
        is_read: false,
    })
    .expect("save progress");
    assert_eq!(
        core.list_reading_history().expect("history")[0].chapter_title,
        "Ch. 2 — The Door Never Opened"
    );
}

#[test]
fn the_comic_folder_comicinfo_wins_and_chapter_folders_count_too() {
    let temp = tempdir().expect("tempdir");
    let (core, library) = open_library(temp.path());
    let comic = library.join("Folder Comic");
    let chapter = comic.join("01");
    fs::create_dir_all(&chapter).expect("chapter");
    fs::write(chapter.join("001.png"), b"page").expect("page");
    fs::write(
        chapter.join("ComicInfo.xml"),
        comic_info(&[
            ("Title", "Opening"),
            ("Summary", "From the chapter"),
            ("Genre", "Action"),
        ]),
    )
    .expect("chapter info");
    fs::write(
        comic.join("ComicInfo.xml"),
        comic_info(&[("Series", "The Series"), ("Summary", "From the comic")]),
    )
    .expect("comic info");
    let comic_path = comic.to_string_lossy().to_string();

    core.refresh_comic_info(&comic_path).expect("refresh");

    assert_eq!(titles(&core, &comic), ["Ch. 1 — Opening"]);
    let meta = core
        .get_comic_info(&comic_path)
        .expect("info")
        .expect("meta");
    assert_eq!(meta.series.as_deref(), Some("The Series"));
    assert_eq!(meta.summary.as_deref(), Some("From the comic"));
    // Fields the comic's own file leaves out come from the first chapter.
    assert_eq!(meta.genres, ["Action"]);
}

#[test]
fn a_scan_reads_comicinfo_so_the_listing_carries_genres() {
    let temp = tempdir().expect("tempdir");
    let (core, library) = open_library(temp.path());
    write_cbz(
        &library.join("One Shot.cbz"),
        Some(&comic_info(&[("Genre", "Comedy; Slice of Life")])),
    );
    let plain = library.join("Plain Comic");
    fs::create_dir_all(&plain).expect("plain");
    write_cbz(&plain.join("Chapter 1.cbz"), None);

    core.scan_libraries().expect("scan");

    let comics = core
        .list_library_comics_raw(SortBy::Name, SortDir::Asc)
        .expect("listing");
    let genres = comics
        .iter()
        .map(|comic| (comic.title.as_str(), comic.genres.clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        genres,
        vec![
            (
                "One Shot",
                vec!["Comedy".to_string(), "Slice of Life".to_string()]
            ),
            ("Plain Comic", Vec::new()),
        ]
    );
}
