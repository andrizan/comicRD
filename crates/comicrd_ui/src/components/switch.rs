//! The on/off switch.

use std::rc::Rc;

use gpui_kit::base::Switch as BaseSwitch;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Hsla, Pixels, SharedString, Window, div, px, white};

use super::ChangeHandler;
use crate::{
    PaletteExt as _, READER, motion, shadow,
    tokens::{radius, size, space},
};

const TRACK: (Pixels, Pixels) = (px(48.), px(28.));
const THUMB: f32 = 22.;
/// An off switch has an outline that takes a pixel on each side.
const THUMB_OFF: f32 = 20.;
const PADDING: f32 = 3.;

/// A 48×28 switch with a 44 px high target.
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

        let (track_on, track_off, outline, thumb, thumb_side) = if self.on_glass {
            let thumb = if self.on {
                READER.on_accent
            } else {
                READER.text
            };
            (READER.accent, READER.track, None, thumb, THUMB)
        } else {
            let side = if self.on { THUMB } else { THUMB_OFF };
            let outline = (!self.on).then_some(palette.border);
            (
                palette.primary,
                palette.progress_track,
                outline,
                white(),
                side,
            )
        };
        let track = if self.on { track_on } else { track_off };
        let border = if outline.is_some() { 1. } else { 0. };
        // Offsets count from inside the outline.
        let travel = f32::from(TRACK.0) - thumb_side - PADDING - border;
        let left = between(PADDING + border, travel) - border;
        let top = (f32::from(TRACK.1) - thumb_side) / 2. - border;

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
            .w(TRACK.0 + space::XS)
            .h(size::CONTROL)
            .when(!self.disabled, |this| this.cursor_pointer())
            .child(
                div()
                    .relative()
                    .w(TRACK.0)
                    .h(TRACK.1)
                    .rounded(radius::PILL)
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
                            .rounded(radius::PILL)
                            .bg(faded(thumb))
                            .when(!self.on_glass, |this| {
                                let strength = if self.disabled { 0.5 } else { 1. };
                                this.shadow(shadow::thumb(strength))
                            }),
                    )
                    .when(focused, |this| {
                        let color = if self.on_glass {
                            READER.accent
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
                                .rounded(radius::PILL)
                                .border_2()
                                .border_color(color),
                        )
                    }),
            )
    }
}
