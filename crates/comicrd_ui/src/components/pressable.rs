//! The behaviour every button-like control shares.

use std::rc::Rc;

use gpui_kit::base::{Button as BaseButton, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Hsla, Pixels, SharedString, StyleRefinement, Toggled, Window,
    div, px,
};

use super::{PressHandler, TooltipExt as _};
use crate::PaletteExt as _;

/// How far the focus ring sits outside the control, and how thick it is.
const RING: Pixels = px(2.);

/// A surface that can be pressed: pointer cursor, click, Enter and Space,
/// a focus ring for the keyboard, a tooltip, and a name for screen readers.
///
/// It draws nothing of its own. Style it like a `div`; the ring follows its
/// corners and border.
#[derive(IntoElement)]
pub struct Pressable {
    id: ElementId,
    style: StyleRefinement,
    hover: Option<StyleRefinement>,
    ring: Option<Hsla>,
    label: Option<SharedString>,
    tooltip: Option<SharedString>,
    toggled: Option<bool>,
    expanded: Option<bool>,
    disabled: bool,
    on_press: Option<PressHandler>,
    children: Vec<AnyElement>,
}

impl Pressable {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            style: StyleRefinement::default(),
            hover: None,
            ring: None,
            label: None,
            tooltip: None,
            toggled: None,
            expanded: None,
            disabled: false,
            on_press: None,
            children: Vec::new(),
        }
    }

    /// The name screen readers announce.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Shown above the control after the pointer rests on it.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// Announces the control as a toggle in this state.
    pub fn toggled(mut self, toggled: bool) -> Self {
        self.toggled = Some(toggled);
        self
    }

    /// Announces the control as one that opens something, open or closed.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    /// Ignores the pointer and the keyboard, and drops out of Tab order.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The look under the pointer.
    pub fn hover(mut self, style: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Self {
        self.hover = Some(style(StyleRefinement::default()));
        self
    }

    /// The colour of the focus ring, instead of the accent.
    pub fn ring_color(mut self, color: Hsla) -> Self {
        self.ring = Some(color);
        self
    }

    pub fn on_press(self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_press_rc(Rc::new(handler))
    }

    pub(crate) fn on_press_rc(mut self, handler: PressHandler) -> Self {
        self.on_press = Some(handler);
        self
    }
}

impl Styled for Pressable {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for Pressable {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// The ring around a control with this style, just outside its edge.
fn focus_ring(style: &StyleRefinement, color: Hsla, window: &Window) -> Div {
    let rem = window.rem_size();
    let border = |width: Option<gpui_kit::AbsoluteLength>| {
        -(RING + width.map(|width| width.to_pixels(rem)).unwrap_or_default())
    };
    let radius = |radius: Option<gpui_kit::AbsoluteLength>| {
        radius
            .map(|radius| radius.to_pixels(rem) + RING)
            .unwrap_or_default()
    };
    // An absolute child is placed inside its parent's border, so the offsets
    // have to reach across it.
    div()
        .absolute()
        .top(border(style.border_widths.top))
        .right(border(style.border_widths.right))
        .bottom(border(style.border_widths.bottom))
        .left(border(style.border_widths.left))
        .rounded_tl(radius(style.corner_radii.top_left))
        .rounded_tr(radius(style.corner_radii.top_right))
        .rounded_bl(radius(style.corner_radii.bottom_left))
        .rounded_br(radius(style.corner_radii.bottom_right))
        .border(RING)
        .border_color(color)
}

impl RenderOnce for Pressable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window
            .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        // Only for the keyboard: a ring after every click would be noise.
        let ring = (focus.is_focused(window) && window.last_input_was_keyboard()).then(|| {
            let color = self.ring.unwrap_or(cx.palette().primary);
            focus_ring(&self.style, color, window)
        });

        BaseButton::new(self.id)
            .track_focus(&focus)
            .disabled(self.disabled)
            .refine_style(&self.style)
            .when(!self.disabled, |this| this.cursor_pointer())
            .when_some(self.hover, |this, style| this.hover(|_| style))
            .when_some(self.label, |this, label| this.accessibility_label(label))
            .when_some(self.toggled, |this, toggled| {
                this.aria_toggled(if toggled {
                    Toggled::True
                } else {
                    Toggled::False
                })
            })
            .when_some(self.expanded, |this, expanded| this.aria_expanded(expanded))
            .when_some(self.tooltip, |this, tooltip| this.soft_tooltip(tooltip))
            .when_some(self.on_press, |this, on_press| {
                this.on_click(move |_, window, cx| on_press(window, cx))
            })
            .children(self.children)
            .children(ring)
    }
}
