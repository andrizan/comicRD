//! Draws the strip of pages, and nothing else.
//!
//! A view of its own so that scrolling redraws the pages only, not the bars
//! floating over them. The engine knows the exact place of everything on
//! screen, so the pictures are painted straight at their device pixels instead
//! of going through a list element that would lay out, measure and round them
//! again.

use comicrd_ui::{AppIcon, TypeStyle, TypeStyled as _, pick, reader_palette};
use gpui_kit::{prelude::*, *};

use super::{
    scrollbar::PAGE,
    session::{Blank, Break, ReaderSession, Scene, Stop},
    unreadable,
};
use crate::services::ServicesExt as _;

/// Pictures this many screens outside the viewport are painted too (clipped
/// away), which uploads them to the GPU before they scroll in.
const UPLOAD_AHEAD: f64 = 1.;

pub struct StripView {
    session: Entity<ReaderSession>,
    /// Draws again when an animation moves on.
    animating: Option<Task<()>>,
}

impl StripView {
    pub fn new(session: Entity<ReaderSession>, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        Self {
            session,
            animating: None,
        }
    }

    /// The header between two chapters: what was finished and what comes next.
    fn draw_break(&self, at: &Break, scale: f32, cx: &App) -> Div {
        let text = cx.strings();
        let session = self.session.read(cx);
        let finished = session.chapter(at.finished);
        let next = session.chapter(at.next);
        let facts = next.map_or_else(String::new, |next| {
            let pages = (text.pages_count_template)(next.pages);
            if next.total > 0 {
                format!("{}/{} · {pages}", next.number, next.total)
            } else {
                pages
            }
        });
        let line = |style: TypeStyle, color: Hsla| {
            div()
                .max_w(px(472.))
                .truncate()
                .type_style(style)
                .text_color(color)
        };
        let small = |weight| TypeStyle::new(12.5, 16., weight);
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(at.y as f32 / scale))
            .h(px(at.height as f32 / scale))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px_6()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(AppIcon::Check.draw(px(16.), reader_palette().accent))
                    .child(
                        line(small(FontWeight::BOLD), reader_palette().accent_ink)
                            .child(text.finished),
                    ),
            )
            .child(
                line(TypeStyle::LABEL, reader_palette().muted)
                    .mt(px(2.))
                    .child(finished.map_or_else(String::new, |it| it.title.clone())),
            )
            .child(div().w(px(120.)).h(px(1.)).my_4().bg(reader_palette().line))
            .child(
                line(small(FontWeight::SEMIBOLD), reader_palette().muted).child(text.next_chapter),
            )
            .child(
                line(
                    TypeStyle::new(17., 24., FontWeight::EXTRA_BOLD),
                    reader_palette().text,
                )
                .mt(px(2.))
                .child(next.map_or_else(|| text.chapter.to_string(), |it| it.title.clone())),
            )
            .child(
                line(small(FontWeight::MEDIUM), reader_palette().muted)
                    .mt(px(2.))
                    .child(facts),
            )
    }

    /// Where the strip ends at a chapter that cannot be read: which and why.
    fn draw_stop(&self, at: &Stop, scale: f32, cx: &App) -> Div {
        let chapter = self.session.read(cx).unreadable(at.chapter);
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(at.y as f32 / scale))
            .h(px(at.height as f32 / scale))
            .children(
                chapter.map(|chapter| unreadable::draw(chapter, &[at.end], &self.session, cx)),
            )
    }

    /// A page without a picture: still decoding, or broken.
    fn draw_blank(at: &Blank, scale: f32) -> Div {
        div()
            .absolute()
            .left(px(at.x as f32 / scale))
            .top(px(at.y as f32 / scale))
            .w(px(at.width as f32 / scale))
            .h(px(at.height as f32 / scale))
            .children(at.error.clone().map(|error| {
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p_4()
                    .text_color(reader_palette().text)
                    .child(error)
            }))
    }
}

impl Render for StripView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.session.update(cx, |session, _| session.take_dropped()) {
            window.drop_image(image).ok();
        }
        if self.session.read(cx).is_moving() {
            // The position moves between frames, not while drawing one.
            let session = self.session.downgrade();
            window.on_next_frame(move |_, cx| {
                session.update(cx, |session, cx| session.step(cx)).ok();
            });
        }

        let scale = window.scale_factor();
        // Set in the panel of the Graphite reader, so only in effect there.
        let dim = pick(0., cx.prefs().dim);
        let scene = self.session.read(cx).scene_now(UPLOAD_AHEAD, cx);
        self.animating = scene.changes_in.map(|delay| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(delay).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
        });
        let breaks: Vec<_> = scene
            .breaks
            .iter()
            .map(|at| self.draw_break(at, scale, cx))
            .collect();
        let stops: Vec<_> = scene
            .stops
            .iter()
            .map(|at| self.draw_stop(at, scale, cx))
            .collect();
        let errors: Vec<_> = scene
            .blanks
            .iter()
            .filter(|blank| blank.error.is_some())
            .map(|blank| Self::draw_blank(blank, scale))
            .collect();
        div()
            .id("strip")
            .size_full()
            .relative()
            .overflow_hidden()
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                let delta = event.delta;
                let y = delta.pixel_delta(window.line_height()).y.as_f32();
                this.session.update(cx, |session, cx| match delta {
                    _ if y == 0. => {}
                    // The page stays under the finger on the trackpad.
                    ScrollDelta::Pixels(_) => session.scroll_by(-y, cx),
                    ScrollDelta::Lines(_) => session.roll_by(-y, cx),
                    // Windows can be set to a screen for every notch.
                    ScrollDelta::Pages(pages) => session.glide_screens(-pages.y * PAGE, cx),
                });
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| paint(&scene, dim, bounds, window),
                )
                .absolute()
                .size_full(),
            )
            .children(errors)
            .children(breaks)
            .children(stops)
    }
}

/// Paints the pages at whole device pixels, `dim` of the way to black.
fn paint(scene: &Scene, dim: f32, bounds: Bounds<Pixels>, window: &mut Window) {
    let scale = window.scale_factor();
    let place = |x: i64, y: i64, width: u32, height: u32| Bounds {
        origin: bounds.origin + point(px(x as f32 / scale), px(y as f32 / scale)),
        size: size(px(width as f32 / scale), px(height as f32 / scale)),
    };
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        for blank in &scene.blanks {
            let bounds = place(blank.x, blank.y, blank.width, blank.height);
            window.paint_quad(fill(bounds, reader_palette().paper));
        }
        for picture in &scene.pictures {
            let bounds = place(picture.x, picture.y, picture.width, picture.height);
            let painted = window.paint_image(
                bounds,
                bounds,
                Corners::default(),
                picture.image.clone(),
                picture.frame,
                false,
            );
            if let Err(error) = painted {
                log::warn!("painting a page: {error}");
            }
            if dim > 0. {
                window.paint_quad(fill(bounds, black().opacity(dim)));
            }
        }
    });
}
