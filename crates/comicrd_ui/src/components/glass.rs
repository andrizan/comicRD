//! Dark bars and panels that float over the canvas.
//!
//! They look the same in both modes, because what is under them does: every
//! colour here comes from [`crate::READER`].

use gpui_kit::base::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BoxShadow, ElementId, Hsla, Pixels, SharedString, StyleRefinement, Window,
    div, px, transparent_black,
};

use super::Pressable;
use crate::{
    AppIcon, READER, TypeStyle, TypeStyled as _, shadow,
    tokens::{radius, size, space},
};

/// A floating surface. Style it like a `div`.
///
/// The fill is nearly opaque instead of blurring what is behind it: a blur
/// would be computed again for every frame of a scroll.
#[derive(IntoElement)]
pub struct GlassPanel {
    style: StyleRefinement,
    fill: Hsla,
    radius: Pixels,
    shadow: Vec<BoxShadow>,
    children: Vec<AnyElement>,
}

impl GlassPanel {
    /// A bar of controls: a pill as long as it is 52 px high or less.
    pub fn pill() -> Self {
        Self {
            style: StyleRefinement::default(),
            fill: READER.glass,
            radius: px(26.),
            shadow: shadow::glass(),
            children: Vec::new(),
        }
    }

    /// A panel of settings: more opaque, rounder and higher up.
    pub fn elevated() -> Self {
        Self {
            fill: READER.panel,
            radius: radius::LARGE,
            shadow: shadow::glass_panel(),
            ..Self::pill()
        }
    }

    pub fn radius(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }
}

impl Styled for GlassPanel {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for GlassPanel {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for GlassPanel {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .bg(self.fill)
            .rounded(self.radius)
            .border_1()
            .border_color(READER.line)
            .shadow(self.shadow)
            .text_color(READER.text)
            .refine_style(&self.style)
            .children(self.children)
    }
}

/// A 44 px round icon button on glass.
#[derive(IntoElement)]
pub struct GlassIconButton {
    base: Pressable,
    icon: AppIcon,
    icon_size: Pixels,
    filled: bool,
    active: bool,
    disabled: bool,
}

impl GlassIconButton {
    /// The tooltip is also the spoken name.
    pub fn new(id: impl Into<ElementId>, icon: AppIcon, tooltip: impl Into<SharedString>) -> Self {
        let tooltip = tooltip.into();
        Self {
            base: Pressable::new(id).label(tooltip.clone()).tooltip(tooltip),
            icon,
            icon_size: size::ICON,
            filled: false,
            active: false,
            disabled: false,
        }
    }

    pub fn icon_size(mut self, icon_size: Pixels) -> Self {
        self.icon_size = icon_size;
        self
    }

    /// A faint fill at rest, for the buttons at the ends of a bar.
    pub fn filled(mut self) -> Self {
        self.filled = true;
        self
    }

    /// Whether what the button controls is on.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self.base = self.base.toggled(active);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_press(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.base = self.base.on_press(handler);
        self
    }
}

impl RenderOnce for GlassIconButton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (fill, hover) = match (self.active, self.filled) {
            (true, _) => (READER.accent_soft, READER.accent_soft),
            (false, true) => (READER.fill, READER.fill_hover),
            (false, false) => (transparent_black(), READER.fill),
        };
        let ink = if self.active {
            READER.accent_ink
        } else if self.disabled {
            READER.text.opacity(0.35)
        } else {
            READER.text
        };
        self.base
            .disabled(self.disabled)
            .ring_color(READER.accent)
            .flex_none()
            .size(size::CONTROL)
            .rounded(radius::PILL)
            .bg(fill)
            .hover(|this| this.bg(hover))
            .child(self.icon.draw(self.icon_size, ink))
    }
}

/// How much of what a [`GlassButton`] stands for is on.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Marked {
    #[default]
    None,
    /// An amber dot on the icon.
    Some,
    /// The whole button in amber.
    All,
}

/// A 44 px labelled button on glass that opens a panel.
#[derive(IntoElement)]
pub struct GlassButton {
    base: Pressable,
    label: SharedString,
    icon: AppIcon,
    show_label: bool,
    active: bool,
    marked: Marked,
}

impl GlassButton {
    pub fn new(id: impl Into<ElementId>, icon: AppIcon, label: impl Into<SharedString>) -> Self {
        Self {
            base: Pressable::new(id),
            label: label.into(),
            icon,
            show_label: true,
            active: false,
            marked: Marked::default(),
        }
    }

    /// Where there is no room, the label becomes the tooltip.
    pub fn show_label(mut self, show_label: bool) -> Self {
        self.show_label = show_label;
        self
    }

    /// Whether the panel is open.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn marked(mut self, marked: Marked) -> Self {
        self.marked = marked;
        self
    }

    pub fn on_press(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.base = self.base.on_press(handler);
        self
    }
}

impl RenderOnce for GlassButton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (fill, hover, ink) = if self.marked == Marked::All {
            (READER.amber, READER.amber, READER.amber_ink)
        } else if self.active {
            (READER.accent_soft, READER.accent_soft, READER.accent_ink)
        } else {
            (transparent_black(), READER.fill, READER.text)
        };
        let dot = (self.marked == Marked::Some).then(|| {
            div()
                .absolute()
                .top(px(-3.))
                .right(px(-4.))
                .size(px(9.))
                .rounded(radius::PILL)
                .bg(READER.amber)
                .border_2()
                .border_color(READER.glass)
        });
        self.base
            .label(self.label.clone())
            .toggled(self.active)
            .when(!self.show_label, |this| this.tooltip(self.label.clone()))
            .ring_color(READER.accent)
            .flex()
            .flex_none()
            .items_center()
            .gap(space::SM)
            .h(size::CONTROL)
            // Two pixels more than the padding in the design, which counts
            // the invisible border its focus ring is drawn on.
            .px(if self.show_label { size::ICON } else { px(15.) })
            .rounded(radius::MEDIUM)
            .bg(fill)
            .hover(|this| this.bg(hover))
            .type_style(TypeStyle::LABEL_STRONG)
            .whitespace_nowrap()
            .text_color(ink)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(self.icon.draw(size::ICON, ink))
                    .children(dot),
            )
            .when(self.show_label, |this| this.child(self.label))
    }
}
