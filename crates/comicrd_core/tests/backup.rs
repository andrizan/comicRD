use comicrd_core::{ComicRdCore, OpenChapterPayload, RenderPageTilePayload, SaveProgressPayload};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;

fn text(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

fn select_library(core: &ComicRdCore, folder: &Path) {
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(folder).unwrap(),
    )
    .expect("set library source");
}

fn selected_library(core: &ComicRdCore) -> String {
    let value = core
        .get_setting("library_source_input")
        .expect("setting")
        .expect("library");
    serde_json::from_str(&value).expect("json")
}

/// A square page of `size` pixels, so a test can tell whose page it got.
fn write_page(chapter: &Path, size: u32) {
    fs::create_dir_all(chapter).expect("chapter");
    image::DynamicImage::new_rgb8(size, size)
        .save(chapter.join("001.png"))
        .expect("page");
}

/// The backup of a version 2.x database from another PC, with its library in
/// `folder` (written with `separator`): "Comic A" with chapter 2 read to page
/// 4, a page of it marked, and the comic a favourite.
fn old_backup(dir: &Path, folder: &str, separator: &str) -> PathBuf {
    drop(ComicRdCore::open(dir).expect("create database"));
    let db = dir.join("comicrd.db");
    let conn = rusqlite::Connection::open(&db).expect("open database");
    let comic = format!("{folder}{separator}Comic A");
    let chapter = |number: i64| format!("{comic}{separator}{number:02}");
    conn.execute(
        "UPDATE app_settings SET value_json = ?1 WHERE key = 'library_source_input'",
        [serde_json::to_string(folder).unwrap()],
    )
    .expect("setting");
    conn.execute("INSERT INTO libraries VALUES (4, ?1, 1, 1)", [folder])
        .expect("library");
    conn.execute(
        "INSERT INTO comics (id, library_id, title, source_path, source_type, date_modified)
         VALUES (3, 4, 'Comic A', ?1, 'folder', 1)",
        [&comic],
    )
    .expect("comic");
    for number in [1, 2] {
        conn.execute(
            "INSERT INTO chapters (id, comic_id, title, chapter_index, source_path, source_type, page_count, date_modified)
             VALUES (?1, 3, ?2, ?1, ?3, 'folder', 9, 1)",
            rusqlite::params![number, format!("{number:02}"), chapter(number)],
        )
        .expect("chapter");
    }
    conn.execute_batch(
        "INSERT INTO reading_progress VALUES (2, 4, 9, 0, 1700000000);
         INSERT INTO page_bookmarks VALUES (1, 2, 4, 1700000000, 'here');",
    )
    .expect("progress");
    conn.execute(
        "INSERT INTO favorites (comic_source_path, created_at) VALUES (?1, 1)",
        [&comic],
    )
    .expect("favorite");
    conn.execute(
        "INSERT INTO bookmarks (chapter_source_path, comic_source_path, created_at) VALUES (?1, ?2, 1)",
        [&chapter(2), &comic],
    )
    .expect("bookmark");
    conn.execute(
        "INSERT INTO comic_info (source_path, modified_at, title) VALUES (?1, 1, 'The Pier')",
        [&chapter(2)],
    )
    .expect("comic info");
    conn.execute(
        "INSERT INTO comic_meta (comic_path, genres) VALUES (?1, 'Drama')",
        [&comic],
    )
    .expect("comic meta");
    conn.execute_batch("PRAGMA user_version = 0;")
        .expect("version");
    db
}

/// Everything [`old_backup`] holds, found again under a library here.
fn assert_restored(core: &ComicRdCore, library: &Path) {
    let comic = library.join("Comic A");
    let chapter = text(&comic.join("02"));
    let chapters = core
        .list_comic_chapters_raw(&text(&comic))
        .expect("chapters");
    assert_eq!(chapters.len(), 2);
    assert_eq!(chapters[1].source_path, chapter);
    assert_eq!(chapters[1].title, "Ch. 2 — The Pier");
    assert_eq!((chapters[1].last_page, chapters[1].total_pages), (4, 9));
    let history = core.list_reading_history().expect("history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].comic_source_path, text(&comic));
    assert_eq!(history[0].chapter_source_path, chapter);
    let marks = core
        .list_page_bookmarks(history[0].chapter_id)
        .expect("page marks");
    assert_eq!((marks.len(), marks[0].page), (1, 4));
    assert_eq!(
        core.list_bookmarks(&text(&comic)).expect("bookmarks"),
        [chapter]
    );
    assert!(core.is_favorited(&text(&comic)).expect("favorite"));
    let favorites = core.list_favorites().expect("favorites");
    assert_eq!(favorites[0].comic_source_path, text(&comic));
    let meta = core.get_comic_info(&text(&comic)).expect("info");
    assert_eq!(meta.expect("meta").genres, ["Drama"]);
    assert_eq!(
        core.get_chapter_pages(history[0].chapter_id)
            .expect("pages")
            .len(),
        1
    );
}

fn library_here(folder: &Path) {
    for chapter in ["01", "02"] {
        write_page(&folder.join("Comic A").join(chapter), 4);
    }
}

#[test]
fn a_backup_with_paths_of_any_os_matches_once_the_library_is_selected() {
    for (folder, separator) in [
        ("D:\\Komik", "\\"),
        ("\\\\nas\\Komik", "\\"),
        ("/home/other/Komik", "/"),
    ] {
        let temp = tempdir().expect("tempdir");
        let backup = old_backup(&temp.path().join("other-pc"), folder, separator);
        let library = temp.path().join("library");
        library_here(&library);
        let app_data = temp.path().join("app-data");
        let core = ComicRdCore::open(&app_data).expect("open core");

        core.import_database_backup(&backup).expect("import");
        // No library was in use here: the one of the backup is all there is.
        assert_eq!(selected_library(&core), folder);
        assert_eq!(core.list_reading_history().expect("history").len(), 1);

        select_library(&core, &library);
        assert_restored(&core, &library);
        drop(core);
        let core = ComicRdCore::open(&app_data).expect("reopen");
        assert!(core.key_migration_for_test().is_none());
        assert_restored(&core, &library);
        // The backup file is as it was, still good for version 2.x.
        let conn = rusqlite::Connection::open(&backup).expect("open backup");
        let path: String = conn
            .query_row("SELECT source_path FROM comics", [], |row| row.get(0))
            .expect("path");
        assert_eq!(path, format!("{folder}{separator}Comic A"));
    }
}

#[test]
fn an_import_keeps_the_library_folder_that_exists_here() {
    let temp = tempdir().expect("tempdir");
    let backup = old_backup(&temp.path().join("other-pc"), "/home/other/Komik", "/");
    let library = temp.path().join("library");
    library_here(&library);
    let core = ComicRdCore::open(temp.path().join("app-data")).expect("open core");
    select_library(&core, &library);

    core.import_database_backup(&backup).expect("import");
    assert_eq!(selected_library(&core), text(&library));
    assert_restored(&core, &library);
    // A scan finds it too.
    let summary = core.scan_libraries().expect("scan");
    assert_eq!((summary.comics, summary.chapters), (1, 2));
    assert_eq!(core.list_reading_history().expect("history").len(), 1);

    // The folder of the backup wins when it exists here as well.
    let same_here = temp.path().join("same-here");
    library_here(&same_here);
    let backup = old_backup(
        &temp.path().join("third-pc"),
        &text(&same_here),
        std::path::MAIN_SEPARATOR_STR,
    );
    core.import_database_backup(&backup).expect("import");
    assert_eq!(selected_library(&core), text(&same_here));
    assert_restored(&core, &same_here);
}

#[test]
fn a_backup_exported_here_is_good_on_another_pc() {
    let temp = tempdir().expect("tempdir");
    let (first, second) = (temp.path().join("first"), temp.path().join("second"));
    // The same comics in another folder on each PC.
    let backup = old_backup(
        &temp.path().join("old"),
        &text(&first),
        std::path::MAIN_SEPARATOR_STR,
    );
    library_here(&first);
    let core = ComicRdCore::open(temp.path().join("first-app-data")).expect("open core");
    core.import_database_backup(&backup).expect("import");
    assert_restored(&core, &first);
    let export = temp.path().join("export.zip");
    core.export_database_backup(&export).expect("export");
    drop(core);

    fs::rename(&first, &second).expect("the other PC");
    let core = ComicRdCore::open(temp.path().join("second-app-data")).expect("open core");
    select_library(&core, &second);
    core.import_database_backup(&export).expect("import");
    assert_eq!(selected_library(&core), text(&second));
    assert_restored(&core, &second);
}

#[test]
fn an_import_forgets_the_pages_read_before_and_moves_the_watch() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    // Chapter 2 here is a page of 8 pixels, in the backup one of 4.
    let library = temp.path().join("library");
    write_page(&library.join("Other").join("01"), 8);
    write_page(&library.join("Other").join("02"), 8);
    let imported_library = temp.path().join("imported");
    library_here(&imported_library);
    let backup = old_backup(
        &temp.path().join("other"),
        &text(&imported_library),
        std::path::MAIN_SEPARATOR_STR,
    );
    let core = ComicRdCore::open(&app_data).expect("open core");
    select_library(&core, &library);
    let (sender, changes) = channel();
    core.watch_library(Arc::new(move |change| {
        let _ = sender.send(change);
    }))
    .expect("watch");
    let comic = library.join("Other");
    let chapter_id = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: text(&comic),
            chapter_source_path: text(&comic.join("02")),
        })
        .expect("open chapter");
    assert_eq!(chapter_id, 2, "the id the backup uses for another chapter");
    let page_width = |core: &ComicRdCore| {
        core.render_page_tile(RenderPageTilePayload {
            chapter_id,
            page_index: 0,
            tile_index: 0,
        })
        .expect("page")
        .width
    };
    assert_eq!(page_width(&core), 8);

    core.import_database_backup(&backup).expect("import");
    assert_eq!(page_width(&core), 4);

    let added = imported_library.join("Comic New");
    fs::create_dir_all(&added).expect("new comic");
    while !changes
        .recv_timeout(Duration::from_secs(10))
        .expect("a change in the imported library")
        .comic_paths
        .contains(&text(&added))
    {}
}

#[test]
fn a_backup_that_cannot_be_used_changes_nothing() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    library_here(&library);
    let core = ComicRdCore::open(&app_data).expect("open core");
    select_library(&core, &library);
    let comic = library.join("Comic A");
    let chapter_id = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: text(&comic),
            chapter_source_path: text(&comic.join("01")),
        })
        .expect("open chapter");
    core.save_progress(SaveProgressPayload {
        chapter_id,
        last_page: 1,
        total_pages: 9,
        is_read: false,
    })
    .expect("save progress");

    let garbage = temp.path().join("garbage.db");
    fs::write(&garbage, vec![b'x'; 8192]).expect("garbage");
    assert!(core.import_database_backup(&garbage).is_err());
    // One whose change to keys fails half way.
    let refusing = old_backup(&temp.path().join("other"), "/home/other/Komik", "/");
    rusqlite::Connection::open(&refusing)
        .and_then(|conn| {
            conn.execute_batch(
                "CREATE TRIGGER refuse BEFORE UPDATE ON comic_meta
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
        })
        .expect("trigger");
    assert!(core.import_database_backup(&refusing).is_err());

    assert_eq!(core.list_reading_history().expect("history").len(), 1);
    assert_eq!(selected_library(&core), text(&library));
    let left = fs::read_dir(&app_data)
        .expect("app data")
        .map(|entry| entry.expect("entry").file_name())
        .filter(|name| {
            let name = name.to_string_lossy();
            name.contains("importing") || name.contains("pre-import")
        })
        .collect::<Vec<_>>();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn export_and_import_database_backup_replaces_active_database() {
    let temp = tempdir().expect("tempdir");
    let source_app_data = temp.path().join("source-app-data");
    let target_app_data = temp.path().join("target-app-data");
    let backup_path = temp.path().join("backup").join("comicrd-backup.zip");

    let source = ComicRdCore::open(&source_app_data).expect("open source");
    source
        .set_setting("app_locale", "\"id\"")
        .expect("set locale");
    source
        .export_database_backup(&backup_path)
        .expect("export backup");
    assert!(backup_path.exists());

    let target = ComicRdCore::open(&target_app_data).expect("open target");
    assert_eq!(
        target.get_setting("app_locale").expect("target locale"),
        Some("\"en\"".to_string())
    );

    target
        .import_database_backup(&backup_path)
        .expect("import backup");

    assert_eq!(
        target.get_setting("app_locale").expect("imported locale"),
        Some("\"id\"".to_string())
    );
    assert!(target_app_data
        .read_dir()
        .expect("target app data entries")
        .any(|entry| entry
            .expect("target app data entry")
            .file_name()
            .to_string_lossy()
            .starts_with("comicrd.db.pre-import-")));
}
