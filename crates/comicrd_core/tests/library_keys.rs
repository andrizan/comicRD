//! The database names comics and chapters relative to the library folder: a
//! library that moves keeps its data, and databases from before that change.
use comicrd_core::{
    ComicRdCore, OpenChapterPayload, SavePageBookmarkPayload, SaveProgressPayload, SortBy, SortDir,
};
use std::fs;
use std::path::{Path, PathBuf};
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

fn write_chapter(chapter: &Path, bytes: usize) {
    fs::create_dir_all(chapter).expect("chapter");
    fs::write(chapter.join("001.png"), vec![0u8; bytes]).expect("page");
}

fn open_chapter(core: &ComicRdCore, comic: &Path, chapter: &Path) -> i64 {
    core.open_chapter_for_reading(OpenChapterPayload {
        comic_source_path: text(comic),
        chapter_source_path: text(chapter),
    })
    .expect("open chapter")
}

fn read_to(core: &ComicRdCore, chapter_id: i64, last_page: i64) {
    core.save_progress(SaveProgressPayload {
        chapter_id,
        last_page,
        total_pages: 9,
        is_read: false,
    })
    .expect("save progress");
}

fn listed(core: &ComicRdCore) -> Vec<String> {
    core.list_library_comics_raw(SortBy::Name, SortDir::Asc)
        .expect("listing")
        .into_iter()
        .map(|comic| comic.source_path)
        .collect()
}

/// Every path the database holds, except the library folders.
fn stored_paths(db: &Path) -> Vec<String> {
    let conn = rusqlite::Connection::open(db).expect("open database");
    let mut stmt = conn
        .prepare(
            r#"
          SELECT 'comic ' || source_path FROM comics
          UNION ALL SELECT 'chapter ' || source_path FROM chapters
          UNION ALL SELECT 'favorite ' || comic_source_path FROM favorites
          UNION ALL SELECT 'bookmark ' || chapter_source_path || ' of ' || comic_source_path FROM bookmarks
          UNION ALL SELECT 'info ' || source_path FROM comic_info
          UNION ALL SELECT 'meta ' || comic_path FROM comic_meta
          ORDER BY 1
          "#,
        )
        .expect("prepare");
    let rows = stmt.query_map([], |row| row.get(0)).expect("query");
    rows.collect::<Result<_, _>>().expect("paths")
}

/// A library with one comic of two chapters, in use for a while: chapter 2
/// read to page 3, a page, a chapter and the comic marked, ComicInfo read.
fn used_library(core: &ComicRdCore, library: &Path) {
    let comic = library.join("Comic A");
    write_chapter(&comic.join("Chapter 1"), 100);
    write_chapter(&comic.join("02"), 200);
    fs::write(
        comic.join("02").join("ComicInfo.xml"),
        "<ComicInfo><Title>The Pier</Title><Genre>Drama</Genre></ComicInfo>",
    )
    .expect("comic info");
    select_library(core, library);
    core.refresh_comic_info(&text(&comic)).expect("comic info");
    let chapter_id = open_chapter(core, &comic, &comic.join("02"));
    read_to(core, chapter_id, 3);
    core.add_page_bookmark(SavePageBookmarkPayload {
        chapter_id,
        page: 3,
        note: Some("here".to_string()),
    })
    .expect("page bookmark");
    core.add_favorite(&text(&comic)).expect("favorite");
}

/// What [`used_library`] did, seen under `library`.
fn assert_used(core: &ComicRdCore, library: &Path) {
    let comic = library.join("Comic A");
    let chapter = comic.join("02");
    let listing = core
        .list_library_comics_raw(SortBy::Name, SortDir::Asc)
        .expect("listing");
    assert_eq!(listing.len(), 1);
    assert_eq!(listing[0].source_path, text(&comic));
    assert_eq!(listing[0].chapter_count, 2);
    assert_eq!(listing[0].in_progress_chapter_count, 1);
    assert_eq!(listing[0].genres, ["Drama"]);

    let chapters = core
        .list_comic_chapters_raw(&text(&comic))
        .expect("chapters");
    assert_eq!(chapters[0].source_path, text(&chapter));
    assert_eq!(chapters[0].title, "Ch. 2 — The Pier");
    assert_eq!((chapters[0].last_page, chapters[0].total_pages), (3, 9));

    let history = core.list_reading_history().expect("history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].comic_source_path, text(&comic));
    assert_eq!(history[0].chapter_source_path, text(&chapter));
    assert_eq!(history[0].chapter_title, "Ch. 2 — The Pier");
    let chapter_id = history[0].chapter_id;
    let marks = core.list_page_bookmarks(chapter_id).expect("page marks");
    assert_eq!(marks.len(), 1);
    assert_eq!((marks[0].page, marks[0].note.as_str()), (3, "here"));
    let context = core
        .get_chapter_context(chapter_id)
        .expect("context")
        .expect("chapter");
    assert_eq!(context.comic_source_path, text(&comic));
    assert_eq!(context.chapter_source_path, text(&chapter));
    assert_eq!(core.get_chapter_pages(chapter_id).expect("pages").len(), 1);

    assert_eq!(
        core.list_bookmarks(&text(&comic)).expect("bookmarks"),
        [text(&chapter)]
    );
    assert!(core.is_favorited(&text(&comic)).expect("favorite"));
    let favorites = core.list_favorites().expect("favorites");
    assert_eq!(favorites.len(), 1);
    assert_eq!(favorites[0].comic_source_path, text(&comic));
    let meta = core
        .get_comic_info(&text(&comic))
        .expect("info")
        .expect("meta");
    assert_eq!(meta.genres, ["Drama"]);
}

#[test]
fn a_library_that_moves_keeps_everything_once_it_is_selected_again() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let (old, new) = (temp.path().join("old"), temp.path().join("disk/new"));
    let core = ComicRdCore::open(&app_data).expect("open core");
    used_library(&core, &old);
    assert_used(&core, &old);
    assert_eq!(
        stored_paths(&app_data.join("comicrd.db")),
        [
            "bookmark Comic A/02 of Comic A",
            "chapter Comic A/02",
            "chapter Comic A/Chapter 1",
            "comic Comic A",
            "favorite Comic A",
            "info Comic A",
            "info Comic A/02",
            "info Comic A/Chapter 1",
            "meta Comic A",
        ]
    );

    fs::create_dir_all(new.parent().unwrap()).expect("disk");
    fs::rename(&old, &new).expect("move library");
    select_library(&core, &new);
    assert_used(&core, &new);

    // Going on reading adds to the same rows.
    let comic = new.join("Comic A");
    let history = core.list_reading_history().expect("history");
    assert_eq!(
        open_chapter(&core, &comic, &comic.join("02")),
        history[0].chapter_id
    );
    assert_used(&core, &new);
}

/// Rewrites the database as version 2.x kept it: every path absolute.
fn turn_back_to_paths(db: &Path, library: &Path) {
    let conn = rusqlite::Connection::open(db).expect("open database");
    let folder = format!("{}{}", text(library), std::path::MAIN_SEPARATOR);
    for (table, column) in [
        ("comics", "source_path"),
        ("chapters", "source_path"),
        ("favorites", "comic_source_path"),
        ("bookmarks", "chapter_source_path"),
        ("bookmarks", "comic_source_path"),
        ("comic_info", "source_path"),
        ("comic_meta", "comic_path"),
    ] {
        conn.execute(
            &format!("UPDATE {table} SET {column} = ?1 || replace({column}, '/', ?2)"),
            [&folder, std::path::MAIN_SEPARATOR_STR],
        )
        .expect("absolute paths");
    }
    conn.execute_batch("PRAGMA user_version = 0;")
        .expect("version");
}

fn before_keys_copies(app_data: &Path) -> Vec<PathBuf> {
    let mut copies = fs::read_dir(app_data)
        .expect("app data")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| text(path).contains(".before-keys"))
        .collect::<Vec<_>>();
    copies.sort();
    copies
}

#[test]
fn a_database_of_absolute_paths_changes_over_once_and_keeps_everything() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let db = app_data.join("comicrd.db");
    let library = temp.path().join("library");
    let core = ComicRdCore::open(&app_data).expect("open core");
    // A new database has nothing to change and nothing to back up.
    assert!(core.key_migration_for_test().is_none());
    assert!(before_keys_copies(&app_data).is_empty());
    used_library(&core, &library);
    drop(core);
    let keys = stored_paths(&db);
    turn_back_to_paths(&db, &library);
    let absolute = stored_paths(&db);
    assert_ne!(absolute, keys);

    let core = ComicRdCore::open(&app_data).expect("open old database");
    let report = core.key_migration_for_test().expect("a migration");
    assert_eq!(report, &Default::default(), "nothing merged, nothing left");
    assert_used(&core, &library);
    drop(core);
    assert_eq!(stored_paths(&db), keys);
    // The way back to 2.x: the database as it was.
    let copies = before_keys_copies(&app_data);
    assert_eq!(copies, [app_data.join("comicrd.db.before-keys")]);
    assert_eq!(stored_paths(&copies[0]), absolute);

    let core = ComicRdCore::open(&app_data).expect("open again");
    assert!(core.key_migration_for_test().is_none());
    assert_used(&core, &library);
    drop(core);
    assert_eq!(stored_paths(&db), keys);
    assert_eq!(before_keys_copies(&app_data).len(), 1);

    // An earlier copy is never written over.
    turn_back_to_paths(&db, &library);
    drop(ComicRdCore::open(&app_data).expect("open once more"));
    assert_eq!(before_keys_copies(&app_data).len(), 2);
    assert_eq!(stored_paths(&copies[0]), absolute);
}

#[test]
fn the_copy_from_before_the_keys_holds_what_was_still_in_the_log() {
    let temp = tempdir().expect("tempdir");
    let library = temp.path().join("library");
    let crashed = temp.path().join("crashed");
    let app_data = temp.path().join("app-data");
    drop(ComicRdCore::open(&crashed).expect("create database"));
    // Rows that only made it to the write-ahead log, as after a crash.
    let conn = rusqlite::Connection::open(crashed.join("comicrd.db")).expect("open database");
    conn.execute_batch("PRAGMA wal_autocheckpoint = 0; PRAGMA user_version = 0;")
        .expect("pragmas");
    conn.execute(
        "INSERT INTO favorites (comic_source_path, created_at) VALUES (?1, 1)",
        [text(&library.join("Comic A"))],
    )
    .expect("favorite");
    conn.execute(
        "INSERT INTO libraries (path, created_at, updated_at) VALUES (?1, 1, 1)",
        [text(&library)],
    )
    .expect("library");
    fs::create_dir_all(&app_data).expect("app data");
    for name in ["comicrd.db", "comicrd.db-wal"] {
        fs::copy(crashed.join(name), app_data.join(name)).expect("copy");
    }
    drop(conn);

    let core = ComicRdCore::open(&app_data).expect("open core");
    assert!(core.key_migration_for_test().is_some());
    let copy = app_data.join("comicrd.db.before-keys");
    assert_eq!(
        stored_paths(&copy),
        [format!("favorite {}", text(&library.join("Comic A")))]
    );
    assert_eq!(
        stored_paths(&app_data.join("comicrd.db")),
        ["favorite Comic A"]
    );
}

#[test]
fn a_failed_change_to_keys_leaves_the_old_database_alone() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let db = app_data.join("comicrd.db");
    let library = temp.path().join("library");
    let core = ComicRdCore::open(&app_data).expect("open core");
    used_library(&core, &library);
    drop(core);
    turn_back_to_paths(&db, &library);
    let absolute = stored_paths(&db);
    let trigger = |sql: &str| {
        rusqlite::Connection::open(&db)
            .and_then(|conn| conn.execute_batch(sql))
            .expect("trigger");
    };
    trigger(
        "CREATE TRIGGER refuse BEFORE UPDATE ON comic_meta
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    );

    assert!(ComicRdCore::open(&app_data).is_err());
    assert_eq!(stored_paths(&db), absolute);

    trigger("DROP TRIGGER refuse;");
    let core = ComicRdCore::open(&app_data).expect("open core");
    assert_used(&core, &library);
}

#[test]
fn nothing_is_stored_or_shown_for_a_comic_outside_the_library() {
    let temp = tempdir().expect("tempdir");
    let library = temp.path().join("library");
    // Its name starts with the library's: not the same folder.
    let outside = temp.path().join("library2").join("Comic A");
    let chapter = outside.join("Chapter 1");
    write_chapter(&chapter, 10);
    let core = ComicRdCore::open(temp.path().join("app-data")).expect("open core");

    let check = |core: &ComicRdCore| {
        let comic = text(&outside);
        let chapters = core.list_comic_chapters_raw(&comic).expect("chapters");
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].source_path, text(&chapter));
        assert_eq!(chapters[0].last_page, 0);
        assert!(
            core.open_chapter_for_reading(OpenChapterPayload {
                comic_source_path: comic.clone(),
                chapter_source_path: text(&chapter),
            })
            .is_err()
        );
        assert!(
            core.set_chapters_read(&comic, &[text(&chapter)], true)
                .is_err()
        );
        assert!(core.add_favorite(&comic).is_err());
        assert!(core.add_bookmark(&text(&chapter), &comic).is_err());
        core.remove_favorite(&comic).expect("remove favorite");
        core.remove_bookmark(&text(&chapter)).expect("remove mark");
        core.reset_comic_progress(&comic).expect("reset");
        assert!(!core.is_favorited(&comic).expect("is favorite"));
        assert!(core.list_bookmarks(&comic).expect("bookmarks").is_empty());
        assert!(core.get_comic_info(&comic).expect("info").is_none());
        assert!(!core.refresh_comic_info(&comic).expect("refresh"));
    };
    // Without a library, then with another one.
    check(&core);
    assert!(core.list_favorites().expect("favorites").is_empty());
    assert!(core.list_reading_history().expect("history").is_empty());
    assert!(core.get_chapter_pages(1).is_err());
    assert!(core.get_chapter_context(1).is_err());

    used_library(&core, &library);
    let stored = stored_paths(&temp.path().join("app-data").join("comicrd.db"));
    check(&core);
    assert_used(&core, &library);
    assert_eq!(
        stored_paths(&temp.path().join("app-data").join("comicrd.db")),
        stored
    );
}

#[test]
fn lists_agree_on_paths_however_the_library_folder_is_written() {
    let temp = tempdir().expect("tempdir");
    let library = temp.path().join("library");
    let mut names = vec!["Comic A", "Comic B"];
    if cfg!(unix) {
        names.push("AC\\DC");
    }
    for name in &names {
        write_chapter(&library.join(name).join("Chapter 1"), 10);
    }
    let core = ComicRdCore::open(temp.path().join("app-data")).expect("open core");
    let separator = std::path::MAIN_SEPARATOR;
    for end in [
        String::new(),
        separator.to_string(),
        format!("{separator}{separator}"),
    ] {
        core.set_setting(
            "library_source_input",
            &serde_json::to_string(&format!("{}{end}", text(&library))).unwrap(),
        )
        .expect("set library source");
        let comics = listed(&core);
        assert_eq!(comics.len(), names.len());
        for comic in &comics {
            let chapter = core.list_comic_chapters_raw(comic).expect("chapters")[0].clone();
            let id = open_chapter(&core, Path::new(comic), Path::new(&chapter.source_path));
            read_to(&core, id, 1);
            core.add_favorite(comic).expect("favorite");
            core.add_bookmark(&chapter.source_path, comic)
                .expect("bookmark");
            assert_eq!(
                core.list_bookmarks(comic).expect("bookmarks"),
                [chapter.source_path]
            );
        }
        let sorted = |mut paths: Vec<String>| {
            paths.sort();
            paths
        };
        let expected = sorted(comics);
        assert_eq!(
            sorted(
                core.list_reading_history()
                    .expect("history")
                    .into_iter()
                    .map(|entry| entry.comic_source_path)
                    .collect()
            ),
            expected
        );
        assert_eq!(
            sorted(
                core.list_favorites()
                    .expect("favorites")
                    .into_iter()
                    .map(|favorite| favorite.comic_source_path)
                    .collect()
            ),
            expected
        );
        assert_eq!(
            sorted(
                core.list_reading_history()
                    .expect("history")
                    .into_iter()
                    .map(|entry| entry.comic_source_path)
                    .collect()
            ),
            expected
        );
    }
}

#[test]
fn a_scan_takes_a_comic_two_folders_have_from_the_library_in_use() {
    let temp = tempdir().expect("tempdir");
    let (old, new) = (temp.path().join("old"), temp.path().join("new"));
    // The copy left behind has a chapter the library in use does not.
    for chapter in ["Chapter 1", "Chapter 2"] {
        write_chapter(&old.join("Comic A").join(chapter), 10);
    }
    write_chapter(&new.join("Comic A").join("Chapter 1"), 20);
    write_chapter(&old.join("Only There").join("Chapter 1"), 10);
    let core = ComicRdCore::open(temp.path().join("app-data")).expect("open core");
    select_library(&core, &new);
    core.add_library(&text(&new)).expect("add new");
    // Used last, which alone would put it first.
    core.add_library(&text(&old)).expect("add old");
    core.add_library(&format!("{}{}", text(&new), std::path::MAIN_SEPARATOR))
        .expect("add new again, written another way");

    let summary = core.scan_libraries().expect("scan");
    assert_eq!((summary.comics, summary.chapters), (2, 2));
    let listing = core
        .list_library_comics_raw(SortBy::Name, SortDir::Asc)
        .expect("listing");
    assert_eq!(listing.len(), 1);
    assert_eq!(listing[0].chapter_count, 1);
    assert_eq!(listing[0].size_bytes, 20);
}
