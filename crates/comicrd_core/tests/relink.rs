//! A comic folder or chapter file that was renamed keeps what was stored
//! about it, and nothing else ever takes that over.
use comicrd_core::{
    ComicRdCore, OpenChapterPayload, SavePageBookmarkPayload, SaveProgressPayload, SortBy, SortDir,
};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::{TempDir, tempdir};

fn text(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

struct Shelf {
    temp: TempDir,
    core: ComicRdCore,
    library: PathBuf,
}

impl Shelf {
    fn new() -> Self {
        let temp = tempdir().expect("tempdir");
        let library = temp.path().join("library");
        fs::create_dir_all(&library).expect("library");
        let core = ComicRdCore::open(temp.path().join("app-data")).expect("open core");
        let shelf = Self {
            temp,
            core,
            library,
        };
        shelf.select(&shelf.library);
        shelf
    }

    fn select(&self, folder: &Path) {
        self.core
            .set_setting(
                "library_source_input",
                &serde_json::to_string(folder).unwrap(),
            )
            .expect("set library source");
        self.core.add_library(&text(folder)).expect("add library");
    }

    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.temp.path().join("app-data").join("comicrd.db"))
            .expect("open database")
    }

    /// A comic folder with one archive per size, `1.cbz` and on.
    fn comic(&self, name: &str, sizes: &[usize]) -> PathBuf {
        let comic = self.library.join(name);
        fs::create_dir_all(&comic).expect("comic");
        for (index, size) in sizes.iter().enumerate() {
            fs::write(comic.join(format!("{}.cbz", index + 1)), vec![7u8; *size]).expect("chapter");
        }
        comic
    }

    fn open(&self, comic: &Path, chapter: &str) -> i64 {
        let chapter = if chapter.is_empty() {
            text(comic)
        } else {
            text(&comic.join(chapter))
        };
        self.core
            .open_chapter_for_reading(OpenChapterPayload {
                comic_source_path: text(comic),
                chapter_source_path: chapter,
            })
            .expect("open chapter")
    }

    /// Reads a chapter to page 5, and marks that page and the comic.
    fn read(&self, comic: &Path, chapter: &str) -> i64 {
        let chapter_id = self.open(comic, chapter);
        self.core
            .save_progress(SaveProgressPayload {
                chapter_id,
                last_page: 5,
                total_pages: 9,
                is_read: false,
            })
            .expect("save progress");
        self.core
            .add_page_bookmark(SavePageBookmarkPayload {
                chapter_id,
                page: 5,
                note: None,
            })
            .expect("page bookmark");
        self.core.add_favorite(&text(comic)).expect("favorite");
        chapter_id
    }

    /// The comics with progress, as the history names them, sorted.
    fn read_comics(&self) -> Vec<String> {
        let mut comics = self
            .core
            .list_reading_history()
            .expect("history")
            .into_iter()
            .map(|entry| entry.comic_source_path)
            .collect::<Vec<_>>();
        comics.sort();
        comics
    }

    /// Everything [`Self::read`] stored, found under this comic and chapter.
    fn assert_read(&self, comic: &Path, chapter: &str, chapter_id: i64) {
        let chapter = if chapter.is_empty() {
            text(comic)
        } else {
            text(&comic.join(chapter))
        };
        let history = self.core.list_reading_history().expect("history");
        assert_eq!(history.len(), 1, "{history:?}");
        assert_eq!(history[0].comic_source_path, text(comic));
        assert_eq!(history[0].chapter_source_path, chapter);
        assert_eq!(history[0].chapter_id, chapter_id);
        assert_eq!(history[0].last_page, 5);
        assert_eq!(
            history[0].comic_title,
            Path::new(comic).file_stem().unwrap().to_string_lossy()
        );
        assert_eq!(
            self.core
                .list_page_bookmarks(chapter_id)
                .expect("page marks")
                .len(),
            1
        );
        assert_eq!(
            self.core.list_bookmarks(&text(comic)).expect("bookmarks"),
            [chapter]
        );
        let favorites = self.core.list_favorites().expect("favorites");
        assert_eq!(favorites.len(), 1);
        assert_eq!(favorites[0].comic_source_path, text(comic));
    }

    fn assert_unread(&self, comic: &Path) {
        for chapter in self
            .core
            .list_comic_chapters_raw(&text(comic))
            .expect("chapters")
        {
            assert_eq!((chapter.last_page, chapter.progress_updated_at), (0, 0));
        }
        assert!(!self.core.is_favorited(&text(comic)).expect("favorite"));
        assert!(
            self.core
                .list_bookmarks(&text(comic))
                .expect("bookmarks")
                .is_empty()
        );
    }
}

#[test]
fn a_renamed_comic_keeps_everything_when_it_is_opened_or_scanned() {
    for scan in [false, true] {
        let shelf = Shelf::new();
        let old = shelf.comic("Old Title", &[100, 200, 300]);
        // Its name starts the same: not part of the renamed one.
        let neighbour = shelf.comic("Old Title 2", &[110, 210, 310]);
        shelf.open(&neighbour, "1.cbz");
        let chapter_id = shelf.read(&old, "2.cbz");

        let new = shelf.library.join("New Title");
        fs::rename(&old, &new).expect("rename comic");
        if scan {
            let summary = shelf.core.scan_libraries().expect("scan");
            assert_eq!((summary.comics, summary.chapters), (2, 6));
        } else {
            assert_ne!(shelf.open(&new, "1.cbz"), chapter_id);
        }

        shelf.assert_read(&new, "2.cbz", chapter_id);
        assert_eq!(shelf.open(&new, "2.cbz"), chapter_id);
        shelf.assert_unread(&neighbour);
        let listing = shelf
            .core
            .list_library_comics_raw(SortBy::Name, SortDir::Asc)
            .expect("listing");
        assert_eq!(listing.len(), 2);
        assert!(listing.iter().all(|comic| comic.chapter_count == 3));
    }
}

/// Rows of the comics and chapters tables.
fn row_counts(shelf: &Shelf) -> (i64, i64) {
    let count = |table: &str| {
        shelf
            .database()
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .expect("count")
    };
    (count("comics"), count("chapters"))
}

#[test]
fn visiting_the_page_of_a_renamed_comic_brings_its_progress_back() {
    let shelf = Shelf::new();
    let old = shelf.comic("Old Title", &[100, 200, 300]);
    let chapter_id = shelf.read(&old, "2.cbz");
    let new = shelf.library.join("New Title");
    fs::rename(&old, &new).expect("rename comic");
    // One of its chapters as well, and one is new.
    fs::rename(new.join("3.cbz"), new.join("3 - The End.cbz")).expect("rename chapter");
    fs::write(new.join("4.cbz"), vec![7u8; 400]).expect("new chapter");
    let rows = row_counts(&shelf);
    let progress = || {
        shelf
            .core
            .list_comic_chapters_raw(&text(&new))
            .expect("chapters")
            .into_iter()
            .map(|chapter| (chapter.title, chapter.last_page))
            .collect::<Vec<_>>()
    };
    assert!(progress().iter().all(|(_, last_page)| *last_page == 0));

    assert!(shelf.core.refresh_comic_info(&text(&new)).expect("visit"));

    shelf.assert_read(&new, "2.cbz", chapter_id);
    assert_eq!(
        progress(),
        [
            ("1".to_string(), 0),
            ("2".to_string(), 5),
            ("3 - The End".to_string(), 0),
            ("4".to_string(), 0)
        ]
    );
    let chapters = shelf
        .core
        .list_comic_chapters_raw(&text(&new))
        .expect("chapters");
    assert_eq!(
        comicrd_core::resume_chapter(&chapters, None),
        Some(1),
        "Continue goes on where reading stopped"
    );
    // Renamed rows only: the new chapter waits until the comic is opened.
    assert_eq!(row_counts(&shelf), rows);
    assert!(!shelf.core.refresh_comic_info(&text(&new)).expect("again"));
    assert_eq!(shelf.open(&new, "2.cbz"), chapter_id);
}

#[test]
fn visiting_a_comic_brings_back_a_renamed_chapter() {
    let shelf = Shelf::new();
    let comic = shelf.comic("Comic", &[100, 200, 300]);
    let chapter_id = shelf.read(&comic, "2.cbz");
    assert!(!shelf.core.refresh_comic_info(&text(&comic)).expect("visit"));
    // It moves to the end of the list with its new name.
    fs::rename(comic.join("2.cbz"), comic.join("9 - Finale.cbz")).expect("rename");

    assert!(shelf.core.refresh_comic_info(&text(&comic)).expect("visit"));

    shelf.assert_read(&comic, "9 - Finale.cbz", chapter_id);
    let context = shelf
        .core
        .get_chapter_context(chapter_id)
        .expect("context")
        .expect("chapter");
    assert_eq!(context.title, "9 - Finale");
    assert_eq!((context.chapter_position, context.chapter_total), (3, 3));
    assert!(!shelf.core.refresh_comic_info(&text(&comic)).expect("again"));
    // A scan has nothing left to correct.
    shelf.core.scan_libraries().expect("scan");
    shelf.assert_read(&comic, "9 - Finale.cbz", chapter_id);
}

#[test]
fn visiting_a_renamed_archive_brings_its_progress_back() {
    let shelf = Shelf::new();
    let old = shelf.library.join("One Shot.cbz");
    fs::write(&old, vec![1u8; 1234]).expect("archive");
    let chapter_id = shelf.read(&old, "");
    let new = shelf.library.join("Renamed.cbz");
    fs::rename(&old, &new).expect("rename archive");
    assert!(shelf.core.refresh_comic_info(&text(&new)).expect("visit"));
    shelf.assert_read(&new, "", chapter_id);
    assert!(!shelf.core.refresh_comic_info(&text(&new)).expect("again"));
}

#[test]
fn visiting_a_comic_nobody_read_yet_writes_no_rows() {
    let shelf = Shelf::new();
    // Something is missing, and could be either of two comics.
    let gone = ["First", "Second"].map(|name| {
        let comic = shelf.comic(name, &[100, 200, 300]);
        shelf.read(&comic, "2.cbz");
        comic
    });
    for comic in &gone {
        fs::remove_dir_all(comic).expect("delete comic");
    }
    let rows = row_counts(&shelf);
    let unrelated = shelf.comic("Unrelated", &[101, 201, 301]);
    let ambiguous = shelf.comic("Ambiguous", &[100, 200, 300]);
    for comic in [&unrelated, &ambiguous] {
        for _ in 0..2 {
            assert!(!shelf.core.refresh_comic_info(&text(comic)).expect("visit"));
        }
        shelf.assert_unread(comic);
    }
    assert_eq!(row_counts(&shelf), rows);
    assert_eq!(shelf.read_comics(), gone.map(|comic| text(&comic)));
}

#[test]
fn what_the_new_name_has_already_stays_when_the_old_one_is_taken_over() {
    let shelf = Shelf::new();
    let write = |comic: &Path| {
        for (chapter, bytes) in [("01", 100), ("02", 200)] {
            let chapter = comic.join(chapter);
            fs::create_dir_all(&chapter).expect("chapter");
            fs::write(chapter.join("001.png"), vec![0u8; bytes]).expect("page");
            fs::write(
                chapter.join("ComicInfo.xml"),
                "<ComicInfo><Title>Named</Title><Genre>Drama</Genre></ComicInfo>",
            )
            .expect("comic info");
        }
    };
    let old = shelf.library.join("Old Title");
    write(&old);
    shelf.core.refresh_comic_info(&text(&old)).expect("info");
    let chapter_id = shelf.read(&old, "02");

    // A copy whose page was visited, and which was marked, while the original
    // was still there.
    let new = shelf.library.join("New Title");
    write(&new);
    shelf.core.refresh_comic_info(&text(&new)).expect("info");
    shelf.core.add_favorite(&text(&new)).expect("favorite");
    shelf
        .core
        .add_bookmark(&text(&new.join("02")), &text(&new))
        .expect("bookmark");
    assert_eq!(shelf.read_comics(), [text(&old)]);
    fs::remove_dir_all(&old).expect("delete original");
    shelf.open(&new, "01");

    shelf.assert_read(&new, "02", chapter_id);
    let titles = shelf
        .core
        .list_comic_chapters_raw(&text(&new))
        .expect("chapters")
        .into_iter()
        .map(|chapter| chapter.title)
        .collect::<Vec<_>>();
    assert_eq!(titles, ["Ch. 1 — Named", "Ch. 2 — Named"]);
    let conn = shelf.database();
    for table in ["favorites", "comic_meta", "comics"] {
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .expect("count");
        assert_eq!(count, 1, "{table}");
    }
    let old_names: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM comic_info WHERE source_path LIKE 'Old%'",
            [],
            |row| row.get(0),
        )
        .expect("count");
    assert_eq!(old_names, 0);
}

#[test]
fn another_comic_with_the_same_chapter_names_takes_nothing_over() {
    for scan in [false, true] {
        let shelf = Shelf::new();
        let gone = shelf.comic("Gone", &[100, 200, 300]);
        shelf.read(&gone, "2.cbz");
        fs::remove_dir_all(&gone).expect("delete comic");

        // Same names, one size in common.
        let other = shelf.comic("Other", &[100, 201, 301]);
        if scan {
            shelf.core.scan_libraries().expect("scan");
        } else {
            shelf.open(&other, "2.cbz");
        }
        shelf.assert_unread(&other);
        assert_eq!(shelf.read_comics(), [text(&gone)]);
    }
}

#[test]
fn a_match_has_to_cover_enough_of_the_old_comic() {
    let shelf = Shelf::new();
    let gone = shelf.comic("Gone", &[100, 200, 300, 400, 500]);
    let chapter_id = shelf.read(&gone, "2.cbz");
    fs::remove_dir_all(&gone).expect("delete comic");
    // Two of five.
    let other = shelf.comic("Other", &[100, 200, 1, 2, 3]);
    shelf.open(&other, "2.cbz");
    shelf.assert_unread(&other);
    // Three of five, and chapters added since.
    let renamed = shelf.comic("Renamed", &[100, 200, 300, 2, 3, 600, 700]);
    shelf.open(&renamed, "1.cbz");
    shelf.assert_read(&renamed, "2.cbz", chapter_id);

    // One chapter alone is never enough.
    let shelf = Shelf::new();
    let single = shelf.comic("Single", &[100]);
    shelf.read(&single, "1.cbz");
    let new = shelf.library.join("Single Renamed");
    fs::rename(&single, &new).expect("rename comic");
    shelf.open(&new, "1.cbz");
    shelf.assert_unread(&new);
}

#[test]
fn a_copy_takes_nothing_while_the_original_is_there() {
    let shelf = Shelf::new();
    let original = shelf.comic("Original", &[100, 200, 300]);
    let chapter_id = shelf.read(&original, "2.cbz");
    let copy = shelf.comic("Copy", &[100, 200, 300]);
    shelf.open(&copy, "2.cbz");
    shelf.core.scan_libraries().expect("scan");
    shelf.assert_unread(&copy);
    shelf.assert_read(&original, "2.cbz", chapter_id);

    // Neither when the original is in another library folder.
    let elsewhere = shelf.temp.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).expect("other library");
    fs::rename(&original, elsewhere.join("Original")).expect("move comic");
    shelf.core.add_library(&text(&elsewhere)).expect("add");
    let second_copy = shelf.comic("Second Copy", &[100, 200, 300]);
    shelf.open(&second_copy, "2.cbz");
    shelf.assert_unread(&second_copy);
    shelf.assert_read(&original, "2.cbz", chapter_id);
}

#[test]
fn two_comics_that_could_be_the_old_one_are_left_alone() {
    for scan in [false, true] {
        let shelf = Shelf::new();
        let gone = ["First", "Second"].map(|name| {
            let comic = shelf.comic(name, &[100, 200, 300]);
            shelf.read(&comic, "2.cbz");
            comic
        });
        for comic in &gone {
            fs::remove_dir_all(comic).expect("delete comic");
        }
        let new = shelf.comic("Third", &[100, 200, 300]);
        if scan {
            shelf.core.scan_libraries().expect("scan");
        } else {
            shelf.open(&new, "2.cbz");
        }
        shelf.assert_unread(&new);
        assert_eq!(shelf.read_comics(), gone.map(|comic| text(&comic)));
    }
}

#[test]
fn a_renamed_archive_is_known_by_its_size_and_type() {
    for scan in [false, true] {
        let shelf = Shelf::new();
        let old = shelf.library.join("One Shot.cbz");
        fs::write(&old, vec![1u8; 1234]).expect("archive");
        let chapter_id = shelf.read(&old, "");
        fs::remove_file(&old).expect("delete archive");

        // Another type, then another size: another comic.
        let zip = shelf.library.join("Other.zip");
        fs::write(&zip, vec![1u8; 1234]).expect("archive");
        let larger = shelf.library.join("Larger.cbz");
        fs::write(&larger, vec![1u8; 1235]).expect("archive");
        shelf.open(&zip, "");
        shelf.open(&larger, "");
        shelf.assert_unread(&zip);
        shelf.assert_unread(&larger);

        let new = shelf.library.join("Renamed.CBZ");
        fs::write(&new, vec![1u8; 1234]).expect("archive");
        if scan {
            shelf.core.scan_libraries().expect("scan");
        } else {
            assert_eq!(shelf.open(&new, ""), chapter_id);
        }
        shelf.assert_read(&new, "", chapter_id);
    }
}

#[test]
fn a_renamed_chapter_keeps_its_place_in_the_comic() {
    for scan in [false, true] {
        let shelf = Shelf::new();
        let comic = shelf.comic("Comic", &[100, 200, 300, 300]);
        let chapter_id = shelf.read(&comic, "2.cbz");
        shelf
            .database()
            .execute("UPDATE chapters SET page_count = 9", [])
            .expect("page counts");

        fs::rename(comic.join("2.cbz"), comic.join("2 - The Pier.cbz")).expect("rename");
        if scan {
            shelf.core.scan_libraries().expect("scan");
        } else {
            assert_eq!(shelf.open(&comic, "2 - The Pier.cbz"), chapter_id);
        }
        shelf.assert_read(&comic, "2 - The Pier.cbz", chapter_id);
        let chapters = shelf
            .core
            .list_comic_chapters_raw(&text(&comic))
            .expect("chapters");
        assert_eq!(chapters.len(), 4);
        assert_eq!(chapters[1].title, "2 - The Pier");
        assert_eq!((chapters[1].last_page, chapters[1].page_count), (5, 9));
        let context = shelf
            .core
            .get_chapter_context(chapter_id)
            .expect("context")
            .expect("chapter");
        assert_eq!(context.title, "2 - The Pier");
        assert_eq!(context.chapter_total, 4, "no row of the old name is left");
    }
}

#[test]
fn a_renamed_chapter_that_could_be_several_starts_afresh() {
    let shelf = Shelf::new();
    let comic = shelf.comic("Comic", &[100, 300, 300]);
    let chapter_id = shelf.read(&comic, "2.cbz");
    // Another chapter of the same size is still there.
    fs::rename(comic.join("2.cbz"), comic.join("2b.cbz")).expect("rename");
    assert_ne!(shelf.open(&comic, "2b.cbz"), chapter_id);

    // Two new ones of the size of the one that is gone.
    let other = shelf.comic("Other", &[100, 200, 300]);
    let chapter_id = shelf.open(&other, "2.cbz");
    fs::rename(other.join("2.cbz"), other.join("2a.cbz")).expect("rename");
    fs::copy(other.join("2a.cbz"), other.join("2b.cbz")).expect("copy");
    assert_ne!(shelf.open(&other, "2a.cbz"), chapter_id);
    assert_ne!(shelf.open(&other, "2b.cbz"), chapter_id);
}

#[test]
fn a_comic_renamed_while_the_library_moved_is_still_found() {
    let shelf = Shelf::new();
    let old = shelf.comic("Old Title", &[100, 200, 300]);
    let chapter_id = shelf.read(&old, "2.cbz");
    let moved = shelf.temp.path().join("moved");
    fs::rename(&shelf.library, &moved).expect("move library");
    let new = moved.join("New Title");
    fs::rename(moved.join("Old Title"), &new).expect("rename comic");
    shelf.select(&moved);
    shelf
        .core
        .set_chapters_read(&text(&new), &[text(&new.join("1.cbz"))], true)
        .expect("mark");
    shelf.assert_read(&new, "2.cbz", chapter_id);
}
