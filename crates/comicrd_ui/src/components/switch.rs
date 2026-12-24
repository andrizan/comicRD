//! The on/off switch.

use std::rc::Rc;

use gpui_kit::base::Switch as BaseSwitch;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Hsla, Pixels, SharedString, Window, div, px, white};

use super::ChangeHandler;
use crate::{
    PaletteExt as _, motion, pick, reader_palette, shadow,
    tokens::{radius, size, space},
};

/// Width of the target; the track may be narrower.
const WIDTH: Pixels = px(48.);
const PADDING: f32 = 3.;

/// A switch in a target as high as a control.
#[derive(IntoElement)]
pub struct SoftSwitch {
    id: ElementId,
    on: bool,
    label: SharedString,
    disabled: bool,
    on_glass: bool,
    on_change: Option<ChangeHandler<bool>>,
}

impl SoftSwitch {
    /// `label` is the name screen readers announce; it is not drawn.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
            label: label.into(),
            disabled: false,
            on_glass: false,
            on_change: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The look on a [`super::GlassPanel`], which does not follow the theme.
    pub fn on_glass(mut self) -> Self {
        self.on_glass = true;
        self
    }

    /// Reports the value the user asked for; render it back to show it.
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SoftSwitch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let faded = |color: Hsla| {
            if self.disabled {
                palette.disabled(color)
            } else {
                color
            }
        };
        let focus = window
            .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let progress = motion::progress(
            (self.id.clone(), "thumb"),
            self.on,
            motion::FAST,
            window,
            cx,
        );
        let between = |off: f32, on: f32| off + (on - off) * progress;

        let (width, height) = pick((48., 28.), (40., 22.));
        let whole = height - 2. * PADDING;
        let (track_on, track_off, outline, thumb, thumb_side) = if self.on_glass {
            let glass = reader_palette();
            let thumb = if self.on { glass.on_accent } else { glass.text };
            let off = pick(glass.track, glass.ring);
            (glass.accent, off, None, thumb, whole)
        } else {
            // An off switch has an outline that takes a pixel on each side.
            let side = if self.on { whole } else { whole - 2. };
            let outline = (!self.on).then_some(palette.border);
            let thumb = if self.on {
                pick(white(), palette.primary_foreground)
            } else {
                white()
            };
            (
                palette.primary,
                palette.progress_track,
                outline,
                thumb,
                side,
            )
        };
        let (corner, thumb_corner) = pick(
            (radius::pill(), radius::pill()),
            (radius::control(), px(4.)),
        );
        let track = if self.on { track_on } else { track_off };
        let border = if outline.is_some() { 1. } else { 0. };
        // Offsets count from inside the outline.
        let travel = width - thumb_side - PADDING - border;
        let left = between(PADDING + border, travel) - border;
        let top = (height - thumb_side) / 2. - border;

        BaseSwitch::new(self.id)
            .checked(self.on)
            .disabled(self.disabled)
            .track_focus(&focus)
            .accessibility_label(self.label)
            .when_some(self.on_change, |this, on_change| {
                this.on_change(move |on, _, window, cx| on_change(on, window, cx))
            })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(WIDTH + space::XS)
            .h(size::control())
            .when(!self.disabled, |this| this.cursor_pointer())
            .child(
                div()
                    .relative()
                    .w(px(width))
                    .h(px(height))
                    .rounded(corner)
                    .bg(faded(track))
                    .when_some(outline, |this, outline| {
                        this.border_1().border_color(faded(outline))
                    })
                    .child(
                        div()
                            .absolute()
                            .left(px(left))
                            .top(px(top))
                            .size(px(thumb_side))
                            .rounded(thumb_corner)
                            .bg(faded(thumb))
                            .when(!self.on_glass, |this| {
                                let strength = if self.disabled { 0.5 } else { 1. };
                                this.shadow(shadow::thumb(strength))
                            }),
                    )
                    .when(focused, |this| {
                        let color = if self.on_glass {
                            reader_palette().accent
                        } else {
                            palette.primary
                        };
                        let gap = px(-4. - border);
                        this.child(
                            div()
                                .absolute()
                                .top(gap)
                                .right(gap)
                                .bottom(gap)
                                .left(gap)
                                .rounded(corner + px(4.))
                                .border_2()
                                .border_color(color),
                        )
                    }),
            )
    }
}
