//! The library page's state over a real library.

use std::{cell::RefCell, rc::Rc};

use comicrd_core::SaveProgressPayload;
use gpui_kit::{Entity, TestAppContext};

use super::support::{self, Library, chapter_id};
use crate::{
    features::library::store::LibraryStore,
    prefs::{LibraryFilter, LibraryTab},
    services::{
        ServicesExt as _,
        events::AppEvent,
        model::{SortBy, SortDir},
    },
};

fn shelf() -> Library {
    let library = Library::new();
    library.comic("Paper Ocean", &[("Chapter 1", 2), ("Chapter 2", 2)]);
    library.comic("City Beneath the Rain", &[("Chapter 1", 3)]);
    library.comic("Twilight Keeper", &[("Chapter 1", 1)]);
    library
}

fn store(cx: &mut TestAppContext) -> Entity<LibraryStore> {
    let store = cx.update(LibraryStore::new);
    cx.run_until_parked();
    store
}

fn titles(store: &Entity<LibraryStore>, cx: &TestAppContext) -> Vec<String> {
    store.read_with(cx, |store, _| {
        let comics = store.comics().value().expect("a listing");
        store
            .shown()
            .iter()
            .filter_map(|&at| comics.get(at))
            .map(|comic| comic.title.clone())
            .collect()
    })
}

#[gpui_kit::test]
fn lists_the_folder_and_searches_it_at_once(cx: &mut TestAppContext) {
    let library = shelf();
    library.open(cx);
    let store = store(cx);
    assert_eq!(
        titles(&store, cx),
        ["City Beneath the Rain", "Paper Ocean", "Twilight Keeper"]
    );
    store.update(cx, |store, cx| {
        store.set_search(LibraryTab::Library, "ocean".to_string(), cx);
    });
    assert_eq!(titles(&store, cx), ["Paper Ocean"]);
}

#[gpui_kit::test]
fn sorting_is_stored_and_lists_again(cx: &mut TestAppContext) {
    let library = shelf();
    let core = library.open(cx);
    let store = store(cx);
    cx.update(|cx| cx.update_prefs(|prefs| prefs.library_sort = (SortBy::Name, SortDir::Desc)));
    cx.run_until_parked();
    assert_eq!(
        titles(&store, cx),
        ["Twilight Keeper", "Paper Ocean", "City Beneath the Rain"]
    );
    assert_eq!(
        core.get_setting("library_sort_dir").unwrap().as_deref(),
        Some(r#""desc""#)
    );

    // How large a folder is only a scan or a visit finds out.
    core.add_library(&support::text(&library.folder())).unwrap();
    core.scan_libraries().unwrap();
    cx.update(|cx| cx.update_prefs(|prefs| prefs.library_sort = (SortBy::Size, SortDir::Desc)));
    cx.run_until_parked();
    assert_eq!(
        titles(&store, cx),
        ["Paper Ocean", "City Beneath the Rain", "Twilight Keeper"]
    );
    assert_eq!(
        core.get_setting("library_sort_by").unwrap().as_deref(),
        Some(r#""size""#)
    );
}

#[gpui_kit::test]
fn progress_made_in_the_reader_shows_up_after_it_closes(cx: &mut TestAppContext) {
    let library = shelf();
    let core = library.open(cx);
    let store = store(cx);
    let comic = library.folder().join("City Beneath the Rain");
    let comic = comic.to_string_lossy().into_owned();
    let id = chapter_id(&core, &comic, "Chapter 1");

    store.update(cx, |store, cx| store.set_paused(true, cx));
    cx.update(|cx| {
        cx.backend()
            .save_progress(
                comic.clone(),
                SaveProgressPayload {
                    chapter_id: id,
                    last_page: 1,
                    total_pages: 3,
                    is_read: false,
                },
                cx,
            )
            .detach();
    });
    cx.run_until_parked();
    let reading = |store: &LibraryStore| store.comics().value().unwrap().counts.reading;
    store.read_with(cx, |store, _| assert_eq!(reading(store), 0));

    store.update(cx, |store, cx| store.set_paused(false, cx));
    cx.run_until_parked();
    store.read_with(cx, |store, _| {
        assert_eq!(reading(store), 1);
        let shelf: Vec<_> = store.unfinished().map(|entry| &entry.comic_title).collect();
        assert_eq!(shelf, ["City Beneath the Rain"]);
    });
    cx.update(|cx| cx.update_prefs(|prefs| prefs.library_filter = LibraryFilter::Reading));
    cx.run_until_parked();
    assert_eq!(titles(&store, cx), ["City Beneath the Rain"]);
}

#[gpui_kit::test]
fn a_change_on_disk_lists_again(cx: &mut TestAppContext) {
    let library = shelf();
    let core = library.open(cx);
    let store = store(cx);
    library.comic("A New One", &[("Chapter 1", 1)]);
    // What the watcher does, without waiting for the file system.
    core.purge_caches();
    cx.update(|cx| {
        let events = cx.services().events.clone();
        events.emit(
            AppEvent::LibraryChanged {
                listing: true,
                comics: Vec::new(),
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(titles(&store, cx).len(), 4);
}

/// The listing of the last time is there first, and the disk has the last word.
#[gpui_kit::test]
fn the_last_listing_is_shown_until_the_disk_answers(cx: &mut TestAppContext) {
    let library = shelf();
    let core = library.core();
    core.list_library_comics_raw(SortBy::Name, SortDir::Asc)
        .expect("the listing of the last time");
    core.purge_caches();
    std::fs::remove_dir_all(library.folder().join("Paper Ocean")).expect("a comic goes");
    library.comic("A New One", &[("Chapter 1", 1)]);
    support::start(&core, cx);

    let store = cx.update(LibraryStore::new);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let _watching = cx.update(|cx| {
        let seen = Rc::clone(&seen);
        cx.observe(&store, move |store, cx| {
            let store = store.read(cx);
            let titles: Vec<_> = store
                .shown()
                .iter()
                .filter_map(|&at| store.comics().value()?.get(at))
                .map(|comic| comic.title.clone())
                .collect();
            let mut seen = seen.borrow_mut();
            if !titles.is_empty() && seen.last() != Some(&titles) {
                seen.push(titles);
            }
        })
    });
    cx.run_until_parked();
    let now = ["A New One", "City Beneath the Rain", "Twilight Keeper"];
    assert_eq!(titles(&store, cx), now);
    let seen = seen.borrow();
    assert_eq!(seen.last().expect("a listing"), &now);
    assert_eq!(
        seen.first().expect("a listing"),
        &["City Beneath the Rain", "Paper Ocean", "Twilight Keeper"]
    );
}

#[gpui_kit::test]
fn favourites_follow_wherever_they_are_changed(cx: &mut TestAppContext) {
    let library = shelf();
    library.open(cx);
    let store = store(cx);
    let comic = library.folder().join("Paper Ocean");
    let comic = comic.to_string_lossy().into_owned();
    cx.update(|cx| cx.backend().set_favorite(comic.clone(), true, cx).detach());
    cx.run_until_parked();
    cx.update(|cx| {
        let store = store.read(cx);
        assert!(store.favorite_paths().contains(&comic));
        assert_eq!(store.shown_favorites(cx).len(), 1);
    });
}

#[gpui_kit::test]
fn without_a_folder_there_is_nothing_but_the_welcome(cx: &mut TestAppContext) {
    let library = shelf();
    library.open(cx);
    let store = store(cx);
    cx.update(|cx| cx.set_library_folder(String::new()).detach());
    cx.run_until_parked();
    store.read_with(cx, |store, _| {
        assert!(store.is_unconfigured());
        assert_eq!(store.comics().value().unwrap().counts.all, 0);
    });
    // And back: the folder is trimmed, stored and listed.
    let folder = format!("  {}  ", library.folder().to_string_lossy());
    cx.update(|cx| cx.set_library_folder(folder).detach());
    cx.run_until_parked();
    assert_eq!(titles(&store, cx).len(), 3);
    cx.update(|cx| {
        assert_eq!(
            cx.prefs().library_folder,
            library.folder().to_string_lossy()
        );
    });
}
