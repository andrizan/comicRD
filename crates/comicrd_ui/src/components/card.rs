//! The surfaces content sits on.

use std::rc::Rc;

use gpui_kit::base::{StyledExt as _, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Hsla, Pixels, SharedString, StyleRefinement, Window, div, px,
};

use super::PressHandler;
use crate::{
    PaletteExt as _, motion, pick, shadow,
    tokens::{radius, ring},
};

/// The surface content sits on, with the shadow of the palette.
///
/// Style it like a `div`: size, padding and layout are the page's business.
/// Content that reaches the edge needs `.overflow_hidden()` to follow the
/// rounded corners.
#[derive(IntoElement)]
pub struct SoftCard {
    style: StyleRefinement,
    color: Option<Hsla>,
    radius: Pixels,
    shadow: bool,
    ring: bool,
    children: Vec<AnyElement>,
}

impl SoftCard {
    pub fn new() -> Self {
        Self {
            style: StyleRefinement::default(),
            color: None,
            radius: radius::card(),
            shadow: true,
            ring: false,
            children: Vec::new(),
        }
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }

    /// Without a shadow the card lies flat on what is behind it.
    pub fn flat(mut self) -> Self {
        self.shadow = false;
        self
    }

    /// Draws the accent ring that marks a selected card.
    pub fn ring(mut self, ring: bool) -> Self {
        self.ring = ring;
        self
    }
}

impl Default for SoftCard {
    fn default() -> Self {
        Self::new()
    }
}

impl Styled for SoftCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for SoftCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SoftCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let mut shadows = if self.shadow {
            shadow::card(palette)
        } else {
            Vec::new()
        };
        if self.ring {
            shadows.extend(shadow::border_remainder(ring(), palette.primary, window));
        }
        div()
            .bg(self.color.unwrap_or(palette.card))
            .rounded(self.radius)
            .shadow(shadows)
            .when(self.ring, |this| {
                this.border(ring()).border_color(palette.primary)
            })
            .refine_style(&self.style)
            .children(self.children)
    }
}

/// The surface of a card on its way from rest (`0.`) to lifted under the
/// pointer (`1.`), for a card that follows the pointer itself. Its accent
/// ring takes [`ring`] from the inside also while it does not show.
///
/// It fills its parent, which should keep still and take the pointer: if the
/// target itself rose, a pointer on its lower edge would fall off it and the
/// card would flicker.
pub fn lifted_surface(radius: Pixels, lift: f32, window: &Window, cx: &App) -> Div {
    let palette = cx.palette();
    let accent = palette.primary.opacity(lift);
    let mut shadows = shadow::card_lift(palette, lift);
    shadows.extend(shadow::border_remainder(ring(), accent, window));
    // Without a shadow there is no height to rise to.
    let rise = pick(2., 0.);
    div()
        .relative()
        .size_full()
        .top(px(-rise * lift))
        .bg(palette.card)
        .rounded(radius)
        .border(ring())
        .border_color(accent)
        .shadow(shadows)
}

/// A card that opens something: it lifts and gains the accent ring under the
/// pointer or the keyboard focus.
///
/// It fills the space its parent gives it. Styling applies to the surface that
/// moves; `.overflow_hidden()` clips the content to its corners.
#[derive(IntoElement)]
pub struct HoverCard {
    id: ElementId,
    style: StyleRefinement,
    radius: Pixels,
    label: Option<SharedString>,
    on_press: Option<PressHandler>,
    children: Vec<AnyElement>,
}

impl HoverCard {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            style: StyleRefinement::default(),
            radius: radius::card(),
            label: None,
            on_press: None,
            children: Vec::new(),
        }
    }

    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }

    /// The name screen readers announce.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn on_press(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }
}

impl Styled for HoverCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for HoverCard {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for HoverCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hovered = window.use_keyed_state((self.id.clone(), "hovered"), cx, |_, _| false);
        let focus = window
            .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let active = *hovered.read(cx) || focused;
        let lift = motion::progress((self.id.clone(), "lift"), active, motion::FAST, window, cx);

        div()
            .id(self.id)
            .test_support()
            .track_focus(&focus.tab_stop(true))
            .role(gpui_kit::Role::Button)
            .when_some(self.label, |this, label| this.aria_label(label))
            .cursor_pointer()
            .on_hover(move |entered, _, cx| {
                let entered = *entered;
                hovered.update(cx, |hovered, cx| {
                    if *hovered != entered {
                        *hovered = entered;
                        cx.notify();
                    }
                });
            })
            .when_some(self.on_press, |this, on_press| {
                this.on_click(move |_, window, cx| on_press(window, cx))
            })
            .child(
                lifted_surface(self.radius, lift, window, cx)
                    .refine_style(&self.style)
                    .children(self.children),
            )
    }
}
