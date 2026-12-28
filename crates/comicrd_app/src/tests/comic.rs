//! The comic page's state over a real library.

use gpui_kit::{Entity, TestAppContext};

use super::support::{Library, chapter_id, stored};
use crate::{
    features::{
        comic::{model::ChapterTab, store::ComicStore},
        library::store::LibraryStore,
    },
    nav::Route,
    prefs::ChapterSort,
    services::{ServicesExt as _, model::SortDir},
};

fn library() -> (Library, String) {
    let library = Library::new();
    let comic = library.comic(
        "Paper Ocean",
        &[
            ("Chapter 10", 2),
            ("Chapter 1", 3),
            ("Chapter 2", 2),
            ("Epilogue", 1),
        ],
    );
    (library, comic)
}

fn store(comic: &str, cx: &mut TestAppContext) -> Entity<ComicStore> {
    let store = cx.update(|cx| ComicStore::new(comic.to_string(), cx));
    store.update(cx, |store, cx| store.enter(cx));
    cx.run_until_parked();
    store
}

fn titles(store: &Entity<ComicStore>, cx: &TestAppContext) -> Vec<String> {
    store.read_with(cx, |store, _| {
        store.shown().map(|chapter| chapter.title.clone()).collect()
    })
}

fn path_of(store: &Entity<ComicStore>, title: &str, cx: &TestAppContext) -> String {
    store.read_with(cx, |store, _| {
        store
            .shown()
            .find(|chapter| chapter.title == title)
            .expect("the chapter")
            .source_path
            .clone()
    })
}

#[gpui_kit::test]
fn chapters_come_in_reading_order(cx: &mut TestAppContext) {
    let (library, comic) = library();
    library.open(cx);
    let store = store(&comic, cx);
    assert_eq!(
        titles(&store, cx),
        ["Chapter 1", "Chapter 2", "Chapter 10", "Epilogue"]
    );
    store.update(cx, |store, cx| {
        store.set_sort((ChapterSort::Number, SortDir::Desc), cx);
    });
    assert_eq!(titles(&store, cx)[0], "Epilogue");
    // The next comic opened starts out sorted the same way.
    let other = cx.update(|cx| ComicStore::new("/elsewhere".to_string(), cx));
    other.read_with(cx, |store, _| {
        assert_eq!(store.sort(), (ChapterSort::Number, SortDir::Desc));
    });
}

#[gpui_kit::test]
fn marking_is_stored_and_never_moves_continue(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let core = library.open(cx);
    let store = store(&comic, cx);
    let tenth = path_of(&store, "Chapter 10", cx);
    store.update(cx, |store, cx| store.mark_previous_read(&tenth, cx));
    cx.run_until_parked();
    assert!(stored(&core, &comic, "Chapter 1").is_read);
    assert!(stored(&core, &comic, "Chapter 2").is_read);
    assert!(!stored(&core, &comic, "Chapter 10").is_read);
    cx.update(|cx| {
        let store = store.read(cx);
        assert_eq!(store.stats().read, 2);
        // Nothing was opened yet, so reading starts at the first unread one.
        assert_eq!(store.resume(cx).unwrap().title, "Chapter 10");
        assert!(store.history().is_none());
    });
}

/// Loose pages go by the comic's own path: deleting them would take the comic.
#[gpui_kit::test]
fn loose_pages_are_not_among_what_can_be_deleted(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let page = std::path::Path::new(&comic).join("Epilogue/001.png");
    std::fs::copy(page, std::path::Path::new(&comic).join("001.png")).expect("a loose page");
    library.open(cx);
    let store = store(&comic, cx);
    store.update(cx, |store, cx| {
        store.start_selecting(cx);
        store.select_all(cx);
        assert_eq!(store.selection().unwrap().len(), 5);
        assert_eq!(store.deletable_selected().count(), 4);
    });
}

#[gpui_kit::test]
fn a_selection_is_marked_together_and_ends(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let core = library.open(cx);
    let store = store(&comic, cx);
    let (first, last) = (
        path_of(&store, "Chapter 1", cx),
        path_of(&store, "Epilogue", cx),
    );
    store.update(cx, |store, cx| {
        store.start_selecting(cx);
        store.toggle_selected(&first, cx);
        store.toggle_selected(&last, cx);
        store.toggle_selected(&first, cx);
        store.mark_selected(true, cx);
    });
    cx.run_until_parked();
    assert!(!stored(&core, &comic, "Chapter 1").is_read);
    assert!(stored(&core, &comic, "Epilogue").is_read);
    store.read_with(cx, |store, _| assert!(store.selection().is_none()));
}

#[gpui_kit::test]
fn bookmarks_and_the_favourite_mark_are_kept(cx: &mut TestAppContext) {
    let (library, comic) = library();
    library.open(cx);
    let store = store(&comic, cx);
    let second = path_of(&store, "Chapter 2", cx);
    store.update(cx, |store, cx| {
        store.toggle_bookmark(second.clone(), cx);
        store.toggle_favorite(cx);
        store.set_tab(ChapterTab::Bookmarks, cx);
    });
    cx.run_until_parked();
    assert_eq!(titles(&store, cx), ["Chapter 2"]);
    // A page opened anew reads what was stored.
    let again = self::store(&comic, cx);
    again.read_with(cx, |store, _| {
        assert!(store.is_favorite() && store.is_bookmarked(&second));
        assert_eq!(store.bookmark_count(), 1);
    });
}

#[gpui_kit::test]
fn opening_a_chapter_goes_to_the_reader(cx: &mut TestAppContext) {
    let (library, comic) = library();
    library.open(cx);
    let store = store(&comic, cx);
    store.update(cx, |store, cx| store.start_from_beginning(cx));
    cx.run_until_parked();
    cx.update(|cx| {
        let nav = cx.services().nav.read(cx);
        assert!(matches!(nav.route(), Route::Reader(_)));
    });
}

#[gpui_kit::test]
fn changes_off_screen_load_on_the_next_visit(cx: &mut TestAppContext) {
    let (library, comic) = library();
    library.open(cx);
    let store = store(&comic, cx);
    store.update(cx, |store, cx| store.leave(cx));
    let first = path_of(&store, "Chapter 1", cx);
    cx.update(|cx| {
        cx.backend()
            .set_chapters_read(comic.clone(), vec![first], true, cx)
            .detach();
    });
    cx.run_until_parked();
    store.read_with(cx, |store, _| assert_eq!(store.stats().read, 0));
    store.update(cx, |store, cx| store.enter(cx));
    cx.run_until_parked();
    store.read_with(cx, |store, _| assert_eq!(store.stats().read, 1));
}

/// Somebody renames a comic's folder: its page shows the progress and marks
/// at once, and History and Favourites, loaded before that, lead to it.
#[gpui_kit::test]
fn a_renamed_comic_has_its_progress_when_its_page_opens(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let core = library.core();
    core.save_progress(comicrd_core::SaveProgressPayload {
        chapter_id: chapter_id(&core, &comic, "Chapter 2"),
        last_page: 2,
        total_pages: 2,
        is_read: true,
    })
    .unwrap();
    core.add_favorite(&comic).unwrap();
    let renamed = library.folder().join("Paper Ocean (2026)");
    std::fs::rename(&comic, &renamed).unwrap();
    let renamed = super::support::text(&renamed);

    super::support::start(&core, cx);
    let shelf = cx.update(LibraryStore::new);
    cx.run_until_parked();
    shelf.read_with(cx, |shelf, _| {
        assert_eq!(shelf.shown_history()[0].comic_source_path, comic);
    });
    let store = store(&renamed, cx);
    store.read_with(cx, |store, cx| {
        assert_eq!(store.stats().read, 1);
        assert_eq!(store.resume(cx).unwrap().title, "Chapter 2");
        assert_eq!(store.history().unwrap().comic_source_path, renamed);
        assert!(store.is_favorite());
    });
    shelf.read_with(cx, |shelf, cx| {
        let history = shelf.shown_history();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].comic_source_path, renamed);
        assert_eq!(shelf.shown_favorites(cx)[0].comic_source_path, renamed);
    });
}
