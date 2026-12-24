//! The dark label above a control.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui_kit::base::{ElementExt as _, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, Bounds, Context, PathBuilder, Pixels, Render, Role, SharedString, Window, anchored,
    canvas, div, point, px, relative,
};

use crate::{PaletteExt as _, pick, tokens::space, typography::FONT_FAMILY};

/// How long the pointer rests before the tooltip shows.
const DELAY: Duration = Duration::from_millis(500);
/// From the tooltip's edge to the control.
const GAP: Pixels = px(7.);
const HEIGHT: Pixels = px(24.);
/// Half the arrow's width, and its height.
const ARROW: Pixels = px(4.);

/// Adds the app's tooltip to an element.
///
/// GPUI places a tooltip at the pointer. This one sits above the middle of
/// the control instead, or below it where there is no room, as the design
/// has it. Plain Kit tooltips keep the Kit's look; do not mix the two.
pub trait TooltipExt: StatefulInteractiveElement + ParentElement + Sized {
    fn soft_tooltip(self, text: impl Into<SharedString>) -> Self {
        with_tooltip(self, text.into(), false)
    }

    /// The same below the element, or above it where there is no room: for one
    /// that ends in the text the tooltip completes.
    fn soft_tooltip_below(self, text: impl Into<SharedString>) -> Self {
        with_tooltip(self, text.into(), true)
    }
}

impl<E: StatefulInteractiveElement + ParentElement> TooltipExt for E {}

fn with_tooltip<E>(element: E, text: SharedString, below: bool) -> E
where
    E: StatefulInteractiveElement + ParentElement,
{
    let target = Rc::new(Cell::new(Bounds::default()));
    let measured = target.clone();
    element
        .on_prepaint(move |bounds, _, _| measured.set(bounds))
        .tooltip_show_delay(DELAY)
        .tooltip(move |_, cx| {
            cx.new(|_| Tooltip {
                text: text.clone(),
                target: target.get(),
                below,
            })
            .into()
        })
}

struct Tooltip {
    text: SharedString,
    target: Bounds<Pixels>,
    below: bool,
}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.palette();
        let target = self.target;
        let above = if self.below {
            target.bottom() + GAP + HEIGHT > window.viewport_size().height
        } else {
            target.top() >= HEIGHT + GAP
        };
        let (anchor, edge, tip) = if above {
            (Anchor::BottomCenter, target.top() - GAP, ARROW)
        } else {
            (Anchor::TopCenter, target.bottom() + GAP, -ARROW)
        };
        let center = target.center().x;

        // GPUI lays the tooltip's view out at the pointer; everything in it is
        // anchored to the window instead. The arrow is separate from the
        // label because the label slides back into the window near an edge
        // and the arrow must keep pointing at the control.
        div()
            .child(
                anchored()
                    .anchor(anchor)
                    .position(point(center, edge))
                    .snap_to_window_with_margin(space::SM)
                    .child(
                        div()
                            .id("tooltip")
                            .test_support()
                            .role(Role::Tooltip)
                            .aria_label(self.text.clone())
                            .flex()
                            .items_center()
                            .h(HEIGHT)
                            .px(space::MD)
                            .rounded(pick(px(8.), px(4.)))
                            .bg(palette.foreground)
                            .font_family(FONT_FAMILY)
                            .text_size(px(12.))
                            .line_height(relative(1.))
                            .whitespace_nowrap()
                            .text_color(palette.background)
                            .child(self.text.clone()),
                    ),
            )
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let mut arrow = PathBuilder::fill();
                        arrow.move_to(point(center - ARROW, edge));
                        arrow.line_to(point(center + ARROW, edge));
                        arrow.line_to(point(center, edge + tip));
                        arrow.close();
                        if let Ok(arrow) = arrow.build() {
                            window.paint_path(arrow, palette.foreground);
                        }
                    },
                )
                .absolute()
                .size_0(),
            )
    }
}
