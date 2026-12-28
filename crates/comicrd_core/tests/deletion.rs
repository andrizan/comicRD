//! Deleting comics and chapters. Here "the trash" is a folder beside the
//! library.

use std::fs;
use std::path::{Path, PathBuf};

use comicrd_core::{
    ComicRdCore, OpenChapterPayload, RawComic, SavePageBookmarkPayload, SaveProgressPayload,
    SortBy, SortDir,
};
use tempfile::{TempDir, tempdir};

struct Shelf {
    temp: TempDir,
    core: ComicRdCore,
}

impl Shelf {
    /// A library with these files, every one of them ten bytes.
    fn with(files: &[&str]) -> Self {
        let temp = tempdir().expect("tempdir");
        for file in files {
            let path = temp.path().join("library").join(file);
            fs::create_dir_all(path.parent().unwrap()).expect("folder");
            fs::write(path, [0u8; 10]).expect("file");
        }
        fs::create_dir_all(temp.path().join("trash")).expect("trash");
        let core = ComicRdCore::open(temp.path().join("data")).expect("core");
        let library = temp.path().join("library").to_string_lossy().into_owned();
        core.set_setting(
            "library_source_input",
            &serde_json::to_string(&library).unwrap(),
        )
        .expect("setting");
        core.add_library(&library).expect("library");
        core.scan_libraries().expect("scan");
        Self { temp, core }
    }

    fn path(&self, name: &str) -> String {
        let library = self.temp.path().join("library");
        name.split('/')
            .fold(library, |path, name| path.join(name))
            .to_string_lossy()
            .into_owned()
    }

    fn trash(&self) -> impl Fn(&Path) -> Result<(), String> + use<> {
        let trash = self.temp.path().join("trash");
        move |path: &Path| {
            let to: PathBuf = trash.join(path.file_name().unwrap());
            fs::rename(path, to).map_err(|e| e.to_string())
        }
    }

    fn is_in_trash(&self, name: &str) -> bool {
        self.temp.path().join("trash").join(name).exists()
    }

    /// Reads a chapter to its end and marks everything there is to mark.
    fn read_and_mark(&self, comic: &str, chapter: &str) -> i64 {
        let (comic, chapter) = (self.path(comic), self.path(chapter));
        let id = self
            .core
            .open_chapter_for_reading(OpenChapterPayload {
                comic_source_path: comic.clone(),
                chapter_source_path: chapter,
            })
            .expect("open");
        self.core
            .save_progress(SaveProgressPayload {
                chapter_id: id,
                last_page: 0,
                total_pages: 1,
                is_read: true,
            })
            .expect("progress");
        self.core
            .add_page_bookmark(SavePageBookmarkPayload {
                chapter_id: id,
                page: 0,
                note: None,
            })
            .expect("bookmark");
        self.core.add_favorite(&comic).expect("favourite");
        id
    }

    fn comics(&self) -> Vec<RawComic> {
        self.core
            .list_library_comics_raw(SortBy::Name, SortDir::Asc)
            .expect("listing")
    }

    fn chapters(&self, comic: &str) -> Vec<String> {
        self.core
            .list_comic_chapters_raw(&self.path(comic))
            .expect("chapters")
            .into_iter()
            .map(|chapter| chapter.title)
            .collect()
    }

    fn history(&self) -> Vec<String> {
        self.core
            .list_reading_history()
            .expect("history")
            .into_iter()
            .map(|entry| entry.chapter_title)
            .collect()
    }
}

#[test]
fn a_deleted_comic_goes_to_the_trash_and_is_forgotten() {
    let shelf = Shelf::with(&[
        "Gone/Chapter 1/001.png",
        "Gone/Chapter 2/001.png",
        // Its name begins the same.
        "Gone 2/Chapter 1/001.png",
    ]);
    let id = shelf.read_and_mark("Gone", "Gone/Chapter 1");
    shelf.read_and_mark("Gone 2", "Gone 2/Chapter 1");

    shelf
        .core
        .delete_comic(&shelf.path("Gone"), shelf.trash())
        .expect("delete");

    assert!(shelf.is_in_trash("Gone/Chapter 2/001.png"));
    let left = shelf.comics();
    assert_eq!(left.len(), 1);
    assert_eq!(
        (left[0].title.as_str(), left[0].read_chapter_count),
        ("Gone 2", 1)
    );
    assert_eq!(shelf.core.get_progress(id).unwrap(), None);
    assert_eq!(shelf.core.list_reading_history().unwrap().len(), 1);
    assert_eq!(shelf.core.list_favorites().unwrap().len(), 1);
    assert!(
        shelf
            .core
            .list_bookmarks(&shelf.path("Gone"))
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        shelf
            .core
            .list_bookmarks(&shelf.path("Gone 2"))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_comic_that_is_one_archive_can_be_deleted() {
    let shelf = Shelf::with(&["Single.cbz", "Other.cbz"]);
    shelf
        .core
        .delete_comic(&shelf.path("Single.cbz"), shelf.trash())
        .expect("delete");
    assert!(shelf.is_in_trash("Single.cbz"));
    assert_eq!(shelf.comics().len(), 1);
}

#[test]
fn what_the_trash_does_not_take_stays_with_everything_known_about_it() {
    let shelf = Shelf::with(&["Comic/Chapter 1/001.png", "Comic/Chapter 2/001.png"]);
    let id = shelf.read_and_mark("Comic", "Comic/Chapter 1");
    let refuse = |_: &Path| Err("no trash on this drive".to_string());

    let comic = shelf.path("Comic");
    assert_eq!(
        shelf.core.delete_comic(&comic, refuse),
        Err("no trash on this drive".to_string())
    );
    // Neither does it count when something only says it did.
    assert!(shelf.core.delete_comic(&comic, |_| Ok(())).is_err());
    let problems = shelf
        .core
        .delete_chapters(&comic, &[shelf.path("Comic/Chapter 1")], refuse)
        .expect("an answer");
    assert_eq!(problems, ["Chapter 1: no trash on this drive"]);

    assert_eq!(shelf.chapters("Comic"), ["Chapter 1", "Chapter 2"]);
    assert!(shelf.core.get_progress(id).unwrap().is_some());
    assert_eq!(shelf.core.list_favorites().unwrap().len(), 1);
}

#[test]
fn deleted_chapters_leave_the_rest_of_the_comic_alone() {
    let shelf = Shelf::with(&[
        "Comic/Chapter 1/001.png",
        "Comic/Chapter 2.cbz",
        "Comic/Chapter 3/001.png",
    ]);
    shelf.read_and_mark("Comic", "Comic/Chapter 1");
    shelf.read_and_mark("Comic", "Comic/Chapter 3");
    assert_eq!(shelf.comics()[0].size_bytes, 30);

    let problems = shelf
        .core
        .delete_chapters(
            &shelf.path("Comic"),
            &[
                shelf.path("Comic/Chapter 3"),
                shelf.path("Comic/Chapter 2.cbz"),
            ],
            shelf.trash(),
        )
        .expect("delete");

    assert!(problems.is_empty(), "{problems:?}");
    assert!(shelf.is_in_trash("Chapter 2.cbz") && shelf.is_in_trash("Chapter 3"));
    assert_eq!(shelf.chapters("Comic"), ["Chapter 1"]);
    let comic = &shelf.comics()[0];
    assert_eq!(
        (
            comic.chapter_count,
            comic.read_chapter_count,
            comic.size_bytes
        ),
        (1, 1, 10)
    );
    // Reading goes on from what is left.
    assert_eq!(shelf.history(), ["Chapter 1"]);
    assert_eq!(
        shelf.core.list_bookmarks(&shelf.path("Comic")).unwrap(),
        [shelf.path("Comic/Chapter 1")]
    );
}

/// Loose pages are stored under the comic's own path: taking that path away
/// would take the whole comic.
#[test]
fn loose_pages_and_the_archive_itself_are_no_chapters_to_delete() {
    let shelf = Shelf::with(&["Loose/001.png", "Loose/Chapter 2/001.png", "Single.cbz"]);
    for comic in ["Loose", "Single.cbz"] {
        let path = shelf.path(comic);
        let problems = shelf
            .core
            .delete_chapters(&path, std::slice::from_ref(&path), shelf.trash())
            .expect("an answer");
        assert_eq!(problems.len(), 1);
        assert!(Path::new(&path).exists(), "{comic} is still there");
    }
}

#[test]
fn a_folder_goes_only_with_all_the_chapters_in_it() {
    let shelf = Shelf::with(&["Comic/Volume 1/001.png", "Comic/Volume 1/Extra.cbz"]);
    let comic = shelf.path("Comic");
    let (volume, extra) = (
        shelf.path("Comic/Volume 1"),
        shelf.path("Comic/Volume 1/Extra.cbz"),
    );
    let problems = shelf
        .core
        .delete_chapters(&comic, std::slice::from_ref(&volume), shelf.trash())
        .expect("an answer");
    assert_eq!(problems.len(), 1);
    assert!(Path::new(&extra).exists());

    let problems = shelf
        .core
        .delete_chapters(&comic, &[volume.clone(), extra], shelf.trash())
        .expect("delete");
    assert!(problems.is_empty(), "{problems:?}");
    assert!(!Path::new(&volume).exists());
}

#[test]
fn nothing_but_comics_and_their_chapters_can_be_deleted() {
    let shelf = Shelf::with(&["Comic/Chapter 1/001.png", "Comic/notes/todo.txt"]);
    let never = |path: &Path| -> Result<(), String> { panic!("{} was given away", path.display()) };
    let outside = shelf
        .temp
        .path()
        .join("data")
        .to_string_lossy()
        .into_owned();
    for path in [
        shelf.path(""),
        shelf.path("Comic/Chapter 1"),
        shelf.path("Comic/../Comic"),
        outside.clone(),
        String::new(),
    ] {
        assert!(shelf.core.delete_comic(&path, never).is_err(), "{path:?}");
    }
    let comic = shelf.path("Comic");
    assert!(
        shelf
            .core
            .delete_chapters(&comic, &[outside], never)
            .is_err()
    );
    let problems = shelf
        .core
        .delete_chapters(&comic, &[shelf.path("Comic/notes")], never)
        .expect("an answer");
    assert_eq!(problems.len(), 1);
}

/// Two library folders with the same comic share what is stored about it.
#[test]
fn a_comic_another_library_folder_has_is_not_forgotten() {
    let shelf = Shelf::with(&["Comic/Chapter 1/001.png"]);
    shelf.read_and_mark("Comic", "Comic/Chapter 1");
    let second = shelf.temp.path().join("second");
    fs::create_dir_all(second.join("Comic/Chapter 1")).expect("the other copy");
    shelf
        .core
        .add_library(&second.to_string_lossy())
        .expect("second library");

    shelf
        .core
        .delete_comic(&shelf.path("Comic"), shelf.trash())
        .expect("delete");
    assert_eq!(shelf.core.list_favorites().unwrap().len(), 1);
}
