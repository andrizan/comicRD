//! The whole window, driven the way a user does: clicks and keys, with the
//! real core underneath.

use std::{path::Path, sync::Arc};

use comicrd_core::ComicRdCore;
use comicrd_ui::Style;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, ElementId, Entity, InputEvent as _, Keystroke,
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, NavigationDirection,
    Pixels, Point, ScrollDelta, ScrollEvent, SharedString, TestAppContext, WindowBounds,
    WindowOptions, point, px, size, test::TestWindowExt as _,
};

use super::{
    support::{Library, start, stored, wait},
    update,
};
use crate::{
    features::reader,
    nav::Route,
    page,
    platform::window_state::{self, WindowState},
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

    /// The menu of the comic's page; each chapter has one of its own.
    fn open_comic_menu(&self, cx: &mut TestAppContext) {
        self.window
            .update(cx, |_, window, cx| {
                window.within("comic-menu").click("more", cx);
            })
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

    /// The middle of something on screen.
    fn place(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Point<Pixels> {
        self.window
            .update(cx, |_, window, _| window.find(id).bounds().center())
            .expect("the window")
    }

    fn point_at(&self, position: Point<Pixels>, cx: &mut TestAppContext) {
        let event = MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: Modifiers::default(),
        };
        self.window
            .update(cx, |_, window, cx| {
                window.dispatch_event(event.to_platform_input(), cx);
            })
            .expect("the window");
        self.settle(cx);
    }

    /// Presses a button on the side of the mouse, over the middle of the page.
    fn press_side(&self, direction: NavigationDirection, cx: &mut TestAppContext) {
        let position = point(px(640.), px(400.));
        self.point_at(position, cx);
        let button = MouseButton::Navigate(direction);
        let down = MouseDownEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        };
        let up = MouseUpEvent {
            button,
            position,
            click_count: 1,
            ..Default::default()
        };
        self.window
            .update(cx, |_, window, cx| {
                window.dispatch_event(down.to_platform_input(), cx);
                window.dispatch_event(up.to_platform_input(), cx);
            })
            .expect("the window");
        self.settle(cx);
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

/// Presses the last entry of the menu that is open: moving to the trash.
fn choose_trash(app: &App, cx: &mut TestAppContext) {
    app.window
        .update(cx, |_, window, cx| {
            let label = cx.strings().move_to_trash;
            let menu = window.within("menu");
            let entry = (0..12_usize)
                .find(|&at| {
                    menu.try_find(at)
                        .is_some_and(|it| it.label() == Some(label))
                })
                .expect("an entry for the trash");
            window.within("menu").click(entry, cx);
        })
        .expect("the window");
    app.settle(cx);
}

#[gpui_kit::test]
fn a_comic_is_deleted_from_its_card_or_its_page_once_confirmed(cx: &mut TestAppContext) {
    let (library, ocean) = library();
    let tea = library.comic("Tea", &[("Chapter 1", 1)]);
    let app = open(&library, cx);

    app.click(comic_id(&ocean), cx);
    app.open_comic_menu(cx);
    choose_trash(&app, cx);
    app.click("cancel", cx);
    assert!(Path::new(&ocean).exists());
    assert_eq!(app.route(cx), Route::Comic(ocean.clone()));

    app.open_comic_menu(cx);
    choose_trash(&app, cx);
    app.click("confirm", cx);
    assert!(!Path::new(&ocean).exists());
    // Its page has nothing left to show.
    assert_eq!(app.route(cx), Route::Library);
    assert!(!app.shows(comic_id(&ocean), cx));

    // A card shows its buttons while the pointer is on it.
    let card = app.place(comic_id(&tea), cx);
    app.point_at(card, cx);
    app.click("more", cx);
    choose_trash(&app, cx);
    app.click("confirm", cx);
    assert!(!Path::new(&tea).exists());
    assert!(!app.shows(comic_id(&tea), cx));
}

#[gpui_kit::test]
fn ticked_chapters_are_deleted_together(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    app.click(comic_id(&comic), cx);
    app.click("select", cx);
    app.click(chapter_row(&comic, "Chapter 1"), cx);
    app.click(chapter_row(&comic, "Chapter 3"), cx);
    app.click("delete-selected", cx);
    app.click("confirm", cx);
    let left = app.core.list_comic_chapters_raw(&comic).unwrap();
    assert_eq!(left.len(), 1);
    assert!(app.shows(chapter_row(&comic, "Chapter 2"), cx));
    assert!(!app.shows(chapter_row(&comic, "Chapter 3"), cx));
    // Selecting is over: a press opens the chapter again.
    assert!(app.shows("select", cx));
}

#[gpui_kit::test]
fn what_could_not_be_deleted_is_said(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    app.click(comic_id(&comic), cx);
    app.open_comic_menu(cx);
    choose_trash(&app, cx);
    // The drive goes while the question is still there.
    let away = library.folder().with_extension("away");
    std::fs::rename(library.folder(), &away).expect("out of reach");
    app.click("confirm", cx);
    assert!(app.shows("close", cx));
    assert_eq!(app.route(cx), Route::Comic(comic));
    app.click("close", cx);
    assert!(!app.shows("close", cx));
    assert!(away.join("Paper Ocean").exists());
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

/// A notch of the wheel takes a moment to arrive; the trackpad moves the page
/// with the finger.
#[gpui_kit::test]
fn the_wheel_is_smooth_and_the_trackpad_is_direct(cx: &mut TestAppContext) {
    let library = Library::new();
    let comic = library.comic_of("Long", &[("Chapter 1", 20)], (80, 120));
    let app = open(&library, cx);
    app.click(comic_id(&comic), cx);
    app.click("start", cx);
    let top = |cx: &TestAppContext| {
        app.shell.read_with(cx, |shell, cx| {
            let reader = shell.reader().expect("the reader").read(cx);
            reader.session().read(cx).probe().top
        })
    };
    let scroll = |delta, cx: &mut TestAppContext| {
        app.window
            .update(cx, |_, window, cx| {
                let event = ScrollEvent {
                    position: point(px(640.), px(400.)),
                    delta,
                    ..Default::default()
                };
                window.dispatch_event(event.to_platform_input(), cx);
                window.line_height().as_f32()
            })
            .expect("the window")
    };
    let start = top(cx);
    scroll(ScrollDelta::Pixels(point(px(0.), px(-100.))), cx);
    assert_eq!(top(cx), start + 100.);

    let line = scroll(ScrollDelta::Lines(point(0., -3.)), cx);
    assert!(top(cx) < start + 101.);
    app.settle(cx);
    assert_eq!(top(cx), (start + 100. + 3. * line).round());
    // A screen for every notch, which Windows can be set to.
    let before = top(cx);
    scroll(ScrollDelta::Pages(point(0., -1.)), cx);
    app.settle(cx);
    assert!(top(cx) > before + 600.);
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

/// Opens the first chapter of `comic` in the Graphite reader.
fn read_in_graphite(app: &App, comic: &str, cx: &mut TestAppContext) {
    cx.update(|cx| cx.update_prefs(|prefs| prefs.style = Style::Graphite));
    app.click(comic_id(comic), cx);
    app.click("start", cx);
    assert!(app.shows("chapters", cx));
}

/// The chapter being read, the page, and how far down the strip it is.
fn reading(app: &App, cx: &TestAppContext) -> (String, u32, f32) {
    app.shell.read_with(cx, |shell, cx| {
        let reader = shell.reader().expect("the reader").read(cx);
        let session = reader.session().read(cx);
        let title = session.current().map(|chapter| chapter.title.clone());
        let page = session.position().expect("a position").page;
        (title.expect("a chapter"), page, session.probe().top)
    })
}

#[gpui_kit::test]
fn the_side_buttons_of_the_mouse_change_chapters(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    app.click(comic_id(&comic), cx);
    app.click("start", cx);
    for style in [Style::Soft, Style::Graphite] {
        cx.update(|cx| cx.update_prefs(|prefs| prefs.style = style));
        app.settle(cx);
        app.press_side(NavigationDirection::Forward, cx);
        assert_eq!(reading(&app, cx).0, "Chapter 2");
        app.press_side(NavigationDirection::Back, cx);
        assert_eq!(reading(&app, cx).0, "Chapter 1");
    }
}

#[gpui_kit::test]
fn zoom_and_page_gap_have_keys(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    app.click(comic_id(&comic), cx);
    app.click("start", cx);
    let zoom = |cx: &TestAppContext| cx.read(|cx| cx.prefs().zoom);
    for (key, expected) in [("+", 1.1), ("=", 1.2), ("-", 1.1)] {
        app.press(key, cx);
        assert_eq!(zoom(cx), expected, "{key}");
    }
    // How the number pad says it on Linux.
    for (key, typed, expected) in [("add", "+", 1.2), ("subtract", "-", 1.1)] {
        let keystroke = Keystroke {
            key: key.into(),
            key_char: Some(typed.into()),
            ..Default::default()
        };
        app.window
            .update(cx, |_, window, cx| window.dispatch_keystroke(keystroke, cx))
            .expect("the window");
        app.settle(cx);
        assert_eq!(zoom(cx), expected, "{key}");
    }
    for _ in 0..12 {
        app.press("-", cx);
    }
    assert_eq!(zoom(cx), 0.2);
    let gap = |cx: &TestAppContext| cx.read(|cx| cx.prefs().page_gap);
    for (key, expected) in [(">", 15.), (".", 20.), ("<", 15.), (",", 10.)] {
        app.press(key, cx);
        assert_eq!(gap(cx), expected, "{key}");
    }
    for _ in 0..5 {
        app.press(",", cx);
    }
    assert_eq!(gap(cx), 0.);
    assert_eq!(reading(&app, cx).0, "Chapter 1");
}

#[gpui_kit::test]
fn a_chapter_is_picked_from_the_list_in_the_reader(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    let row = |chapter: &str| {
        let path = std::path::Path::new(&comic).join(chapter);
        SharedString::from(format!("read:{}", path.to_string_lossy()))
    };
    cx.update(|cx| cx.update_prefs(|prefs| prefs.unlimited_scroll = false));
    read_in_graphite(&app, &comic, cx);
    let first = app.route(cx);
    // Not a neighbour, so it is opened anew.
    app.press("l", cx);
    app.click(row("Chapter 3"), cx);
    assert_eq!(reading(&app, cx).0, "Chapter 3");
    assert!(!app.shows(row("Chapter 3"), cx));

    // Chained in, it is reached inside the strip, without another route.
    cx.update(|cx| cx.update_prefs(|prefs| prefs.unlimited_scroll = true));
    app.press("[", cx);
    app.press("[", cx);
    let route = app.route(cx);
    assert_eq!(reading(&app, cx).0, "Chapter 1");
    app.press("l", cx);
    app.click(row("Chapter 2"), cx);
    assert_eq!(reading(&app, cx).0, "Chapter 2");
    assert_eq!(app.route(cx), route);

    // The one being read closes the list and stays where it is.
    app.press("pagedown", cx);
    let at = reading(&app, cx);
    app.press("l", cx);
    app.click(row("Chapter 2"), cx);
    assert_eq!(reading(&app, cx), at);
    assert_eq!(first, Route::Reader(1));
}

/// The route names the chapter a session was opened at. Going back to that
/// one after reading on into others is the same route, and still a new
/// session.
#[gpui_kit::test]
fn the_list_leads_back_to_the_chapter_reading_began_with(cx: &mut TestAppContext) {
    let library = Library::new();
    let names: Vec<_> = (1..=7).map(|number| format!("Chapter {number}")).collect();
    let chapters: Vec<_> = names.iter().map(|name| (name.as_str(), 6)).collect();
    let comic = library.comic_of("Paper Ocean", &chapters, (80, 120));
    let app = open(&library, cx);
    cx.update(|cx| cx.update_prefs(|prefs| prefs.unlimited_scroll = true));
    read_in_graphite(&app, &comic, cx);
    let view = |cx: &TestAppContext| {
        app.shell.read_with(cx, |shell, _| {
            shell.reader().expect("the reader").entity_id()
        })
    };
    let (route, began) = (app.route(cx), view(cx));
    // The next chapter is chained in once the end comes near, and the first
    // ones leave the strip again.
    for name in &names[1..] {
        app.press("end", cx);
        app.press("]", cx);
        assert_eq!(reading(&app, cx).0, *name);
    }
    assert_eq!((app.route(cx), view(cx)), (route.clone(), began));
    app.press("l", cx);
    let path = std::path::Path::new(&comic).join("Chapter 1");
    app.click(
        SharedString::from(format!("read:{}", path.to_string_lossy())),
        cx,
    );
    assert_eq!(app.route(cx), route);
    assert_ne!(view(cx), began);
    assert_eq!(reading(&app, cx).0, "Chapter 1");
    app.press("end", cx);
    assert_eq!(reading(&app, cx).1, 5);
}

#[gpui_kit::test]
fn the_pages_scroll_by_themselves_until_they_are_stopped(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    read_in_graphite(&app, &comic, cx);
    app.press("p", cx);
    // The controls make room; what is left of them has the speed.
    assert!(!app.shows("close", cx) && app.shows("pause", cx));
    let before = reading(&app, cx).2;
    app.settle(cx);
    let after = reading(&app, cx).2;
    // Twelve steps of 50 ms at 150 pixels a second.
    assert!((after - before - 90.).abs() <= 2., "{}", after - before);
    app.click("faster", cx);
    assert_eq!(cx.read(|cx| cx.prefs().auto_scroll_speed), 180.);
    // A hand on the wheel does not stop it.
    let before = reading(&app, cx).2;
    app.press("down", cx);
    app.settle(cx);
    assert!(reading(&app, cx).2 > before + 520.);

    app.click("pause", cx);
    assert!(app.shows("close", cx) && !app.shows("pause", cx));
    let before = reading(&app, cx).2;
    app.settle(cx);
    assert_eq!(reading(&app, cx).2, before);

    // Opening a panel stops it as well, and so does Escape.
    app.press("p", cx);
    app.press("h", cx);
    assert!(app.shows("panel", cx) && !app.shows("pause", cx));
    app.press("escape", cx);
    app.press("p", cx);
    app.press("escape", cx);
    assert!(matches!(app.route(cx), Route::Reader(_)));
    assert!(!app.shows("pause", cx));
}

/// The second chapter is a zip with files that are no pages, the way some
/// sites name them.
fn library_with_an_unreadable_chapter() -> (Library, String) {
    let library = Library::new();
    let comic = library.comic_of(
        "Paper Ocean",
        &[("Chapter 1", 3), ("Chapter 3", 3)],
        (80, 120),
    );
    let file = std::fs::File::create(std::path::Path::new(&comic).join("Chapter 2.cbz")).unwrap();
    let mut archive = zip::ZipWriter::new(file);
    for name in ["ComicInfo.xml", "01.bin", "02.bin"] {
        archive
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
    }
    archive.finish().unwrap();
    (library, comic)
}

/// Reading comes to a chapter that cannot be read: the strip ends with the
/// reason, and a press goes on after it.
#[gpui_kit::test]
fn a_chapter_that_cannot_be_read_says_why_and_lets_reading_go_on(cx: &mut TestAppContext) {
    let (library, comic) = library_with_an_unreadable_chapter();
    let app = open(&library, cx);
    cx.update(|cx| cx.update_prefs(|prefs| prefs.unlimited_scroll = true));
    app.click(comic_id(&comic), cx);
    app.click("start", cx);
    assert!(!app.shows("past-next", cx));
    for _ in 0..12 {
        app.press("pagedown", cx);
    }
    assert!(app.shows("past-next", cx) && !app.shows("past-previous", cx));
    app.click("past-next", cx);
    assert_eq!(reading(&app, cx).0, "Chapter 3");
    app.press("escape", cx);
    assert!(stored(&app.core, &comic, "Chapter 1").is_read);
    let skipped = stored(&app.core, &comic, "Chapter 2");
    assert!(!skipped.is_read && skipped.progress_updated_at == 0);
}

/// Opened by itself it says the same, and leads to both sides and back to its
/// comic.
#[gpui_kit::test]
fn an_unreadable_chapter_opened_by_itself_is_no_dead_end(cx: &mut TestAppContext) {
    let (library, comic) = library_with_an_unreadable_chapter();
    let app = open(&library, cx);
    app.click(comic_id(&comic), cx);
    let row = chapter_row(&comic, "Chapter 2.cbz");
    app.click(row.clone(), cx);
    assert!(app.shows("past-next", cx) && app.shows("past-previous", cx));
    app.press("escape", cx);
    assert_eq!(app.route(cx), Route::Comic(comic.clone()));
    app.click(row, cx);
    // In the middle of the window, not somewhere below it.
    let (before, after) = (app.place("past-previous", cx), app.place("past-next", cx));
    assert!(before.x < px(640.) && after.x > px(640.));
    assert!(before.y == after.y && before.y > px(400.) && before.y < px(600.));
    app.click("past-previous", cx);
    assert_eq!(reading(&app, cx).0, "Chapter 1");
    app.press("right", cx);
    app.press("right", cx);
    assert_eq!(reading(&app, cx).0, "Chapter 3");
}

/// Left alone it reads through every chapter, stops at the end, and all of
/// them are stored as read.
#[gpui_kit::test]
fn scrolling_by_itself_ends_with_the_last_chapter(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    cx.update(|cx| {
        cx.update_prefs(|prefs| {
            prefs.unlimited_scroll = true;
            prefs.auto_scroll_speed = 600.;
        });
    });
    read_in_graphite(&app, &comic, cx);
    app.press("p", cx);
    for _ in 0..200 {
        if !app.shows("pause", cx) {
            break;
        }
        app.settle(cx);
    }
    // The controls are back: what comes next is up to the reader.
    assert!(app.shows("close", cx) && !app.shows("pause", cx));
    assert_eq!(reading(&app, cx).0, "Chapter 3");
    app.press("escape", cx);
    for chapter in ["Chapter 1", "Chapter 2", "Chapter 3"] {
        assert!(stored(&app.core, &comic, chapter).is_read, "{chapter}");
    }
}

#[gpui_kit::test]
fn the_controls_of_the_graphite_reader(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    read_in_graphite(&app, &comic, cx);
    // The rail goes to the page it is pressed at, and stays while reading.
    app.click("page-rail", cx);
    assert_eq!(reading(&app, cx).1, 3);
    app.press("x", cx);
    assert!(app.shows("page-rail", cx) && !app.shows("zoom-in", cx));
    app.press("x", cx);
    app.click("zoom-in", cx);
    app.click("force-portrait", cx);
    let (zoom, portrait) = cx.read(|cx| (cx.prefs().zoom, cx.prefs().force_portrait));
    assert_eq!((zoom, portrait), (1.1, true));
    app.click("next-page", cx);
    assert_eq!(reading(&app, cx).1, 4);
    app.click("next-chapter", cx);
    assert_eq!(reading(&app, cx).0, "Chapter 2");
    app.click("mark", cx);
    app.click("mark-favorite", cx);
    assert!(app.core.is_favorited(&comic).unwrap());
    app.press("escape", cx);
    app.press("escape", cx);
    assert_eq!(app.route(cx), Route::Comic(comic));
}

/// The controls come back where they are, for a pointer that nears them as
/// for one that was there when scrolling sent them away.
#[gpui_kit::test]
fn the_graphite_controls_come_back_to_the_pointer(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    read_in_graphite(&app, &comic, cx);
    let ends = ["close", "previous-chapter", "chapters", "fullscreen"];
    let places = ends.into_iter().chain(["previous-page", "zoom-in"]);
    let places: Vec<_> = places.map(|id| (id, app.place(id, cx))).collect();
    let middle = point(px(640.), px(500.));
    for (id, place) in places {
        app.point_at(middle, cx);
        app.press("x", cx);
        assert!(!app.shows("zoom-in", cx), "{id}: away");
        app.point_at(middle + point(px(30.), px(30.)), cx);
        assert!(!app.shows("zoom-in", cx), "{id}: reading");
        app.point_at(place, cx);
        assert!(app.shows("zoom-in", cx), "{id}: back");

        app.press("x", cx);
        let by = |distance| place + point(px(distance), px(0.));
        app.point_at(by(1.), cx);
        app.point_at(by(3.), cx);
        assert!(!app.shows("zoom-in", cx), "{id}: a hand on the wheel");
        app.point_at(by(12.), cx);
        assert!(app.shows("zoom-in", cx), "{id}: back again");
    }
}

/// The style is a setting like the others, and the keys of the Graphite
/// reader belong to it alone.
#[gpui_kit::test]
fn the_soft_reader_stays_as_it_was(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    assert_eq!(comicrd_ui::style(), Style::Soft);
    app.click(comic_id(&comic), cx);
    app.click("start", cx);
    for key in ["l", "p", "h", "]"] {
        app.press(key, cx);
        assert!(!app.shows("panel", cx) && !app.shows("pause", cx), "{key}");
    }
    assert_eq!(reading(&app, cx).0, "Chapter 1");
    assert!(app.shows("page-track", cx) && !app.shows("page-rail", cx));
    cx.update(|cx| cx.update_prefs(|prefs| prefs.style = Style::Graphite));
    app.settle(cx);
    assert_eq!(comicrd_ui::style(), Style::Graphite);
    assert!(!app.shows("page-track", cx) && app.shows("page-rail", cx));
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

/// The update is the last thing in the settings: who comes for it must not
/// land at the top of the page, with nothing to press in sight.
#[gpui_kit::test]
fn the_notification_of_a_release_leads_to_its_buttons(cx: &mut TestAppContext) {
    let (library, _) = library();
    let app = open_sized(library.core(), (1100., 560.), cx);
    update::announce(Ok(Some(update::release())), false, cx);
    let in_sight = |cx: &mut TestAppContext| {
        app.window
            .update(cx, |_, window, _| {
                let button = window.find("download-release").bounds();
                button.top() >= px(0.) && button.bottom() <= px(560.)
            })
            .unwrap()
    };
    update::press(None, cx);
    app.settle(cx);
    assert_eq!(app.route(cx), Route::Settings);
    assert!(in_sight(cx));
    // Also when the settings are open already, at some other place.
    app.window
        .update(cx, |_, window, cx| {
            let delta = ScrollDelta::Pixels(point(px(0.), px(5000.)));
            window.scroll("settings-list", delta, cx);
        })
        .unwrap();
    app.settle(cx);
    assert!(!in_sight(cx));
    update::press(None, cx);
    app.settle(cx);
    assert!(in_sight(cx));

    app.click("download-release", cx);
    assert_eq!(cx.opened_url(), Some(update::release().package_url));
    app.click("ignore-release", cx);
    assert!(!app.shows("download-release", cx));
    let stored = app.core.get_setting("ignored_release").unwrap();
    assert_eq!(stored.as_deref(), Some(r#""9.1.0""#));
}

#[gpui_kit::test]
fn f11_fills_the_screen_on_every_page(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    let full = |cx: &mut TestAppContext| {
        app.window
            .update(cx, |_, window, _| window.is_fullscreen())
            .unwrap()
    };
    let toggles = |cx: &mut TestAppContext| {
        app.press("f11", cx);
        assert!(full(cx), "{:?}", app.route(cx));
        app.press("f11", cx);
        assert!(!full(cx), "{:?}", app.route(cx));
    };
    toggles(cx);
    app.click("nav-settings", cx);
    toggles(cx);
    app.click("nav-library", cx);
    app.click(comic_id(&comic), cx);
    toggles(cx);
    app.click(chapter_row(&comic, "Chapter 1"), cx);
    assert!(matches!(app.route(cx), Route::Reader(_)));
    toggles(cx);
    // In the reader Escape leaves full screen first, then the chapter.
    app.press("f11", cx);
    app.press("escape", cx);
    assert!(!full(cx) && matches!(app.route(cx), Route::Reader(_)));
}

/// The system shuts down while a chapter is open: nobody closes the window,
/// and what closing stores is stored all the same.
#[gpui_kit::test]
fn the_system_ending_the_app_stores_what_closing_does(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let app = open(&library, cx);
    cx.update(|cx| crate::bootstrap::quit_with_the_window(cx));
    app.click(comic_id(&comic), cx);
    app.click(chapter_row(&comic, "Chapter 1"), cx);
    let state = || app.core.get_setting(window_state::SETTING).unwrap();
    assert_eq!(state(), None);
    // Turned a page, and no pause after it that would have stored it.
    app.window
        .update(cx, |_, window, cx| window.press("end", cx))
        .unwrap();
    cx.quit();
    let state = state().and_then(|state| WindowState::from_json(&state));
    assert_eq!(state.map(|it| (it.width, it.height)), Some((1280., 800.)));
    assert!(stored(&app.core, &comic, "Chapter 1").is_read);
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
