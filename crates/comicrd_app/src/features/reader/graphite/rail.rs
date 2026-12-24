//! Where reading is, along the left edge: one segment per page of the chapter.
//! It stays while reading, and a click on it goes to the page.

use std::collections::HashSet;

use comicrd_reader::{Position, Target};
use comicrd_ui::{TypeStyle, TypeStyled as _, reader_palette, shadow, tokens::radius};
use gpui_kit::{
    base::{ElementExt as _, TestSupportExt as _},
    prelude::*,
    *,
};

use super::super::{page_bar::page_at, view::ReaderView};
use crate::services::ServicesExt as _;

/// Where the rail takes the pointer.
const WIDTH: f32 = 16.;
/// Length of a segment: a page, a bookmarked one, and the one being read. So
/// the three can be told apart without their colours.
const PLAIN: f32 = 4.;
const MARKED: f32 = 9.;
const CURRENT: f32 = 14.;
const TIP: (f32, f32) = (40., 22.);

/// What the pointer does over the rail, kept by the reader's view.
#[derive(Default)]
pub struct RailState {
    /// Where the rail was drawn last.
    track: Bounds<Pixels>,
    hovered: Option<u32>,
}

impl RailState {
    fn page_under(&self, pointer: Point<Pixels>, pages: u32) -> u32 {
        page_at(
            (pointer.y - self.track.top()).as_f32(),
            self.track.size.height.as_f32(),
            pages,
        )
    }
}

/// Where the segment of a page starts and ends on a rail of this height.
fn segment(page: u32, pages: u32, height: f32) -> (f32, f32) {
    let each = height / pages as f32;
    let gap = (each * 0.3).min(2.);
    (page as f32 * each, (page + 1) as f32 * each - gap)
}

pub fn draw(
    at: Position,
    marked: HashSet<u32>,
    state: &RailState,
    cx: &Context<ReaderView>,
) -> AnyElement {
    let text = cx.strings();
    let palette = reader_palette();
    let pages = at.pages.max(1);
    let tip = state.hovered.map(|page| {
        let height = state.track.size.height.as_f32();
        let middle = height / pages as f32 * (page as f32 + 0.5);
        div()
            .absolute()
            .left(px(WIDTH + 6.))
            .top(px((middle - TIP.1 / 2.).clamp(0., (height - TIP.1).max(0.))))
            .min_w(px(TIP.0))
            .h(px(TIP.1))
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::small())
            .bg(palette.tooltip)
            .shadow(shadow::bubble())
            .type_style(TypeStyle::new(12., 16., FontWeight::MEDIUM))
            .figures()
            .text_color(palette.text)
            .child((page + 1).to_string())
    });
    let view = cx.weak_entity();
    div()
        .id("page-rail")
        .test_support()
        .role(Role::Slider)
        .aria_label((text.page_of_template)(
            at.page as usize + 1,
            pages as usize,
        ))
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(px(WIDTH))
        .cursor_pointer()
        .on_prepaint(move |bounds, _, cx| {
            view.update(cx, |view, _| view.rail.track = bounds).ok();
        })
        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
            let page = this.rail.page_under(event.position, pages);
            if this.rail.hovered.replace(page) != Some(page) {
                cx.notify();
            }
        }))
        .on_hover(cx.listener(|this, entered: &bool, _, cx| {
            if !*entered && this.rail.hovered.take().is_some() {
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                let page = this.rail.page_under(event.position, pages);
                this.go(Target::Page(page), cx);
                cx.stop_propagation();
            }),
        )
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let height = bounds.size.height.as_f32();
                    for page in 0..pages {
                        let (top, bottom) = segment(page, pages, height);
                        let is_marked = marked.contains(&page);
                        let length = if page == at.page {
                            CURRENT
                        } else if is_marked {
                            MARKED
                        } else {
                            PLAIN
                        };
                        let color = if is_marked {
                            palette.amber
                        } else if page <= at.page {
                            palette.accent
                        } else {
                            palette.track
                        };
                        let rect = Bounds {
                            origin: point(bounds.left(), bounds.top() + px(top)),
                            size: size(px(length), px(bottom - top)),
                        };
                        window.paint_quad(fill(rect, color).corner_radii(Corners {
                            top_right: radius::bar(),
                            bottom_right: radius::bar(),
                            ..Default::default()
                        }));
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .children(tip)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::segment;

    #[test]
    fn segments_fill_the_rail_from_end_to_end_without_touching() {
        for pages in [1, 34, 900] {
            assert_eq!(segment(0, pages, 720.).0, 0.);
            let (_, end) = segment(pages - 1, pages, 720.);
            assert!((718. ..=720.).contains(&end), "{pages}: {end}");
            for page in 1..pages {
                let (_, before) = segment(page - 1, pages, 720.);
                let (start, stop) = segment(page, pages, 720.);
                assert!(before < start && start < stop, "{page} of {pages}");
            }
        }
    }
}
