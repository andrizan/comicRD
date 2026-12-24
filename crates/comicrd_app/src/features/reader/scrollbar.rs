//! The reader's scrollbar: over the chapter being read only, so it starts over
//! with every chapter the way a scrollbar over a single one would.
//!
//! It behaves like a stock one. A click on the track scrolls a screen towards
//! it; pressing the thumb only grabs it and nothing moves until the pointer
//! does. (Moving the page to the pointer on press made it jump.)

use comicrd_ui::reader_palette;
use gpui_kit::{prelude::*, *};

use super::session::ReaderSession;

pub const WIDTH: f32 = 16.;
const THICKNESS: f32 = 12.;
const MIN_THUMB: f32 = 36.;
/// How far a click on the track scrolls, in screens. The same as Page Down.
pub const PAGE: f32 = 0.85;

/// Where the thumb sits on a track, and what dragging it means.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Thumb {
    /// From the top of the track, in logical pixels.
    top: f32,
    length: f32,
    track: f32,
    /// First row of the chapter, and the rows its top can scroll through.
    start: i64,
    range: i64,
}

impl Thumb {
    /// `start` and `end` are the chapter's rows, `top` the first row on
    /// screen and `screen` how many fit on it.
    fn of(track: f32, start: i64, end: i64, top: i64, screen: i64) -> Self {
        let length = (end - start).max(screen).max(1);
        let range = length - screen;
        let share = if range <= 0 {
            0.
        } else {
            ((top - start) as f32 / range as f32).clamp(0., 1.)
        };
        let thumb = (track * screen as f32 / length as f32)
            .max(MIN_THUMB)
            .min(track);
        Self {
            top: (track - thumb) * share,
            length: thumb,
            track,
            start,
            range,
        }
    }

    fn contains(&self, y: f32) -> bool {
        (self.top..=self.top + self.length).contains(&y)
    }

    /// The first row on screen when the thumb is dragged to `top`.
    fn row_at(&self, top: f32) -> i64 {
        let free = self.track - self.length;
        let share = if free <= 0. {
            0.
        } else {
            f64::from((top / free).clamp(0., 1.))
        };
        self.start + (share * self.range as f64).round() as i64
    }
}

pub struct ReaderScrollbar {
    session: Entity<ReaderSession>,
    /// While the thumb is dragged: how far below its top the pointer took it.
    grabbed: Option<f32>,
    /// Where the track was drawn last.
    track: Bounds<Pixels>,
}

impl ReaderScrollbar {
    pub fn new(session: Entity<ReaderSession>, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        Self {
            session,
            grabbed: None,
            track: Bounds::default(),
        }
    }

    fn thumb(&self, track: f32, cx: &App) -> Option<Thumb> {
        let session = self.session.read(cx);
        let (start, end, top) = session.chapter_scroll()?;
        (track > 0.).then(|| Thumb::of(track, start, end, top, session.screen()))
    }

    fn press(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let y = (position.y - self.track.top()).as_f32();
        let Some(thumb) = self.thumb(self.track.size.height.as_f32(), cx) else {
            return;
        };
        if thumb.contains(y) {
            self.grabbed = Some(y - thumb.top);
        } else {
            let direction = if y < thumb.top { -PAGE } else { PAGE };
            self.session
                .update(cx, |session, cx| session.glide_screens(direction, cx));
        }
        cx.stop_propagation();
    }

    fn drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let y = (position.y - self.track.top()).as_f32();
        if let Some(grabbed) = self.grabbed
            && let Some(thumb) = self.thumb(self.track.size.height.as_f32(), cx)
        {
            let row = thumb.row_at(y - grabbed);
            self.session
                .update(cx, |session, cx| session.drag_to(row, cx));
        }
    }
}

impl Render for ReaderScrollbar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let track = window.viewport_size().height.as_f32();
        let thumb = self.thumb(track, cx);
        let this = cx.entity().downgrade();
        div()
            .id("reader-scrollbar")
            .absolute()
            .top_0()
            .right_0()
            .h_full()
            .w(px(WIDTH))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| this.press(event.position, cx)),
            )
            .child(
                // Also follows the pointer beside the track while dragging,
                // which the track's own mouse handlers would not see.
                canvas(
                    {
                        let this = this.clone();
                        move |bounds, _, cx| {
                            this.update(cx, |this, _| this.track = bounds).ok();
                        }
                    },
                    move |_, (), window, _| {
                        let moved = this.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                moved
                                    .update(cx, |this, cx| {
                                        if event.pressed_button == Some(MouseButton::Left) {
                                            this.drag(event.position, cx);
                                        } else {
                                            this.grabbed = None;
                                        }
                                    })
                                    .ok();
                            }
                        });
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                this.update(cx, |this, _| this.grabbed = None).ok();
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right_0()
                    .h_full()
                    .w(px(THICKNESS))
                    .bg(reader_palette().scrollbar)
                    .children(thumb.map(|thumb| {
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(thumb.top))
                            .h(px(thumb.length))
                            .rounded_full()
                            .bg(reader_palette().scrollbar_thumb)
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    // By name: `*` would bring in GPUI's own `test` attribute.
    use super::{MIN_THUMB, Thumb};

    #[test]
    fn the_thumb_spans_the_chapter_and_nothing_else() {
        // A chapter of 10,000 rows starting at row 50,000 of the strip.
        let at = |top| Thumb::of(700., 50_000, 60_000, top, 700);
        assert_eq!(at(50_000).top, 0.);
        assert!((at(59_300).top + at(59_300).length - 700.).abs() < 0.01);
        assert_eq!(at(50_000).length, 49.);
        // Between two chapters the one under the middle counts; the offset may
        // still lie before its first row.
        assert_eq!(at(49_800).top, 0.);
    }

    #[test]
    fn dragging_is_the_way_back_from_the_position() {
        for top in [50_000, 52_345, 59_300] {
            let thumb = Thumb::of(700., 50_000, 60_000, top, 700);
            assert!((thumb.row_at(thumb.top) - top).abs() <= 1, "{top}");
        }
    }

    #[test]
    fn a_long_chapter_keeps_a_thumb_to_grab_and_a_short_one_fills_the_track() {
        let long = Thumb::of(700., 0, 900_000, 0, 700);
        assert_eq!(long.length, MIN_THUMB);
        let short = Thumb::of(700., 0, 300, 0, 700);
        assert_eq!((short.top, short.length, short.range), (0., 700., 0));
        assert_eq!(short.row_at(50.), 0);
    }
}
