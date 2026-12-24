//! The bar at the bottom: one segment per page, and the buttons for pages and
//! chapters around it. While reading it folds to the bare segments.

use std::collections::HashSet;

use comicrd_reader::{Position, Target};
use comicrd_ui::{
    AppIcon, GlassIconButton, GlassPanel, TypeStyle, TypeStyled as _, reader_palette, shadow,
};
use gpui_kit::{
    base::{ElementExt as _, TestSupportExt as _},
    prelude::*,
    *,
};

use super::view::ReaderView;
use crate::{page::PressExt as _, services::ServicesExt as _};

const TIP: (f32, f32) = (40., 22.);

/// What the pointer does over the segments, kept by the reader's view.
#[derive(Default)]
pub struct PageBarState {
    /// Where the segments were drawn last.
    track: Bounds<Pixels>,
    hovered: Option<u32>,
}

/// The page whose segment is at `x` of a track `width` long.
pub(super) fn page_at(x: f32, width: f32, pages: u32) -> u32 {
    if pages <= 1 || width <= 0. {
        return 0;
    }
    let page = (x / (width / pages as f32)).floor().max(0.);
    (page as u32).min(pages - 1)
}

/// Where a segment starts and ends, and how tall it is.
fn segment(page: u32, pages: u32, width: f32, open: bool, marked: bool) -> (f32, f32, f32) {
    let each = width / pages as f32;
    let gap = (each * 0.2).min(if open { 1. } else { 0.5 });
    let height = match (open, marked) {
        (true, true) => 18.,
        (true, false) | (false, true) => 8.,
        (false, false) => 4.,
    };
    (
        page as f32 * each + gap,
        (page + 1) as f32 * each - gap,
        height,
    )
}

pub struct PageBar {
    pub at: Position,
    pub marked: HashSet<u32>,
    /// The buttons show.
    pub open: bool,
}

impl PageBar {
    fn draw_track(self, state: &PageBarState, cx: &Context<ReaderView>) -> impl IntoElement {
        let Self { at, marked, open } = self;
        let pages = at.pages.max(1);
        let text = cx.strings();
        let tip = state.hovered.map(|page| {
            let width = state.track.size.width.as_f32();
            let middle = width / pages as f32 * (page as f32 + 0.5);
            div()
                .absolute()
                .left(px((middle - TIP.0 / 2.).clamp(0., (width - TIP.0).max(0.))))
                .top(px(-(TIP.1 + 8.)))
                .w(px(TIP.0))
                .h(px(TIP.1))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .border_1()
                .border_color(reader_palette().line)
                .bg(reader_palette().tooltip)
                .shadow(shadow::bubble())
                .type_style(TypeStyle::new(12., 15., FontWeight::BOLD))
                .text_color(reader_palette().text)
                .child((page + 1).to_string())
        });
        let view = cx.weak_entity();
        div()
            .id("page-track")
            .test_support()
            .role(Role::Slider)
            .aria_label((text.page_of_template)(
                at.page as usize + 1,
                pages as usize,
            ))
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(if open { 44. } else { 20. }))
            .cursor_pointer()
            .on_prepaint(move |bounds, _, cx| {
                view.update(cx, |view, _| view.page_bar.track = bounds).ok();
            })
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let track = this.page_bar.track;
                let page = page_at(
                    (event.position.x - track.left()).as_f32(),
                    track.size.width.as_f32(),
                    pages,
                );
                if this.page_bar.hovered.replace(page) != Some(page) {
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|this, entered: &bool, _, cx| {
                if !*entered && this.page_bar.hovered.take().is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let track = this.page_bar.track;
                    let page = page_at(
                        (event.position.x - track.left()).as_f32(),
                        track.size.width.as_f32(),
                        pages,
                    );
                    this.go(Target::Page(page), cx);
                    cx.stop_propagation();
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let width = bounds.size.width.as_f32();
                        for page in 0..pages {
                            let is_marked = marked.contains(&page);
                            let (left, right, height) =
                                segment(page, pages, width, open, is_marked);
                            if right <= left {
                                continue;
                            }
                            let rect = Bounds {
                                origin: point(
                                    bounds.left() + px(left),
                                    bounds.center().y - px(height / 2.),
                                ),
                                size: size(px(right - left), px(height)),
                            };
                            let color = if is_marked {
                                reader_palette().amber
                            } else if page <= at.page {
                                reader_palette().accent
                            } else {
                                reader_palette().track
                            };
                            window.paint_quad(fill(rect, color).corner_radii(px(height / 2.)));
                            if page == at.page && open {
                                let ring = rect.dilate(px(2.5));
                                window.paint_quad(
                                    outline(ring, reader_palette().text, BorderStyle::Solid)
                                        .corner_radii(px(height / 2. + 2.5))
                                        .border_widths(px(2.)),
                                );
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(tip)
    }

    pub fn draw(self, opening: f32, state: &PageBarState, cx: &Context<ReaderView>) -> Div {
        let text = cx.strings();
        let (at, open) = (self.at, self.open);
        let go = |target: Target| cx.press(move |this, _, cx| this.go(target, cx));
        let number = |number: u32, color: Hsla, weight: FontWeight| {
            div()
                .flex_none()
                .min_w(px(24.))
                .type_style(TypeStyle::LABEL.weight(weight))
                .text_color(color)
                .child(number.to_string())
        };
        let track = self.draw_track(state, cx);
        let width = 420. + (680. - 420.) * opening;
        let bar = GlassPanel::pill()
            .radius(px(14. + 12. * opening))
            .p(px(4. + 2. * opening))
            .w_full()
            .max_w(px(width))
            .flex()
            .items_center()
            .map(|this| {
                if !open {
                    return this.child(track);
                }
                this.child(
                    GlassIconButton::new(
                        "previous-chapter",
                        AppIcon::ChevronsLeft,
                        text.previous_chapter,
                    )
                    .filled()
                    .disabled(at.prev.is_none())
                    .on_press(go(Target::PrevChapter)),
                )
                .child(
                    GlassIconButton::new("previous-page", AppIcon::ChevronLeft, text.previous_page)
                        .on_press(go(Target::PageBy(-1))),
                )
                .child(
                    number(at.page + 1, reader_palette().text, FontWeight::EXTRA_BOLD)
                        .ml(px(6.))
                        .mr_2()
                        .flex()
                        .justify_end(),
                )
                .child(track)
                .child(
                    number(at.pages, reader_palette().muted, FontWeight::SEMIBOLD)
                        .ml_2()
                        .mr(px(6.)),
                )
                .child(
                    GlassIconButton::new("next-page", AppIcon::ChevronRight, text.next_page)
                        .on_press(go(Target::PageBy(1))),
                )
                .child(
                    GlassIconButton::new("next-chapter", AppIcon::ChevronsRight, text.next_chapter)
                        .filled()
                        .disabled(at.next.is_none())
                        .on_press(go(Target::NextChapter)),
                )
            });
        div()
            .flex()
            .justify_center()
            .px_6()
            .pb(px(16. + 8. * opening))
            .child(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::{page_at, segment};

    #[test]
    fn a_click_finds_the_page_it_is_on_and_never_one_past_the_end() {
        assert_eq!(page_at(0., 200., 20), 0);
        assert_eq!(page_at(15., 200., 20), 1);
        assert_eq!(page_at(200., 200., 20), 19);
        assert_eq!(page_at(-3., 200., 20), 0);
        assert_eq!(page_at(50., 0., 20), 0);
        assert_eq!(page_at(50., 200., 0), 0);
    }

    #[test]
    fn segments_never_overlap_and_shrink_their_gap_when_there_are_many() {
        for pages in [1, 7, 60, 900] {
            for page in 1..pages {
                let (_, end, _) = segment(page - 1, pages, 500., true, false);
                let (start, stop, _) = segment(page, pages, 500., true, false);
                assert!(end <= start && start < stop, "{page} of {pages}");
            }
        }
    }
}
