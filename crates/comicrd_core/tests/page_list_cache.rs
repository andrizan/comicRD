//! The page list of a chapter is kept in the database and reused while its
//! source still looks the same.
use comicrd_core::{ComicRdCore, OpenChapterPayload, PageInfo, RenderPageTilePayload};
use image::{ImageBuffer, Rgba};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tempfile::{tempdir, TempDir};

struct Library {
    _temp: TempDir,
    app_data: PathBuf,
    root: PathBuf,
}

impl Library {
    fn new() -> Self {
        let temp = tempdir().expect("tempdir");
        let app_data = temp.path().join("app-data");
        let root = temp.path().join("library");
        fs::create_dir_all(&root).expect("library");
        Self {
            _temp: temp,
            app_data,
            root,
        }
    }

    /// A core on this library's data folder, like the app after a restart.
    fn open(&self) -> ComicRdCore {
        let core = ComicRdCore::open(&self.app_data).expect("open core");
        core.set_setting(
            "library_source_input",
            &serde_json::to_string(&self.root).unwrap(),
        )
        .expect("set library source");
        core
    }

    /// Rows in the page-list table, read past the core.
    fn stored_lists(&self) -> i64 {
        rusqlite::Connection::open(self.app_data.join("comicrd.db"))
            .expect("open database")
            .query_row("SELECT COUNT(*) FROM chapter_pages", [], |row| row.get(0))
            .expect("count stored page lists")
    }
}

fn open_chapter(core: &ComicRdCore, comic: &Path, chapter: &Path) -> i64 {
    core.open_chapter_for_reading(OpenChapterPayload {
        comic_source_path: comic.to_string_lossy().to_string(),
        chapter_source_path: chapter.to_string_lossy().to_string(),
    })
    .expect("open chapter")
}

/// Lists the chapter and says where the list came from: `true` for the
/// database, `false` for the source itself.
fn list(core: &ComicRdCore, chapter_id: i64) -> (Vec<PageInfo>, bool) {
    let before = core.cache_stats_for_test();
    let pages = core.get_chapter_pages(chapter_id).expect("pages");
    let after = core.cache_stats_for_test();
    let from_database = after.page_list_cache_hits - before.page_list_cache_hits;
    let from_source = after.page_list_loads - before.page_list_loads;
    assert_eq!(from_database + from_source, 1, "one listing, one origin");
    (pages, from_database == 1)
}

fn sizes(pages: &[PageInfo]) -> Vec<(&str, Option<u32>, Option<u32>)> {
    pages
        .iter()
        .map(|page| (page.name.as_str(), page.width, page.height))
        .collect()
}

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let image = ImageBuffer::from_pixel(width, height, Rgba([10u8, 20, 30, 255]));
    let mut cursor = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut cursor, image::ImageFormat::Png)
        .expect("encode png");
    cursor.into_inner()
}

fn create_cbz(path: &Path, entries: &[(&str, u32, u32)]) {
    let file = fs::File::create(path).expect("create zip");
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    for (name, width, height) in entries {
        zip.start_file(*name, options).expect("start file");
        zip.write_all(&png_bytes(*width, *height))
            .expect("write entry");
    }
    zip.finish().expect("finish zip");
}

fn create_cbt(path: &Path, entries: &[(&str, u32, u32)]) {
    let file = fs::File::create(path).expect("create tar");
    let mut builder = tar::Builder::new(file);
    for (name, width, height) in entries {
        let bytes = png_bytes(*width, *height);
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, name, bytes.as_slice())
            .expect("append tar entry");
    }
    builder.finish().expect("finish tar");
}

fn set_modified(path: &Path, time: SystemTime) {
    fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(time))
        .expect("set modified time");
}

/// Stamps `path` as last changed `seconds` ago. A source only vouches for a
/// stored page list once its modified time has settled, and a file a test
/// has just written has not.
fn set_age(path: &Path, seconds: u64) {
    set_modified(path, SystemTime::now() - Duration::from_secs(seconds));
}

#[test]
fn the_second_listing_comes_from_the_database_and_survives_a_restart() {
    let library = Library::new();
    let comic = library.root.join("Archive Comic.cbz");
    create_cbz(&comic, &[("10.png", 100, 50), ("2.png", 200, 80)]);
    set_age(&comic, 10);

    let core = library.open();
    let chapter_id = open_chapter(&core, &comic, &comic);
    let (first, from_database) = list(&core, chapter_id);
    assert!(!from_database, "nothing is stored before the first listing");
    assert_eq!(
        sizes(&first),
        [
            ("2.png", Some(200), Some(80)),
            ("10.png", Some(100), Some(50))
        ]
    );
    assert_eq!(library.stored_lists(), 1);

    let (second, from_database) = list(&core, chapter_id);
    assert!(from_database);
    assert_eq!(second, first);

    drop(core);
    let core = library.open();
    assert_eq!(open_chapter(&core, &comic, &comic), chapter_id);
    let (after_restart, from_database) = list(&core, chapter_id);
    assert!(from_database);
    assert_eq!(after_restart, first);
}

#[test]
fn a_stored_list_is_served_without_reading_the_archive() {
    let library = Library::new();
    let comic = library.root.join("Archive Comic.cbz");
    create_cbz(&comic, &[("1.png", 100, 50), ("2.png", 200, 80)]);
    set_age(&comic, 10);

    let core = library.open();
    let chapter_id = open_chapter(&core, &comic, &comic);
    let (first, _) = list(&core, chapter_id);

    // Same size and modified time, but no longer an archive: listing it
    // again could only fail.
    let meta = fs::metadata(&comic).expect("archive metadata");
    let modified = meta.modified().expect("modified time");
    fs::write(&comic, vec![0u8; meta.len() as usize]).expect("overwrite archive");
    set_modified(&comic, modified);

    let (second, from_database) = list(&core, chapter_id);
    assert!(from_database);
    assert_eq!(second, first);
}

#[test]
fn a_changed_archive_is_listed_again() {
    let library = Library::new();
    let comic = library.root.join("Archive Comic.cbz");
    create_cbz(&comic, &[("1.png", 100, 50), ("2.png", 200, 80)]);
    set_age(&comic, 10);

    let core = library.open();
    let chapter_id = open_chapter(&core, &comic, &comic);
    list(&core, chapter_id);

    // A different modified time.
    create_cbz(
        &comic,
        &[("1.png", 100, 50), ("2.png", 200, 80), ("3.png", 300, 90)],
    );
    set_age(&comic, 5);
    let (pages, from_database) = list(&core, chapter_id);
    assert!(!from_database);
    assert_eq!(pages.len(), 3);
    let (_, from_database) = list(&core, chapter_id);
    assert!(from_database, "the new list replaced the stored one");

    // The same modified time, a different size.
    let modified = fs::metadata(&comic)
        .and_then(|meta| meta.modified())
        .expect("modified time");
    create_cbz(&comic, &[("1.png", 640, 480)]);
    set_modified(&comic, modified);
    let (pages, from_database) = list(&core, chapter_id);
    assert!(!from_database);
    assert_eq!(sizes(&pages), [("1.png", Some(640), Some(480))]);
    assert_eq!(library.stored_lists(), 1);
}

#[test]
fn a_modified_time_that_has_not_settled_vouches_for_nothing() {
    let library = Library::new();
    let comic = library.root.join("Archive Comic.cbz");
    create_cbz(&comic, &[("1.png", 100, 50)]);
    // Stamped by a clock ahead of this one, which never settles by waiting.
    // (The line at one second is pinned by a unit test with a fixed clock;
    // a file "written just now" would make this test depend on how fast it
    // runs.)
    set_modified(&comic, SystemTime::now() + Duration::from_secs(3600));

    let core = library.open();
    let chapter_id = open_chapter(&core, &comic, &comic);
    let (_, from_database) = list(&core, chapter_id);
    assert!(!from_database);
    let (_, from_database) = list(&core, chapter_id);
    assert!(!from_database, "an unsettled source is listed every time");
    assert_eq!(library.stored_lists(), 0, "and its list is not stored");

    set_age(&comic, 10);
    let (_, from_database) = list(&core, chapter_id);
    assert!(!from_database);
    let (_, from_database) = list(&core, chapter_id);
    assert!(from_database, "once settled, the list is stored and reused");
}

#[test]
fn a_folder_chapter_is_listed_again_when_any_page_changes() {
    let library = Library::new();
    let comic = library.root.join("Comic A");
    let chapter = comic.join("Chapter 1");
    let nested = chapter.join("extra");
    fs::create_dir_all(&nested).expect("chapter");
    let first_page = chapter.join("1.png");
    let nested_page = nested.join("2.png");
    fs::write(&first_page, png_bytes(100, 50)).expect("page 1");
    fs::write(&nested_page, png_bytes(200, 80)).expect("page 2");
    set_age(&first_page, 10);
    set_age(&nested_page, 10);

    let core = library.open();
    let chapter_id = open_chapter(&core, &comic, &chapter);
    let (first, from_database) = list(&core, chapter_id);
    assert!(!from_database);
    assert_eq!(
        sizes(&first),
        [
            ("1.png", Some(100), Some(50)),
            ("2.png", Some(200), Some(80))
        ]
    );
    let (_, from_database) = list(&core, chapter_id);
    assert!(from_database);

    // A page replaced in place, in a nested folder: neither the chapter
    // folder's own modified time nor its list of names changes.
    fs::write(&nested_page, png_bytes(640, 480)).expect("replace page 2");
    set_age(&nested_page, 5);
    let (pages, from_database) = list(&core, chapter_id);
    assert!(!from_database);
    assert_eq!(pages[1].width, Some(640));
    let (_, from_database) = list(&core, chapter_id);
    assert!(from_database);

    // A page added.
    let third_page = chapter.join("3.png");
    fs::write(&third_page, png_bytes(300, 90)).expect("page 3");
    set_age(&third_page, 10);
    let (pages, from_database) = list(&core, chapter_id);
    assert!(!from_database);
    assert_eq!(pages.len(), 3);

    // A page renamed.
    list(&core, chapter_id);
    fs::rename(&third_page, chapter.join("0.png")).expect("rename page 3");
    let (pages, from_database) = list(&core, chapter_id);
    assert!(!from_database);
    assert_eq!(pages[0].name, "0.png");

    // A page removed.
    list(&core, chapter_id);
    fs::remove_file(&nested_page).expect("remove page 2");
    let (pages, from_database) = list(&core, chapter_id);
    assert!(!from_database);
    assert_eq!(pages.len(), 2);
}

#[test]
fn a_stored_list_does_not_extract_the_archive() {
    let library = Library::new();
    let comic = library.root.join("Archive Comic.cbt");
    create_cbt(&comic, &[("10.png", 100, 50), ("2.png", 200, 80)]);
    set_age(&comic, 10);

    let core = library.open();
    let chapter_id = open_chapter(&core, &comic, &comic);
    let session = library
        .app_data
        .join("rar-sessions")
        .join(format!("chapter-{chapter_id}"));
    let (first, from_database) = list(&core, chapter_id);
    assert!(!from_database);
    assert!(session.is_dir(), "the first listing extracts the pages");

    // A new start sweeps the extracted pages away.
    drop(core);
    let core = library.open();
    assert_eq!(open_chapter(&core, &comic, &comic), chapter_id);
    assert!(!session.exists());

    let (second, from_database) = list(&core, chapter_id);
    assert!(from_database);
    assert_eq!(second, first);
    assert!(
        !session.exists(),
        "listing a chapter (a neighbour chained into the reader) must not extract it"
    );

    // Reading a page still extracts on demand, and the stored order is the
    // order pages are read in.
    let page = core
        .render_page_tile(RenderPageTilePayload {
            chapter_id,
            page_index: 0,
            tile_index: 0,
        })
        .expect("read first page");
    assert_eq!((page.width, page.height), (200, 80));
    assert!(session.is_dir());
}

/// A chapter listed from the database has no extracted pages yet, so the
/// first pages the reader asks for all find it that way at the same moment.
#[test]
fn pages_of_a_chapter_listed_from_the_database_can_be_read_side_by_side() {
    let library = Library::new();
    let comic = library.root.join("Archive Comic.cbt");
    create_cbt(
        &comic,
        &[
            ("1.png", 100, 50),
            ("2.png", 200, 80),
            ("3.png", 300, 90),
            ("4.png", 400, 100),
        ],
    );
    set_age(&comic, 10);

    let core = library.open();
    let chapter_id = open_chapter(&core, &comic, &comic);
    list(&core, chapter_id);
    drop(core);

    let core = library.open();
    open_chapter(&core, &comic, &comic);
    let (pages, from_database) = list(&core, chapter_id);
    assert!(from_database);

    let read = |page_index: usize| {
        core.render_page_tile(RenderPageTilePayload {
            chapter_id,
            page_index,
            tile_index: 0,
        })
        .map(|page| (page.width, page.height))
    };
    let start = std::sync::Barrier::new(pages.len());
    let sizes = std::thread::scope(|scope| {
        let readers: Vec<_> = (0..pages.len())
            .map(|page_index| {
                let (read, start) = (&read, &start);
                scope.spawn(move || {
                    start.wait();
                    read(page_index)
                })
            })
            .collect();
        readers
            .into_iter()
            .map(|reader| reader.join().expect("join"))
            .collect::<Vec<_>>()
    });
    assert_eq!(
        sizes,
        [Ok((100, 50)), Ok((200, 80)), Ok((300, 90)), Ok((400, 100))]
    );
    // They extracted the chapter once, and nobody removed what another read.
    let session = library
        .app_data
        .join("rar-sessions")
        .join(format!("chapter-{chapter_id}"));
    assert_eq!(fs::read_dir(&session).expect("session dir").count(), 4);
}

#[test]
fn a_database_from_before_the_table_gains_it_on_open() {
    let library = Library::new();
    let comic = library.root.join("Archive Comic.cbz");
    create_cbz(&comic, &[("1.png", 100, 50)]);
    set_age(&comic, 10);

    let core = library.open();
    let chapter_id = open_chapter(&core, &comic, &comic);
    list(&core, chapter_id);
    drop(core);

    let database =
        rusqlite::Connection::open(library.app_data.join("comicrd.db")).expect("open database");
    database
        .execute_batch("DROP TABLE chapter_pages")
        .expect("drop table");
    drop(database);

    let core = library.open();
    assert_eq!(library.stored_lists(), 0);
    let (pages, from_database) = list(&core, chapter_id);
    assert!(!from_database);
    assert_eq!(pages.len(), 1);
    let (_, from_database) = list(&core, chapter_id);
    assert!(from_database);
}

#[test]
fn a_stored_list_goes_away_with_its_chapter() {
    let library = Library::new();
    let comic = library.root.join("Comic A");
    let kept = comic.join("Chapter 1");
    let removed = comic.join("Chapter 2");
    for chapter in [&kept, &removed] {
        fs::create_dir_all(chapter).expect("chapter");
        let page = chapter.join("1.png");
        fs::write(&page, png_bytes(100, 50)).expect("page");
        set_age(&page, 10);
    }

    let core = library.open();
    let kept_id = open_chapter(&core, &comic, &kept);
    let removed_id = open_chapter(&core, &comic, &removed);
    list(&core, kept_id);
    list(&core, removed_id);
    assert_eq!(library.stored_lists(), 2);

    fs::remove_dir_all(&removed).expect("remove chapter 2");
    core.optimize_database().expect("optimize");
    assert_eq!(library.stored_lists(), 1);
    let (_, from_database) = list(&core, kept_id);
    assert!(from_database, "the other chapter keeps its list");

    fs::remove_dir_all(&comic).expect("remove comic");
    core.optimize_database().expect("optimize");
    assert_eq!(library.stored_lists(), 0);
}
