//! Dark bars and panels that float over the canvas.
//!
//! They look the same in light and dark, because what is under them does:
//! every colour here comes from [`crate::reader_palette`].

use gpui_kit::base::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BoxShadow, ElementId, Hsla, Pixels, SharedString, StyleRefinement, Window,
    div, px, transparent_black,
};

use super::Pressable;
use crate::{
    AppIcon, Style, TypeStyle, TypeStyled as _, pick, reader_palette, shadow, style,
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
    /// A bar of controls: with round ends as long as it is 52 px high or less.
    pub fn pill() -> Self {
        Self {
            style: StyleRefinement::default(),
            fill: reader_palette().glass,
            radius: pick(px(26.), radius::card()),
            shadow: shadow::glass(),
            children: Vec::new(),
        }
    }

    /// A panel of settings: more opaque, rounder and higher up.
    pub fn elevated() -> Self {
        Self {
            fill: reader_palette().panel,
            radius: radius::large(),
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
            .when(style() == Style::Soft, |this| {
                this.border_1().border_color(reader_palette().line)
            })
            .shadow(self.shadow)
            .text_color(reader_palette().text)
            .refine_style(&self.style)
            .children(self.children)
    }
}

/// An icon button on glass, round where the style has circles.
#[derive(IntoElement)]
pub struct GlassIconButton {
    base: Pressable,
    icon: AppIcon,
    icon_size: Pixels,
    side: Pixels,
    filled: bool,
    active: bool,
    marked: Marked,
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
            side: size::control(),
            filled: false,
            active: false,
            marked: Marked::default(),
            disabled: false,
        }
    }

    /// A smaller button with a smaller icon, for a tight bar.
    pub fn small(mut self) -> Self {
        self.side = size::CONTROL_SMALL;
        self.icon_size = size::ICON_SMALL;
        self
    }

    /// How much of what the button stands for is on.
    pub fn marked(mut self, marked: Marked) -> Self {
        self.marked = marked;
        self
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
        let palette = reader_palette();
        let all = self.marked == Marked::All;
        let (fill, hover) = match (self.active, self.filled) {
            _ if all => (palette.amber, palette.amber),
            (true, _) => (palette.accent_soft, palette.accent_soft),
            (false, true) => (palette.fill, palette.fill_hover),
            (false, false) => (transparent_black(), palette.fill),
        };
        let ink = if all {
            palette.amber_ink
        } else if self.marked == Marked::Icon {
            palette.amber
        } else if self.active {
            palette.accent_ink
        } else if self.disabled {
            palette.icon.opacity(0.35)
        } else {
            palette.icon
        };
        self.base
            .disabled(self.disabled)
            .ring_color(palette.accent)
            .flex_none()
            .size(self.side)
            .rounded(radius::pill())
            .bg(fill)
            .hover(|this| this.bg(hover))
            .child(self.icon.draw(self.icon_size, ink))
            .when(self.marked.has_dot(), |this| {
                this.child(
                    div()
                        .absolute()
                        .top(px(5.))
                        .right(px(5.))
                        .size(px(12.))
                        .rounded_full()
                        .bg(palette.amber)
                        .border_2()
                        .border_color(palette.glass),
                )
            })
    }
}

/// How much of what a button on glass stands for is on.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Marked {
    #[default]
    None,
    /// An amber dot on the icon.
    Some,
    /// The dot, and the icon in amber: what the icon shows is among it.
    Icon,
    /// The whole button in amber.
    All,
}

impl Marked {
    fn has_dot(self) -> bool {
        matches!(self, Self::Some | Self::Icon)
    }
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
            (
                reader_palette().amber,
                reader_palette().amber,
                reader_palette().amber_ink,
            )
        } else if self.active {
            (
                reader_palette().accent_soft,
                reader_palette().accent_soft,
                reader_palette().accent_ink,
            )
        } else {
            (
                transparent_black(),
                reader_palette().fill,
                reader_palette().text,
            )
        };
        let dot = self.marked.has_dot().then(|| {
            div()
                .absolute()
                .top(px(-3.))
                .right(px(-4.))
                .size(px(9.))
                .rounded(radius::pill())
                .bg(reader_palette().amber)
                .border_2()
                .border_color(reader_palette().glass)
        });
        let icon_ink = if self.marked == Marked::Icon {
            reader_palette().amber
        } else {
            ink
        };
        self.base
            .label(self.label.clone())
            .toggled(self.active)
            .when(!self.show_label, |this| this.tooltip(self.label.clone()))
            .ring_color(reader_palette().accent)
            .flex()
            .flex_none()
            .items_center()
            .gap(space::SM)
            .h(size::control())
            // Two pixels more than the padding in the design, which counts
            // the invisible border its focus ring is drawn on.
            .px(if self.show_label { size::ICON } else { px(15.) })
            .rounded(radius::medium())
            .bg(fill)
            .hover(|this| this.bg(hover))
            .type_style(TypeStyle::LABEL_STRONG)
            .whitespace_nowrap()
            .text_color(ink)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(self.icon.draw(size::ICON, icon_ink))
                    .children(dot),
            )
            .when(self.show_label, |this| this.child(self.label))
    }
}
