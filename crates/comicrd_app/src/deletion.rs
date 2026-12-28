//! Deleting from any page: the question before it, and what is said when
//! something could not go.

use comicrd_ui::{AppIcon, Confirm, open_confirm, open_notice};
use gpui_kit::{App, Window};

use crate::{
    nav::{Navigate as _, Route},
    services::ServicesExt as _,
};

/// Reasons shown at once: a whole selection can fail for the same one.
const SHOWN_PROBLEMS: usize = 5;

/// Asks, then moves a comic with all its chapters to the system's trash. Its
/// page, if that is where the question came from, gives way to the library.
pub fn ask_for_comic(comic: String, title: &str, window: &mut Window, cx: &mut App) {
    let text = cx.strings();
    let confirm = Confirm::new(
        text.delete_comic_title,
        (text.delete_comic_body_template)(title),
        text.cancel,
        text.move_to_trash,
        move |window, cx| {
            let gone = cx.backend().delete_comic(comic.clone(), cx);
            let comic = comic.clone();
            window
                .spawn(cx, async move |cx| {
                    let result = gone.await;
                    cx.update(|window, cx| match result {
                        Ok(()) => leave(comic, cx),
                        Err(reason) => say_why(vec![reason], window, cx),
                    })
                    .ok();
                })
                .detach();
        },
    )
    .icon(AppIcon::Trash);
    open_confirm(confirm, window, cx);
}

/// Asks, then moves chapters of a comic to the system's trash. `title` names
/// the chapter when it is one.
pub fn ask_for_chapters(
    comic: String,
    chapters: Vec<String>,
    title: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let text = cx.strings();
    let (question, body) = match chapters.len() {
        0 => return,
        1 => (
            text.delete_chapter_title,
            (text.delete_chapter_body_template)(title),
        ),
        count => (
            text.delete_chapters_title,
            (text.delete_chapters_body_template)(count),
        ),
    };
    let confirm = Confirm::new(
        question,
        body,
        text.cancel,
        text.move_to_trash,
        move |window, cx| {
            let gone = cx
                .backend()
                .delete_chapters(comic.clone(), chapters.clone(), cx);
            window
                .spawn(cx, async move |cx| {
                    let problems = gone.await.unwrap_or_else(|reason| vec![reason]);
                    if !problems.is_empty() {
                        cx.update(|window, cx| say_why(problems, window, cx)).ok();
                    }
                })
                .detach();
        },
    )
    .icon(AppIcon::Trash);
    open_confirm(confirm, window, cx);
}

fn leave(comic: String, cx: &mut App) {
    let (session, nav) = (cx.services().session.clone(), cx.services().nav.clone());
    session.update(cx, |session, cx| session.forget_opened(&comic, cx));
    if *nav.read(cx).route() == Route::Comic(comic) {
        cx.go(Route::Library);
    }
}

fn say_why(mut problems: Vec<String>, window: &mut Window, cx: &mut App) {
    if problems.len() > SHOWN_PROBLEMS {
        problems.truncate(SHOWN_PROBLEMS);
        problems.push("…".to_string());
    }
    let text = cx.strings();
    open_notice(
        text.delete_failed,
        problems.join("\n"),
        text.close,
        window,
        cx,
    );
}
