//! The slider.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::base::{Slider as BaseSlider, SliderIndicator, SliderThumb, SliderTrack};
use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, ElementId, Entity, Hsla, MouseButton, Pixels, SharedString, Subscription, Window,
    black, div, px, relative, white,
};

use super::ChangeHandler;
use crate::{
    PaletteExt as _, motion, pick, reader_palette,
    tokens::{radius, size},
};

/// From the edge of the control to the end of the track: in Soft room for the
/// halo of the thumb, in Graphite for half the thumb.
fn inset() -> Pixels {
    pick(px(18.), px(4.))
}
/// How much the ends of the track reach past the centre of the thumb.
const OVERHANG: Pixels = px(3.);

/// A slider as high as a control.
///
/// The value belongs to the page: it renders the slider with the value it
/// has and stores what [`Self::on_change`] reports. Arrow keys move one step,
/// Page Up and Page Down ten, Home and End to the ends.
#[derive(IntoElement)]
pub struct SoftSlider {
    id: ElementId,
    label: SharedString,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    on_glass: bool,
    on_change: Option<ChangeHandler<f32>>,
}

impl SoftSlider {
    /// `label` is the name screen readers announce; it is not drawn.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, value: f32) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value,
            min: 0.,
            max: 1.,
            step: 0.,
            on_glass: false,
            on_change: None,
        }
    }

    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.min = min;
        self.max = max;
        self
    }

    /// Values snap to this distance from the minimum; 0 leaves them free.
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// The look on a [`super::GlassPanel`], which does not follow the theme.
    pub fn on_glass(mut self) -> Self {
        self.on_glass = true;
        self
    }

    /// Reports every new value, also while the thumb is being dragged.
    pub fn on_change(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

/// What the slider keeps between frames: the Kit's state, which knows how to
/// drag and step, and the values it was last given.
struct Model {
    slider: Entity<SliderState>,
    given: (f32, f32, f32, f32),
    on_change: Rc<RefCell<Option<ChangeHandler<f32>>>>,
    hovered: bool,
    pressed: bool,
    _changes: Subscription,
}

impl Model {
    fn new(given: (f32, f32, f32, f32), window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (value, min, max, step) = given;
        let slider = cx.new(|_| {
            SliderState::new()
                .max(max)
                .min(min)
                .step(step)
                .default_value(value)
        });
        let on_change: Rc<RefCell<Option<ChangeHandler<f32>>>> = Rc::default();
        let changes = window.subscribe(&slider, cx, {
            let on_change = on_change.clone();
            move |_, event: &SliderEvent, window, cx| {
                if let SliderEvent::Change(SliderValue::Single(value)) = event {
                    let handler = on_change.borrow().clone();
                    if let Some(handler) = handler {
                        handler(*value, window, cx);
                    }
                }
            }
        });
        Self {
            slider,
            given,
            on_change,
            hovered: false,
            pressed: false,
            _changes: changes,
        }
    }

    /// Takes over values the page changed since the last frame. One it merely
    /// repeats is left alone, so a page that stores the value late does not
    /// pull the thumb back while it is being dragged.
    fn sync(&mut self, given: (f32, f32, f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        if self.given == given {
            return;
        }
        self.given = given;
        let (value, min, max, step) = given;
        self.slider.update(cx, |slider, cx| {
            slider.set_min(min, window, cx);
            slider.set_max(max, window, cx);
            slider.set_step(step, window, cx);
            slider.set_value(value, window, cx);
        });
    }
}

impl RenderOnce for SoftSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let given = (
            self.value.clamp(self.min, self.max),
            self.min,
            self.max,
            self.step,
        );
        let model = window.use_keyed_state((self.id.clone(), "slider"), cx, |window, cx| {
            Model::new(given, window, cx)
        });
        model.update(cx, |model, cx| {
            model.sync(given, window, cx);
            *model.on_change.borrow_mut() = self.on_change;
        });
        let focus = window
            .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let (slider, active) = {
            let model = model.read(cx);
            let active = model.hovered || model.pressed || focused;
            (model.slider.clone(), active)
        };
        let halo = motion::progress((self.id.clone(), "halo"), active, motion::FAST, window, cx);
        let value = slider.read(cx).value().end();
        let filled = if self.max > self.min {
            ((value - self.min) / (self.max - self.min)).clamp(0., 1.)
        } else {
            0.
        };
        let look = Look::of(self.on_glass, cx);
        let side = look.thumb_side;

        let set = |change: fn(&mut Model, bool)| {
            let model = model.clone();
            move |on: bool, cx: &mut App| {
                model.update(cx, |model, cx| {
                    change(model, on);
                    cx.notify();
                });
            }
        };
        let (hover, press) = (
            set(|model, on| model.hovered = on),
            set(|model, on| model.pressed = on),
        );
        let (release, release_outside) = (press.clone(), press.clone());

        let outer = side + look.ring * 2.;
        let thumb = SliderThumb::new(&slider)
            .absolute()
            .left(relative(filled))
            .top_1_2()
            .ml(-outer / 2.)
            .mt(-outer / 2.)
            .size(outer)
            .on_hover(move |entered, _, cx| hover(*entered, cx))
            .capture_any_mouse_down(move |_, _, cx| press(true, cx))
            .capture_any_mouse_up(move |_, _, cx| release(false, cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                release_outside(false, cx)
            })
            .child(look.disc(look.halo_side, look.accent.opacity(look.halo * halo), 0.))
            .children(
                look.shadow
                    .map(|(color, spread)| look.disc(side + spread * 2., color, 1.)),
            )
            .when(look.ring > px(0.), |this| {
                this.child(look.disc(outer, look.accent, 0.))
            })
            .child(look.disc(side, look.thumb, 0.));

        // The Kit maps the pointer onto the bounds of the indicator, so that
        // is exactly the stretch the centre of the thumb travels; what is
        // drawn of the track reaches a little past it on both sides.
        let indicator = SliderIndicator::new(&slider)
            .relative()
            .size_full()
            .child(bar(look.track_height, look.track).right(-OVERHANG))
            .child(
                bar(look.filled_height, look.accent)
                    .w(relative(filled))
                    // Up to the middle of the thumb, which hides the end.
                    .pr(OVERHANG),
            )
            .child(thumb);

        div().id(self.id).w_full().child(
            BaseSlider::new(&slider)
                .track_focus(&focus.tab_stop(true))
                .accessibility_label(self.label)
                .w_full()
                .h(size::control())
                .child(
                    SliderTrack::new(&slider)
                        .cursor_pointer()
                        .size_full()
                        .px(inset() + OVERHANG)
                        .child(indicator),
                ),
        )
    }
}

/// What differs between the styles, and between a page and glass.
struct Look {
    accent: Hsla,
    track: Hsla,
    track_height: Pixels,
    /// The filled part can be a little thicker than the rest.
    filled_height: Pixels,
    thumb: Hsla,
    thumb_side: Pixels,
    /// The accent ring around the thumb.
    ring: Pixels,
    /// The soft spot behind a thumb that is pointed at, dragged or focused.
    halo_side: Pixels,
    halo: f32,
    /// Its colour, and how far it reaches past the thumb.
    shadow: Option<(Hsla, Pixels)>,
}

impl Look {
    fn of(on_glass: bool, cx: &App) -> Self {
        let shadow = |opacity, spread| pick(Some((black().opacity(opacity), px(spread))), None);
        let palette = cx.palette();
        let on_page = Self {
            accent: palette.primary,
            track: palette.progress_track,
            track_height: pick(px(6.), px(4.)),
            filled_height: pick(px(8.), px(4.)),
            thumb: pick(white(), palette.foreground),
            thumb_side: pick(px(20.), px(14.)),
            ring: pick(px(3.), px(0.)),
            halo_side: pick(px(36.), px(26.)),
            halo: 0.18,
            shadow: shadow(0.18, 1.),
        };
        if !on_glass {
            return on_page;
        }
        let palette = reader_palette();
        Self {
            accent: palette.accent,
            track: palette.track,
            thumb: palette.text,
            ring: px(0.),
            halo: 0.24,
            shadow: shadow(0.3, 0.),
            ..on_page
        }
    }

    /// A disc, or a square where the style has no circles, over the middle of
    /// the thumb, `down` pixels lower.
    fn disc(&self, side: Pixels, color: Hsla, down: f32) -> impl IntoElement + use<> {
        let offset = (self.thumb_side + self.ring * 2. - side) / 2.;
        div()
            .absolute()
            .left(offset)
            .top(offset + px(down))
            .size(side)
            .rounded(pick(radius::pill(), px(4.)))
            .bg(color)
    }
}

/// A bar centred on the line the thumb travels, from the start of the track.
fn bar(height: Pixels, color: Hsla) -> gpui_kit::Div {
    div()
        .absolute()
        .left(-OVERHANG)
        .top_1_2()
        .mt(-height / 2.)
        .h(height)
        .rounded(radius::bar())
        .bg(color)
}
