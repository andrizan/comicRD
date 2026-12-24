use comicrd_core::{
    ComicRdCore, OpenChapterPayload, SavePageBookmarkPayload, SaveProgressPayload, SortBy, SortDir,
};
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};
use tempfile::tempdir;

fn set_dir_modified(dir: &Path, time: SystemTime) {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Windows opens a folder only with backup semantics, and changes its
        // times only through a writable handle.
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        options.write(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    options
        .open(dir)
        .and_then(|dir| dir.set_modified(time))
        .expect("set folder modified time");
}

/// Gives the loose pages of "Comic A" the type 2.x stored for them.
fn store_loose_pages_like_2x(app_data: &Path) {
    let changed = rusqlite::Connection::open(app_data.join("comicrd.db"))
        .and_then(|db| {
            db.execute(
                "UPDATE chapters SET source_type = 'folder' WHERE source_path = 'Comic A'",
                [],
            )
        })
        .expect("change the type");
    assert_eq!(changed, 1);
}

#[test]
fn list_comic_chapters_raw_discovers_folder_root_images_child_folders_and_archives() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    let chapter_2 = comic.join("Chapter 2");
    let chapter_10 = comic.join("Chapter 10");
    let nested = comic.join("Extras");

    fs::create_dir_all(&chapter_10).expect("chapter 10");
    fs::create_dir_all(&chapter_2).expect("chapter 2");
    fs::create_dir_all(&nested).expect("nested");
    fs::write(comic.join("001.png"), b"").expect("root image");
    fs::write(chapter_10.join("001.jpg"), b"").expect("chapter 10 image");
    fs::write(chapter_2.join("001.jpg"), b"").expect("chapter 2 image");
    fs::write(nested.join("Bonus.cbz"), b"").expect("nested archive");

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");

    let chapters = core
        .list_comic_chapters_raw(&comic.to_string_lossy())
        .expect("list chapters");
    let titles = chapters
        .iter()
        .map(|chapter| chapter.title.as_str())
        .collect::<Vec<_>>();

    assert_eq!(
        titles,
        vec!["Chapter 1", "Chapter 2", "Chapter 10", "Bonus"]
    );
    assert_eq!(chapters[0].chapter_index, 1);
    assert_eq!(chapters[1].chapter_index, 2);
    assert_eq!(chapters[2].chapter_index, 3);
    assert_eq!(chapters[3].chapter_index, 4);
    assert_eq!(chapters[3].source_type, "cbz");
}

#[test]
fn a_cover_beside_the_chapters_is_not_a_chapter() {
    let temp = tempdir().expect("tempdir");
    let library = temp.path().join("library");
    let core = ComicRdCore::open(temp.path().join("app-data")).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let titles = |comic: &Path| {
        let chapters = core
            .list_comic_chapters_raw(&comic.to_string_lossy())
            .expect("list chapters");
        let numbers = chapters.iter().map(|it| it.chapter_index);
        assert!(numbers.eq(1..=chapters.len() as i64));
        chapters.into_iter().map(|it| it.title).collect::<Vec<_>>()
    };

    let comic = library.join("Comic A");
    fs::create_dir_all(comic.join("Chapter 1")).expect("chapter 1");
    fs::write(comic.join("Chapter 1").join("001.jpg"), b"").expect("a page");
    fs::write(comic.join("Chapter 2.cbz"), b"").expect("chapter 2");
    fs::write(comic.join("Cover.jpg"), b"").expect("a cover");
    assert_eq!(titles(&comic), ["Chapter 1", "Chapter 2"]);

    // Pages that lie loose still are a chapter, a cover among them or not.
    let loose = library.join("Comic B");
    fs::create_dir_all(loose.join("Extra")).expect("extra");
    fs::write(loose.join("Extra").join("001.jpg"), b"").expect("a page");
    fs::write(loose.join("cover.jpg"), b"").expect("a cover");
    fs::write(loose.join("001.jpg"), b"").expect("a page");
    assert_eq!(titles(&loose), ["Chapter 1", "Extra"]);

    // And a cover that is all there is can be looked at.
    let alone = library.join("Comic C");
    fs::create_dir_all(&alone).expect("comic c");
    fs::write(alone.join("cover.jpg"), b"").expect("a cover");
    assert_eq!(titles(&alone), ["Chapter 1"]);
}

/// 2.x listed a cover as "Chapter 1", with the pages of every folder in the
/// comic: reading it from there was reading the comic. The chapter goes, the
/// place and the marks stay.
#[test]
fn a_cover_that_was_stored_as_a_chapter_leaves_the_place_in_the_comic() {
    // The page the chapter was read to, of seven: those of the two chapters,
    // then the image itself. And where that is now.
    for (scans, last_page, place) in [
        (true, 4, (1, false)),
        (false, 4, (1, false)),
        // Finished, with the cover as the last page.
        (false, 6, (2, true)),
    ] {
        let temp = tempdir().expect("tempdir");
        let library = temp.path().join("library");
        let comic = library.join("Comic A");
        for chapter in ["Chapter 1", "Chapter 2"] {
            fs::create_dir_all(comic.join(chapter)).expect("a chapter");
            for page in ["1.jpg", "2.jpg", "3.jpg"] {
                fs::write(comic.join(chapter).join(page), b"").expect("a page");
            }
        }
        // Not named like a cover yet, for the chapter to be stored.
        fs::write(comic.join("front.jpg"), b"").expect("a loose page");
        let core = ComicRdCore::open(temp.path().join("app-data")).expect("open core");
        core.set_setting(
            "library_source_input",
            &serde_json::to_string(&library).unwrap(),
        )
        .expect("set library source");
        let comic_path = comic.to_string_lossy().to_string();
        let chapter_path = |name: &str| comic.join(name).to_string_lossy().to_string();
        let open = |chapter: &str| {
            core.open_chapter_for_reading(OpenChapterPayload {
                comic_source_path: comic_path.clone(),
                chapter_source_path: chapter.to_string(),
            })
            .expect("open a chapter")
        };
        let loose = open(&comic_path);
        core.save_progress(SaveProgressPayload {
            chapter_id: loose,
            last_page,
            total_pages: 7,
            is_read: last_page == 6,
        })
        .expect("save progress");
        for page in [2, 6] {
            core.add_page_bookmark(SavePageBookmarkPayload {
                chapter_id: loose,
                page,
                note: None,
            })
            .expect("mark a page");
        }
        let counts = || {
            let comics = core
                .list_library_comics_raw(SortBy::Name, SortDir::Asc)
                .expect("list");
            (
                comics[0].chapter_count,
                comics[0].in_progress_chapter_count,
                comics[0].read_chapter_count,
            )
        };
        let read = last_page == 6;
        assert_eq!(counts(), (3, i64::from(!read), i64::from(read)));
        store_loose_pages_like_2x(&temp.path().join("app-data"));

        fs::rename(comic.join("front.jpg"), comic.join("front cover.jpg")).expect("rename");
        if scans {
            core.scan_libraries().expect("scan");
        } else {
            assert!(core.refresh_comic_info(&comic_path).expect("visit"));
        }
        assert!(!core.refresh_comic_info(&comic_path).expect("visit again"));
        assert_eq!(counts(), (2, i64::from(!read), i64::from(read)));

        let history = core.list_reading_history().expect("history");
        assert_eq!(history.len(), 1);
        let latest = &history[0];
        assert_eq!(latest.chapter_source_path, chapter_path("Chapter 2"));
        assert_eq!((latest.last_page, latest.is_read), place);
        assert_eq!(latest.total_pages, 3);
        let marked = core
            .list_page_bookmarks(open(&chapter_path("Chapter 1")))
            .expect("marked pages");
        assert_eq!(marked.iter().map(|it| it.page).collect::<Vec<_>>(), [2]);
        assert_eq!(
            core.list_bookmarks(&comic_path).expect("bookmarks"),
            [chapter_path("Chapter 1")]
        );
    }
}

/// Images that were moved out of the comic's folder leave nothing behind
/// either, and a comic with a chapter it was read to later keeps that one.
#[test]
fn an_older_place_among_loose_pages_does_not_replace_a_newer_one() {
    let temp = tempdir().expect("tempdir");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    fs::create_dir_all(comic.join("Chapter 1")).expect("chapter 1");
    for page in ["1.jpg", "2.jpg", "3.jpg"] {
        fs::write(comic.join("Chapter 1").join(page), b"").expect("a page");
    }
    fs::write(comic.join("front.jpg"), b"").expect("a loose page");
    let core = ComicRdCore::open(temp.path().join("app-data")).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let comic_path = comic.to_string_lossy().to_string();
    let chapter = comic.join("Chapter 1").to_string_lossy().to_string();
    let read = |path: &str, last_page: i64| {
        let chapter_id = core
            .open_chapter_for_reading(OpenChapterPayload {
                comic_source_path: comic_path.clone(),
                chapter_source_path: path.to_string(),
            })
            .expect("open a chapter");
        core.save_progress(SaveProgressPayload {
            chapter_id,
            last_page,
            total_pages: 3,
            is_read: last_page == 2,
        })
        .expect("save progress");
    };
    read(&comic_path, 0);
    read(&chapter, 2);
    store_loose_pages_like_2x(&temp.path().join("app-data"));

    fs::remove_file(comic.join("front.jpg")).expect("remove");
    assert!(core.refresh_comic_info(&comic_path).expect("visit"));
    let history = core.list_reading_history().expect("history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].chapter_source_path, chapter);
    assert_eq!((history[0].last_page, history[0].is_read), (2, true));
}

/// The comic was one loose picture when it was read in 2.x; its chapters came
/// later. "Page 1 of 1" is that picture, not the first page of the chapters.
#[test]
fn a_place_among_loose_pages_is_not_counted_in_folders_that_came_later() {
    for (picture, chapters) in [("vol5.jpg", 2), ("cover.jpg", 1)] {
        let temp = tempdir().expect("tempdir");
        let app_data = temp.path().join("app-data");
        let library = temp.path().join("library");
        let comic = library.join("Comic A");
        fs::create_dir_all(&comic).expect("comic");
        fs::write(comic.join(picture), b"").expect("a loose picture");
        let core = ComicRdCore::open(&app_data).expect("open core");
        core.set_setting(
            "library_source_input",
            &serde_json::to_string(&library).unwrap(),
        )
        .expect("set library source");
        let comic_path = comic.to_string_lossy().to_string();
        let loose = core
            .open_chapter_for_reading(OpenChapterPayload {
                comic_source_path: comic_path.clone(),
                chapter_source_path: comic_path.clone(),
            })
            .expect("open a chapter");
        core.save_progress(SaveProgressPayload {
            chapter_id: loose,
            last_page: 0,
            total_pages: 1,
            is_read: true,
        })
        .expect("save progress");
        core.add_page_bookmark(SavePageBookmarkPayload {
            chapter_id: loose,
            page: 0,
            note: None,
        })
        .expect("mark a page");
        store_loose_pages_like_2x(&app_data);
        drop(core);
        fs::create_dir(comic.join("Chapter 2")).expect("chapter 2");
        for page in ["1.jpg", "2.jpg"] {
            fs::write(comic.join("Chapter 2").join(page), b"").expect("a page");
        }

        let core = ComicRdCore::open(&app_data).expect("open core again");
        core.scan_libraries().expect("scan");
        let listed = core.list_comic_chapters_raw(&comic_path).expect("list");
        assert_eq!(listed.len(), chapters, "{picture}");
        let chapter = listed.last().expect("chapter 2");
        assert_eq!(chapter.title, "Chapter 2");
        assert!(!chapter.is_read, "{picture}");
        assert_eq!(chapter.progress_updated_at, 0, "{picture}");
        let bookmarks = core.list_bookmarks(&comic_path).expect("bookmarks");
        assert!(!bookmarks.contains(&chapter.source_path), "{picture}");
        let history = core.list_reading_history().expect("history");
        if chapters == 2 {
            assert!(listed[0].is_read);
            assert_eq!(history.len(), 1);
            assert_eq!(history[0].chapter_source_path, comic_path);
            assert_eq!((history[0].last_page, history[0].total_pages), (0, 1));
            assert_eq!(core.list_page_bookmarks(loose).expect("marks").len(), 1);
        } else {
            // A cover is no chapter, and nothing else was read.
            assert!(history.is_empty());
        }
    }
}

/// "Chapter 1" once had the pages of the chapters beside it as well, and they
/// were read twice.
#[test]
fn loose_pages_are_a_chapter_without_the_folders_beside_them() {
    // How the comic comes to be looked at again after 2.x.
    for way in ["new", "scan", "visit", "open"] {
        let temp = tempdir().expect("tempdir");
        let app_data = temp.path().join("app-data");
        let library = temp.path().join("library");
        let comic = library.join("Comic A");
        fs::create_dir_all(comic.join("Chapter 2")).expect("chapter 2");
        for page in ["01.jpg", "02.jpg"] {
            fs::write(comic.join(page), [0; 10]).expect("a loose page");
        }
        for page in ["1.jpg", "2.jpg", "3.jpg"] {
            fs::write(comic.join("Chapter 2").join(page), [0; 100]).expect("a page");
        }
        let core = ComicRdCore::open(&app_data).expect("open core");
        core.set_setting(
            "library_source_input",
            &serde_json::to_string(&library).unwrap(),
        )
        .expect("set library source");
        let comic_path = comic.to_string_lossy().to_string();
        let chapter_path = comic.join("Chapter 2").to_string_lossy().to_string();
        let open = |chapter: &str| {
            core.open_chapter_for_reading(OpenChapterPayload {
                comic_source_path: comic_path.clone(),
                chapter_source_path: chapter.to_string(),
            })
            .expect("open a chapter")
        };
        let pages = |chapter: i64| {
            let pages = core.get_chapter_pages(chapter).expect("pages");
            pages.into_iter().map(|it| it.name).collect::<Vec<_>>()
        };
        let marks = |chapter: i64| {
            let marks = core.list_page_bookmarks(chapter).expect("marked pages");
            marks.iter().map(|it| it.page).collect::<Vec<_>>()
        };
        let loose = open(&comic_path);

        if way != "new" {
            store_loose_pages_like_2x(&app_data);
            assert_eq!(pages(loose).len(), 5, "as 2.x read it");
            core.save_progress(SaveProgressPayload {
                chapter_id: loose,
                last_page: 3,
                total_pages: 5,
                is_read: false,
            })
            .expect("save progress");
            for page in [1, 4] {
                core.add_page_bookmark(SavePageBookmarkPayload {
                    chapter_id: loose,
                    page,
                    note: None,
                })
                .expect("mark a page");
            }
        }
        match way {
            "scan" => drop(core.scan_libraries().expect("scan")),
            "visit" => assert!(core.refresh_comic_info(&comic_path).expect("visit")),
            "open" => assert_eq!(open(&comic_path), loose),
            _ => {}
        }

        assert_eq!(pages(loose), ["01.jpg", "02.jpg"], "{way}");
        let chapters = core.list_comic_chapters_raw(&comic_path).expect("list");
        assert_eq!(
            chapters
                .iter()
                .map(|it| (it.title.as_str(), it.size_bytes))
                .collect::<Vec<_>>(),
            [("Chapter 1", 20), ("Chapter 2", 300)],
            "{way}"
        );
        if way == "new" {
            continue;
        }
        // The fourth page of five was the second one of chapter 2. The loose
        // ones before it were read.
        let history = core.list_reading_history().expect("history");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].chapter_source_path, chapter_path, "{way}");
        assert_eq!((history[0].last_page, history[0].total_pages), (1, 3));
        assert!(chapters[0].is_read && !chapters[1].is_read, "{way}");
        assert_eq!(marks(loose), [1], "{way}");
        assert_eq!(marks(open(&chapter_path)), [2], "{way}");
        assert!(!core.refresh_comic_info(&comic_path).expect("visit again"));
    }
}

#[test]
fn list_comic_chapters_raw_sees_chapters_added_or_removed_since_the_last_listing() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    fs::create_dir_all(&comic).expect("comic");
    fs::write(comic.join("Chapter 1.cbz"), b"").expect("chapter 1");
    fs::write(comic.join("Chapter 2.cbz"), b"").expect("chapter 2");
    // A comic folder last changed long ago, so its first listing is cached.
    set_dir_modified(&comic, SystemTime::now() - Duration::from_secs(3600));

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let titles = || {
        core.list_comic_chapters_raw(&comic.to_string_lossy())
            .expect("list chapters")
            .into_iter()
            .map(|chapter| chapter.title)
            .collect::<Vec<_>>()
    };

    assert_eq!(titles(), vec!["Chapter 1", "Chapter 2"]);

    // A chapter downloaded while the comic page was open, then one deleted:
    // the next listing (going back to the page) shows both at once rather
    // than a cached discovery for up to a minute.
    fs::write(comic.join("Chapter 3.cbz"), b"").expect("chapter 3");
    assert_eq!(titles(), vec!["Chapter 1", "Chapter 2", "Chapter 3"]);
    fs::remove_file(comic.join("Chapter 1.cbz")).expect("remove chapter 1");
    assert_eq!(titles(), vec!["Chapter 2", "Chapter 3"]);
}

#[test]
fn list_comic_chapters_raw_finds_cb7_and_cbt_chapters() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    fs::create_dir_all(&comic).expect("comic");
    for name in [
        "Chapter 1.cb7",
        "Chapter 2.cbt",
        "Chapter 3.7z",
        "Chapter 4.tar",
    ] {
        fs::write(comic.join(name), b"").expect("chapter archive");
    }

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let chapters = core
        .list_comic_chapters_raw(&comic.to_string_lossy())
        .expect("list chapters");

    let kinds = chapters
        .iter()
        .map(|chapter| (chapter.title.as_str(), chapter.source_type.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        kinds,
        vec![
            ("Chapter 1", "cb7"),
            ("Chapter 2", "cbt"),
            ("Chapter 3", "7z"),
            ("Chapter 4", "tar"),
        ]
    );
}

#[test]
fn list_comic_chapters_raw_treats_archive_comic_as_single_chapter() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    fs::create_dir_all(&library).expect("library");
    let comic = library.join("Archive Comic.cbz");
    fs::write(&comic, b"").expect("archive comic");

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");

    let chapters = core
        .list_comic_chapters_raw(&comic.to_string_lossy())
        .expect("list chapters");

    assert_eq!(chapters.len(), 1);
    assert_eq!(chapters[0].title, "Chapter 1");
    assert_eq!(chapters[0].chapter_index, 1);
    assert_eq!(chapters[0].source_type, "cbz");
    assert_eq!(chapters[0].page_count, 0);
}

#[test]
fn list_comic_chapters_raw_treats_cbr_comic_as_single_chapter() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    fs::create_dir_all(&library).expect("library");
    let comic = library.join("Rar Comic.cbr");
    fs::write(&comic, b"not opened during raw chapter listing").expect("cbr");

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");

    let chapters = core
        .list_comic_chapters_raw(&comic.to_string_lossy())
        .expect("list chapters");

    assert_eq!(chapters.len(), 1);
    assert_eq!(chapters[0].title, "Chapter 1");
    assert_eq!(chapters[0].chapter_index, 1);
    assert_eq!(chapters[0].source_type, "cbr");
    assert_eq!(chapters[0].page_count, 0);
}

#[test]
fn list_comic_chapters_raw_orders_decimal_archives_after_whole_chapters() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    fs::create_dir_all(&comic).expect("comic");

    for name in [
        "Chapter 10.cbz",
        "Chapter 02.cbz",
        "Chapter 06.5.cbz",
        "Chapter 06.cbz",
        "Chapter 46.10.cbz",
        "Chapter 46.1.cbz",
        "Chapter 46.cbz",
        "Chapter 46.2.cbz",
        "Chapter 02-fix.cbz",
        "Chapter 07.cbz",
    ] {
        fs::write(comic.join(name), b"").expect("chapter archive");
    }

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");

    let chapters = core
        .list_comic_chapters_raw(&comic.to_string_lossy())
        .expect("list chapters");
    let titles = chapters
        .iter()
        .map(|chapter| chapter.title.as_str())
        .collect::<Vec<_>>();

    assert_eq!(
        titles,
        [
            "Chapter 02",
            "Chapter 02-fix",
            "Chapter 06",
            "Chapter 06.5",
            "Chapter 07",
            "Chapter 10",
            "Chapter 46",
            "Chapter 46.1",
            "Chapter 46.2",
            "Chapter 46.10"
        ]
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .iter()
        .map(|v| v.as_str())
        .collect::<Vec<_>>(),
        "decimal chapters (06.5, 46.1) must come after their whole chapter"
    );

    let indexes = chapters
        .iter()
        .map(|chapter| chapter.chapter_index)
        .collect::<Vec<_>>();
    assert_eq!(indexes, (1..=10).collect::<Vec<_>>());
}

#[test]
fn list_comic_chapters_raw_orders_decimal_folder_chapters_after_whole_chapters() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    for name in ["Chapter 06.5", "Chapter 06", "Chapter 07"] {
        fs::create_dir_all(comic.join(name)).expect("chapter dir");
    }
    fs::write(comic.join("Chapter 06").join("001.png"), b"").expect("page");
    fs::write(comic.join("Chapter 06.5").join("001.png"), b"").expect("page");
    fs::write(comic.join("Chapter 07").join("001.png"), b"").expect("page");

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");

    let chapters = core
        .list_comic_chapters_raw(&comic.to_string_lossy())
        .expect("list chapters");
    let titles = chapters
        .iter()
        .map(|chapter| chapter.title.as_str())
        .collect::<Vec<_>>();

    assert_eq!(
        titles,
        vec!["Chapter 06", "Chapter 06.5", "Chapter 07"],
        "folder chapter 06.5 must come after 06"
    );
}
