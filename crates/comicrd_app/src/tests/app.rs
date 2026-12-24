//! The whole window, driven the way a user does: clicks and keys, with the
//! real core underneath.

use std::sync::Arc;

use comicrd_core::ComicRdCore;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, ElementId, Entity, ScrollDelta, SharedString,
    TestAppContext, WindowBounds, WindowOptions, point, px, size, test::TestWindowExt as _,
};

use super::support::{Library, start, stored, wait};
use crate::{
    features::reader,
    nav::Route,
    page,
    prefs::{Appearance, LibraryTab},
    services::ServicesExt as _,
    shell::{self, Shell},
};

struct App {
    window: AnyWindowHandle,
    shell: Entity<Shell>,
    core: Arc<ComicRdCore>,
}

fn open(library: &Library, cx: &mut TestAppContext) -> App {
    let core = library.core();
    open_with(core, cx)
}

fn open_with(core: Arc<ComicRdCore>, cx: &mut TestAppContext) -> App {
    open_sized(core, (1280., 800.), cx)
}

fn open_sized(core: Arc<ComicRdCore>, (width, height): (f32, f32), cx: &mut TestAppContext) -> App {
    cx.update(|cx| {
        gpui_kit::init(cx);
        comicrd_ui::init(cx);
        page::bind_keys(cx);
        reader::bind_keys(cx);
        shell::bind_keys(cx);
    });
    start(&core, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width), px(height)),
        })),
        ..Default::default()
    };
    let opening = cx.update(|cx| {
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Shell::new(None, true, window, cx))
        })
    });
    cx.run_until_parked();
    let (window, shell) = cx
        .foreground_executor()
        .block_test(opening)
        .expect("a window");
    let app = App {
        window,
        shell,
        core,
    };
    app.settle(cx);
    app
}

impl App {
    /// Lets loading and animations finish, frame by frame.
    fn settle(&self, cx: &mut TestAppContext) {
        for _ in 0..12 {
            wait(50, cx);
            self.window
                .update(cx, |_, window, cx| {
                    window.simulate_next_frame(cx);
                    window.render_frame(cx);
                })
                .expect("the window");
        }
        cx.run_until_parked();
    }

    fn click(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) {
        self.window
            .update(cx, |_, window, cx| window.click(id, cx))
            .expect("the window");
        self.settle(cx);
    }

    fn press(&self, key: &str, cx: &mut TestAppContext) {
        self.window
            .update(cx, |_, window, cx| window.press(key, cx))
            .expect("the window");
        self.settle(cx);
    }

    fn shows(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
        self.window
            .update(cx, |_, window, _| window.try_find(id).is_some())
            .expect("the window")
    }

    fn route(&self, cx: &TestAppContext) -> Route {
        cx.read(|cx| cx.services().nav.read(cx).route().clone())
    }
}

fn comic_id(path: &str) -> SharedString {
    format!("comic:{path}").into()
}

fn chapter_row(comic: &str, chapter: &str) -> SharedString {
    let path = std::path::Path::new(comic).join(chapter);
    format!("chapter:{}", path.to_string_lossy()).into()
}

/// One comic of three chapters, pages tall enough to scroll through.
fn library() -> (Library, String) {
    let library = Library::new();
    let comic = library.comic_of(
        "Paper Ocean",
        &[("Chapter 1", 6), ("Chapter 2", 6), ("Chapter 3", 6)],
        (80, 120),
    );
    (library, comic)
}

#[gpui_kit::test]
fn the_sidebar_leads_to_every_page(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    assert!(app.shows(comic_id(&comic), cx));
    app.click("nav-history", cx);
    assert_eq!(cx.read(|cx| cx.prefs().library_tab), LibraryTab::History);
    assert!(!app.shows(comic_id(&comic), cx));
    app.click("nav-settings", cx);
    assert_eq!(app.route(cx), Route::Settings);
    app.click("nav-library", cx);
    assert!(app.shows(comic_id(&comic), cx));
    // Folded, every page is still one click away.
    app.click("sidebar-fold", cx);
    app.click("nav-favorites", cx);
    assert_eq!(cx.read(|cx| cx.prefs().library_tab), LibraryTab::Favorites);
    app.click("sidebar-unfold", cx);
    assert!(app.shows("sidebar-fold", cx));
}

#[gpui_kit::test]
fn a_comic_opens_from_its_card_and_escape_leads_back(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    app.click(comic_id(&comic), cx);
    assert_eq!(app.route(cx), Route::Comic(comic.clone()));
    assert!(app.shows(chapter_row(&comic, "Chapter 2"), cx));
    app.press("escape", cx);
    assert_eq!(app.route(cx), Route::Library);
}

/// The grid shows one line of a title. The whole of it is under the card while
/// the pointer rests there, and only when something was cut off.
#[gpui_kit::test]
fn a_title_that_is_cut_off_is_shown_under_its_card(cx: &mut TestAppContext) {
    const LONG: &str = "The Coffee Knight and the Shop That Never Closes at the End of the Road";
    let library = Library::new();
    let short = library.comic("Tea", &[("Chapter 1", 1)]);
    let long = library.comic(LONG, &[("Chapter 1", 1)]);
    let app = open(&library, cx);
    for (comic, whole) in [(short, None), (long, Some(LONG))] {
        let id = comic_id(&comic);
        app.window
            .update(cx, |_, window, cx| window.hover(id.clone(), cx))
            .unwrap();
        app.settle(cx);
        app.window
            .update(cx, |_, window, _| {
                let tooltip = window.try_find("tooltip");
                assert_eq!(tooltip.as_ref().and_then(|found| found.label()), whole);
                if let Some(tooltip) = tooltip {
                    assert!(tooltip.bounds().top() >= window.find(id).bounds().bottom());
                }
            })
            .unwrap();
    }
}

/// From the library into a chapter, on into the next one, and out with
/// Escape: what counts is what is stored then, and what the pages say.
#[gpui_kit::test]
fn reading_from_the_library_and_back(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    cx.update(|cx| cx.update_prefs(|prefs| prefs.unlimited_scroll = true));
    app.click(comic_id(&comic), cx);
    app.click("start", cx);
    assert!(matches!(app.route(cx), Route::Reader(_)));
    for _ in 0..60 {
        app.press("pagedown", cx);
        if stored(&app.core, &comic, "Chapter 2").progress_updated_at > 0 {
            break;
        }
    }
    app.press("escape", cx);
    assert_eq!(app.route(cx), Route::Comic(comic.clone()));
    assert!(stored(&app.core, &comic, "Chapter 1").is_read);
    let second = stored(&app.core, &comic, "Chapter 2");
    assert!(!second.is_read && second.progress_updated_at > 0);
    // "Continue" goes on in the second chapter.
    app.click("continue", cx);
    let title = app.shell.read_with(cx, |shell, cx| {
        let reader = shell.reader().expect("the reader").read(cx);
        let session = reader.session().read(cx);
        session.current().map(|chapter| chapter.title.clone())
    });
    assert_eq!(title.as_deref(), Some("Chapter 2"));
    app.press("escape", cx);
    app.press("escape", cx);
    // Back in the library, the shelf offers it.
    assert!(app.shows("play", cx));
}

#[gpui_kit::test]
fn marking_a_page_marks_its_chapter_too(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    app.click(comic_id(&comic), cx);
    app.click("start", cx);
    app.click("mark", cx);
    app.click("mark-page", cx);
    let chapter = std::path::Path::new(&comic).join("Chapter 1");
    let chapter = chapter.to_string_lossy().into_owned();
    assert_eq!(app.core.list_bookmarks(&comic).unwrap(), [chapter]);
    // Taking the page's mark off leaves the chapter's.
    app.click("mark-page", cx);
    assert_eq!(app.core.list_bookmarks(&comic).unwrap().len(), 1);
    app.click("mark-favorite", cx);
    assert!(app.core.is_favorited(&comic).unwrap());
    // Escape closes the panel first, then the reader: the keys go on working
    // though the button that had the focus is gone.
    app.press("escape", cx);
    assert!(matches!(app.route(cx), Route::Reader(_)));
    app.press("escape", cx);
    assert_eq!(app.route(cx), Route::Comic(comic));
}

#[gpui_kit::test]
fn the_page_bar_jumps_and_the_arrows_change_chapters(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    app.click(comic_id(&comic), cx);
    app.click("start", cx);
    let at = |cx: &TestAppContext| {
        app.shell.read_with(cx, |shell, cx| {
            let reader = shell.reader().expect("the reader").read(cx);
            let session = reader.session().read(cx);
            let title = session.current().map(|chapter| chapter.title.clone());
            (title.unwrap(), session.position().unwrap().page)
        })
    };
    app.click("page-track", cx);
    assert_eq!(at(cx), ("Chapter 1".to_string(), 3));
    app.press("0", cx);
    assert_eq!(at(cx).1, 0);
    app.press("right", cx);
    assert_eq!(at(cx).0, "Chapter 2");
    app.press("left", cx);
    assert_eq!(at(cx).0, "Chapter 1");
}

#[gpui_kit::test]
fn chapters_are_ticked_and_marked_together(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    app.click(comic_id(&comic), cx);
    app.click("select", cx);
    app.click(chapter_row(&comic, "Chapter 1"), cx);
    app.click(chapter_row(&comic, "Chapter 3"), cx);
    app.click("mark-read", cx);
    assert!(stored(&app.core, &comic, "Chapter 1").is_read);
    assert!(!stored(&app.core, &comic, "Chapter 2").is_read);
    assert!(stored(&app.core, &comic, "Chapter 3").is_read);
    assert!(app.shows("select", cx));
}

#[gpui_kit::test]
fn theme_and_language_have_keys_and_are_stored(cx: &mut TestAppContext) {
    let (library, _) = library();
    let app = open(&library, cx);
    let dark = cx.read(comicrd_ui::is_dark);
    app.press("ctrl-t", cx);
    assert_ne!(cx.read(comicrd_ui::is_dark), dark);
    let expected = if dark { r#""light""# } else { r#""dark""# };
    let theme = app.core.get_setting("app_theme").unwrap();
    assert_eq!(theme.as_deref(), Some(expected));
    assert_ne!(cx.read(|cx| cx.prefs().appearance), Appearance::System);
    app.press("ctrl-l", cx);
    let locale = app.core.get_setting("app_locale").unwrap();
    assert_eq!(locale.as_deref(), Some(r#""id""#));
}

#[gpui_kit::test]
fn a_new_user_is_welcomed(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let core = library.core();
    core.set_setting("library_source_input", r#""""#).unwrap();
    let app = open_with(core, cx);
    assert!(app.shows("pick-folder", cx));
    app.click("have-backup", cx);
    assert_eq!(app.route(cx), Route::Settings);
    let folder = library.folder().to_string_lossy().into_owned();
    cx.update(|cx| cx.set_library_folder(folder).detach());
    app.settle(cx);
    app.click("nav-library", cx);
    assert!(app.shows(comic_id(&comic), cx));
}

#[gpui_kit::test]
fn settings_are_stored_as_they_are_changed(cx: &mut TestAppContext) {
    let (library, _) = library();
    let app = open(&library, cx);
    app.click("nav-settings", cx);
    app.click("unlimited-scroll", cx);
    let stored = app.core.get_setting("unlimited_scroll").unwrap();
    assert_eq!(stored.as_deref(), Some("true"));
}

/// Next to the sections is a list of them that shows which one is on screen,
/// also after a pick too close to the end to be scrolled to the top.
#[gpui_kit::test]
fn the_settings_navigation_follows_the_page(cx: &mut TestAppContext) {
    let (library, _) = library();
    let app = open_sized(library.core(), (1440., 700.), cx);
    app.click("nav-settings", cx);
    let text = cx.read(|cx| cx.strings());
    let sections = [
        text.library_section,
        text.reader_section,
        text.appearance_section,
        text.data_section,
        text.update_about_section,
    ];
    let shown = |cx: &mut TestAppContext| {
        let on = |window: &gpui_kit::Window, name: &'static str| {
            window.find(name).checked().expect("a section's state")
        };
        app.window
            .update(cx, |_, window, _| sections.map(|name| on(window, name)))
            .unwrap()
    };
    let only = |at: usize| std::array::from_fn(|ix| ix == at);
    assert_eq!(shown(cx), only(0));
    for at in [4, 3, 1] {
        app.click(sections[at], cx);
        assert_eq!(shown(cx), only(at));
    }
    for (step, at) in [(-5000., 4), (5000., 0)] {
        app.window
            .update(cx, |_, window, cx| {
                let delta = ScrollDelta::Pixels(point(px(0.), px(step)));
                window.scroll("settings-list", delta, cx);
            })
            .unwrap();
        app.settle(cx);
        assert_eq!(shown(cx), only(at));
    }
}

/// The list keeps its place while a comic is looked at.
#[gpui_kit::test]
fn the_library_stays_where_it_was_scrolled_to(cx: &mut TestAppContext) {
    let library = Library::new();
    for number in 0..60 {
        library.comic(&format!("Comic {number:02}"), &[("Chapter 1", 1)]);
    }
    let app = open(&library, cx);
    let first = comic_id(&library.folder().join("Comic 00").to_string_lossy());
    assert!(app.shows(first.clone(), cx));
    for _ in 0..4 {
        app.press("down", cx);
    }
    assert!(!app.shows(first.clone(), cx));
    let shown = app
        .window
        .update(cx, |_, window, _| {
            (0..60)
                .map(|number| library.folder().join(format!("Comic {number:02}")))
                .find(|path| window.try_find(comic_id(&path.to_string_lossy())).is_some())
        })
        .unwrap()
        .expect("a comic on screen");
    let shown = comic_id(&shown.to_string_lossy());
    cx.update(|cx| {
        use crate::nav::Navigate as _;
        cx.go(Route::Settings);
    });
    app.settle(cx);
    app.click("nav-library", cx);
    assert!(app.shows(shown, cx) && !app.shows(first, cx));
}
