//! The reader from opening a chapter to closing it, and what is stored then.

use comicrd_reader::{Target, ViewSpec};
use gpui_kit::{Entity, TestAppContext};

use super::support::{Library, chapter_id, stored, wait};
use crate::{
    features::reader::session::{ReaderSession, SessionEvent},
    services::{
        ServicesExt as _,
        model::{ChapterProblem, resume_chapter},
    },
};

const VIEW: ViewSpec = ViewSpec {
    width: 1280,
    height: 720,
    scale: 1.,
    zoom: 0.7,
    page_gap: 0.,
    force_portrait: false,
    pad_top: 0.,
    pad_bottom: 0.,
};

/// Three chapters of five pages, each page 700 x 1050 on screen.
fn library() -> (Library, String) {
    let library = Library::new();
    let comic = library.comic_of(
        "Paper Ocean",
        &[("Chapter 1", 5), ("Chapter 2", 5), ("Chapter 3", 5)],
        (80, 120),
    );
    (library, comic)
}

fn open(chapter: i64, cx: &mut TestAppContext) -> Entity<ReaderSession> {
    let session = cx.update(|cx| ReaderSession::new(chapter, None, cx));
    session.update(cx, |session, cx| session.set_view(VIEW, cx));
    cx.run_until_parked();
    session
}

fn unlimited(cx: &mut TestAppContext) {
    cx.update(|cx| cx.update_prefs(|prefs| prefs.unlimited_scroll = true));
}

/// Scrolls in steps of a third of a screen until `until` holds.
fn read_on(
    session: &Entity<ReaderSession>,
    cx: &mut TestAppContext,
    until: impl Fn(&ReaderSession) -> bool,
) {
    for _ in 0..400 {
        if session.read_with(cx, |session, _| until(session)) {
            return;
        }
        session.update(cx, |session, cx| session.scroll_by(240., cx));
        wait(16, cx);
    }
    panic!("never got there");
}

fn at(session: &ReaderSession, title: &str, page: u32) -> bool {
    session
        .current()
        .is_some_and(|chapter| chapter.title == title)
        && session.position().is_some_and(|at| at.page == page)
}

#[gpui_kit::test]
fn pages_on_screen_get_their_pictures_and_off_screen_ones_lose_them(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let core = library.open(cx);
    let session = open(chapter_id(&core, &comic, "Chapter 1"), cx);
    let shown = |session: &ReaderSession| {
        let probe = session.probe();
        (probe.covered, probe.tiles)
    };
    session.read_with(cx, |session, _| {
        let (covered, tiles) = shown(session);
        assert_eq!(covered, 720.);
        assert!(tiles > 0);
    });
    read_on(&session, cx, |session| at(session, "Chapter 1", 4));
    wait(500, cx);
    session.update(cx, |session, _| {
        assert_eq!(shown(session).0, 720.);
        assert!(!session.take_dropped().is_empty());
        // Eight screens at the very most, in tiles of 1,024 rows and less.
        assert!(shown(session).1 <= 12);
    });
}

/// The whole flow a user goes through: open one chapter, scroll on through the
/// next one into the third, close. What counts is what is stored afterwards.
#[gpui_kit::test]
fn reading_through_chapters_stores_each_of_them(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let core = library.open(cx);
    unlimited(cx);
    let session = open(chapter_id(&core, &comic, "Chapter 1"), cx);
    read_on(&session, cx, |session| at(session, "Chapter 3", 2));
    session.update(cx, |session, cx| session.close(cx));
    cx.run_until_parked();

    let (first, second, third) = (
        stored(&core, &comic, "Chapter 1"),
        stored(&core, &comic, "Chapter 2"),
        stored(&core, &comic, "Chapter 3"),
    );
    assert!(first.is_read && second.is_read);
    assert_eq!(
        (third.is_read, third.last_page, third.total_pages),
        (false, 2, 5)
    );
    let chapters = core.list_comic_chapters_raw(&comic).unwrap();
    assert_eq!(
        resume_chapter(&chapters, None).map(|at| chapters[at].title.as_str()),
        Some("Chapter 3")
    );
    let history = core.list_reading_history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].chapter_title, "Chapter 3");
    cx.update(|cx| {
        let session = cx.services().session.read(cx);
        assert!(session.last_opened(&comic).unwrap().ends_with("Chapter 3"));
    });
}

#[gpui_kit::test]
fn a_chapter_opens_where_it_was_left(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let core = library.open(cx);
    let id = chapter_id(&core, &comic, "Chapter 2");
    let session = open(id, cx);
    read_on(&session, cx, |session| at(session, "Chapter 2", 3));
    session.update(cx, |session, cx| session.close(cx));
    cx.run_until_parked();
    let again = open(id, cx);
    again.read_with(cx, |session, _| assert!(at(session, "Chapter 2", 3)));
}

#[gpui_kit::test]
fn pausing_on_a_page_stores_it_and_scrolling_past_does_not(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let core = library.open(cx);
    let session = open(chapter_id(&core, &comic, "Chapter 1"), cx);
    read_on(&session, cx, |session| at(session, "Chapter 1", 1));
    wait(100, cx);
    assert_eq!(stored(&core, &comic, "Chapter 1").last_page, 0);
    wait(500, cx);
    assert_eq!(stored(&core, &comic, "Chapter 1").last_page, 1);
}

/// The window can close without the reader being closed first.
#[gpui_kit::test]
fn a_page_waiting_to_be_stored_survives_the_window_closing(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let core = library.open(cx);
    let session = open(chapter_id(&core, &comic, "Chapter 1"), cx);
    read_on(&session, cx, |session| at(session, "Chapter 1", 2));
    drop(session);
    cx.update(|_| {});
    cx.run_until_parked();
    assert_eq!(stored(&core, &comic, "Chapter 1").last_page, 2);
}

#[gpui_kit::test]
fn without_unlimited_scroll_the_next_chapter_opens_anew(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let core = library.open(cx);
    let session = open(chapter_id(&core, &comic, "Chapter 1"), cx);
    let second = chapter_id(&core, &comic, "Chapter 2");
    let mut events = cx.events(&session);
    session.update(cx, |session, cx| {
        session.go(comicrd_reader::Target::NextChapter, cx);
    });
    let mut asked = None;
    while let Ok(event) = events.try_recv() {
        if let SessionEvent::OpenChapter(id) = event {
            asked = Some(id);
        }
    }
    assert_eq!(asked, Some(second));
}

/// A key pressed again and again: every glide ends exactly where it should.
#[gpui_kit::test]
fn fifty_page_downs_all_land(cx: &mut TestAppContext) {
    let library = Library::new();
    let comic = library.comic_of("Long", &[("Chapter 1", 60)], (80, 120));
    let core = library.open(cx);
    let session = open(chapter_id(&core, &comic, "Chapter 1"), cx);
    let top = |cx: &TestAppContext| session.read_with(cx, |session, _| session.probe().top);
    for press in 1..=50_u16 {
        session.update(cx, |session, cx| session.glide_screens(0.85, cx));
        let mut frames = 0;
        while session.read_with(cx, |session, _| session.is_moving()) {
            wait(16, cx);
            session.update(cx, |session, cx| session.step(cx));
            frames += 1;
            assert!(frames < 40, "press {press} never landed");
        }
        assert_eq!(top(cx), f32::from(press) * 612.);
    }
}

/// Pressed before the last glide has ended, the next one goes on from where
/// that one was heading.
#[gpui_kit::test]
fn a_key_held_down_keeps_its_pace(cx: &mut TestAppContext) {
    let library = Library::new();
    let comic = library.comic_of("Long", &[("Chapter 1", 60)], (80, 120));
    let core = library.open(cx);
    let session = open(chapter_id(&core, &comic, "Chapter 1"), cx);
    for _ in 0..5 {
        session.update(cx, |session, cx| session.glide_by(520., cx));
        wait(50, cx);
        session.update(cx, |session, cx| session.step(cx));
    }
    wait(400, cx);
    session.update(cx, |session, cx| {
        session.step(cx);
        assert_eq!(session.probe().top, 2600.);
        assert!(!session.is_moving());
    });
}

/// A wheel turned through two chapter breaks and all the way back, while
/// chapters come and go around it.
#[gpui_kit::test]
fn a_turning_wheel_reads_across_chapters_both_ways(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let core = library.open(cx);
    unlimited(cx);
    let session = open(chapter_id(&core, &comic, "Chapter 2"), cx);
    for (notch, title, page) in [(60., "Chapter 3", 1), (-60., "Chapter 1", 0)] {
        let mut turned = 0;
        while !session.read_with(cx, |session, _| at(session, title, page)) {
            // A notch every other frame.
            session.update(cx, |session, cx| session.roll_by(notch, cx));
            for _ in 0..2 {
                wait(16, cx);
                session.update(cx, |session, cx| session.step(cx));
            }
            turned += 1;
            assert!(turned < 1000, "never got to {title}");
        }
        if title == "Chapter 3" {
            assert!(stored(&core, &comic, "Chapter 2").is_read);
        }
    }
}

#[gpui_kit::test]
fn a_broken_page_is_reported_and_the_rest_goes_on(cx: &mut TestAppContext) {
    let (library, comic) = library();
    std::fs::write(
        std::path::Path::new(&comic).join("Chapter 1/001.png"),
        b"not a picture",
    )
    .unwrap();
    let core = library.open(cx);
    let session = open(chapter_id(&core, &comic, "Chapter 1"), cx);
    session.read_with(cx, |session, _| {
        let blanks = session.scene(0.).blanks;
        assert!(blanks.iter().any(|blank| blank.error.is_some()));
    });
    read_on(&session, cx, |session| at(session, "Chapter 1", 2));
    wait(300, cx);
    session.read_with(cx, |session, _| {
        assert_eq!(session.probe().covered, 720.);
    });
}

/// The reason comes from what is in the chapter, or from what went wrong.
#[gpui_kit::test]
fn an_unreadable_chapter_is_kept_with_its_reason(cx: &mut TestAppContext) {
    let (library, comic) = library();
    let broken = std::path::Path::new(&comic).join("Chapter 4.cbz");
    std::fs::write(broken, b"not a zip").unwrap();
    let core = library.open(cx);
    unlimited(cx);
    let session = open(chapter_id(&core, &comic, "Chapter 3"), cx);
    read_on(&session, cx, |session| !session.scene(0.).stops.is_empty());
    session.read_with(cx, |session, _| {
        let stop = &session.scene(0.).stops[0];
        let chapter = session.unreadable(stop.chapter).unwrap();
        assert_eq!(chapter.context.title, "Chapter 4");
        assert!(matches!(&chapter.problem, ChapterProblem::Failed(why) if why.contains("zip")));
        assert_eq!(chapter.beyond(stop.end), None);
        assert!(session.stuck().is_none());
    });
}

/// A jump leads to pages that still have to be decoded. What was on screen
/// stays until they are, so that no empty boxes flash up.
#[gpui_kit::test]
fn a_jump_shows_the_old_page_until_the_new_one_is_there(cx: &mut TestAppContext) {
    let library = Library::new();
    let comic = library.comic_of("Paper Ocean", &[("Chapter 1", 12)], (80, 120));
    std::fs::write(
        std::path::Path::new(&comic).join("Chapter 1/011.png"),
        "not a picture",
    )
    .unwrap();
    let core = library.open(cx);
    let session = open(chapter_id(&core, &comic, "Chapter 1"), cx);
    let shown = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let scene = session.read(cx).scene_now(0., cx);
            let pictures: Vec<_> = scene.pictures.iter().map(|at| at.image.id).collect();
            (pictures, scene.blanks.len())
        })
    };
    let before = shown(cx);
    assert!(!before.0.is_empty() && before.1 == 0);

    session.update(cx, |session, cx| {
        session.take_dropped();
        session.go(Target::Page(6), cx);
        assert_eq!(session.position().unwrap().page, 6);
        assert_eq!(session.probe().covered, 0.);
        // Still on screen, so not to be taken out of GPU memory yet.
        assert!(session.take_dropped().is_empty());
    });
    assert_eq!(shown(cx), before);
    cx.run_until_parked();
    let after = shown(cx);
    assert!(after.1 == 0 && after.0.iter().all(|id| !before.0.contains(id)));
    session.update(cx, |session, _| {
        assert_eq!(session.probe().covered, 720.);
        assert!(!session.take_dropped().is_empty());
    });

    // Scrolling on does not wait for anything.
    session.update(cx, |session, cx| {
        session.go(Target::Page(0), cx);
        session.scroll_by(10., cx);
    });
    assert_ne!(shown(cx), after);
    cx.run_until_parked();

    // A page that cannot be decoded says so.
    session.update(cx, |session, cx| session.go(Target::Page(10), cx));
    cx.run_until_parked();
    assert_eq!(shown(cx).1, 1);
}

/// A GIF moves: other pictures of it are shown as time passes, in the box of
/// its page.
#[gpui_kit::test]
fn an_animated_page_moves(cx: &mut TestAppContext) {
    let library = Library::new();
    let comic = library.comic("Moving", &[("Chapter 1", 0)]);
    let bytes = crate::services::animation::tests::gif((40, 60), 3, 100);
    std::fs::write(
        std::path::Path::new(&comic).join("Chapter 1/001.gif"),
        bytes,
    )
    .unwrap();
    let core = library.open(cx);
    let session = open(chapter_id(&core, &comic, "Chapter 1"), cx);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..8 {
        cx.update(|cx| {
            let scene = session.read(cx).scene_now(0., cx);
            assert_eq!(scene.pictures.len(), 1);
            assert_eq!(
                (scene.pictures[0].width, scene.pictures[0].height),
                (700, 1050)
            );
            assert!(scene.changes_in.is_some());
            seen.insert(scene.pictures[0].frame);
        });
        wait(60, cx);
    }
    assert_eq!(seen.len(), 3);
}
