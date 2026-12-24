//! The labelled button.

use gpui_kit::prelude::*;
use gpui_kit::{
    App, ElementId, FontWeight, Hsla, Pixels, SharedString, Window, div, px, transparent_black,
};

use super::{PressHandler, Pressable};
use crate::{
    AppIcon, PaletteExt as _, TypeStyle, TypeStyled as _, shadow,
    tokens::{radius, size, space},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ButtonVariant {
    /// The one main action.
    Primary,
    /// A second action beside a primary one.
    Soft,
    /// A white surface with a hairline.
    #[default]
    Outline,
    /// Accent ink without a surface.
    Text,
}

/// A 44 px button with a label and an optional icon.
#[derive(IntoElement)]
pub struct SoftButton {
    base: Pressable,
    label: SharedString,
    icon: Option<AppIcon>,
    icon_color: Option<Hsla>,
    variant: ButtonVariant,
    height: Pixels,
    expand: bool,
    pill: bool,
    named: bool,
    disabled: bool,
}

impl SoftButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            base: Pressable::new(id),
            label: label.into(),
            icon: None,
            icon_color: None,
            variant: ButtonVariant::default(),
            height: size::control(),
            expand: false,
            pill: false,
            named: false,
            disabled: false,
        }
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn primary(self) -> Self {
        self.variant(ButtonVariant::Primary)
    }

    pub fn soft(self) -> Self {
        self.variant(ButtonVariant::Soft)
    }

    pub fn text(self) -> Self {
        self.variant(ButtonVariant::Text)
    }

    pub fn icon(mut self, icon: AppIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Tints the icon alone, such as the amber star of an active favourite.
    pub fn icon_color(mut self, color: Hsla) -> Self {
        self.icon_color = Some(color);
        self
    }

    /// From 52 px up the button takes the large type, icon and corners. Lower
    /// than a control it takes smaller type, for a button inside a row.
    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    /// The 52 px call to action.
    pub fn large(self) -> Self {
        self.height(size::control_large())
    }

    /// Fills the width of its parent.
    pub fn expand(mut self) -> Self {
        self.expand = true;
        self
    }

    /// Fully rounded ends.
    pub fn pill(mut self) -> Self {
        self.pill = true;
        self
    }

    /// The name screen readers announce, when the label alone is not enough.
    pub fn semantic_label(mut self, label: impl Into<SharedString>) -> Self {
        self.base = self.base.label(label);
        self.named = true;
        self
    }

    /// Announces the button as a toggle.
    pub fn toggled(mut self, toggled: bool) -> Self {
        self.base = self.base.toggled(toggled);
        self
    }

    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.base = self.base.tooltip(tooltip);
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

    pub(crate) fn opens(mut self, open: bool, toggle: PressHandler) -> Self {
        self.base = self.base.expanded(open).on_press_rc(toggle);
        self
    }
}

impl RenderOnce for SoftButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let faded = |color| {
            if self.disabled {
                palette.disabled(color)
            } else {
                color
            }
        };
        let (fill, ink) = match self.variant {
            ButtonVariant::Primary => (Some(palette.primary), palette.primary_foreground),
            ButtonVariant::Soft => (Some(palette.secondary), palette.secondary_foreground),
            ButtonVariant::Outline => (Some(palette.card), palette.foreground),
            ButtonVariant::Text => (None, palette.secondary_foreground),
        };
        let ink = faded(ink);
        let large = self.height >= size::control_large();
        let small = self.height < size::control();
        let (type_style, icon_size, gap) = if large {
            (TypeStyle::LABEL_LARGE, size::ICON_LARGE, space::MD)
        } else if small {
            (
                TypeStyle::PILL.weight(FontWeight::BOLD),
                size::ICON_SMALL,
                space::SM,
            )
        } else {
            (TypeStyle::LABEL_STRONG, size::ICON, space::SM)
        };
        let padding = match self.variant {
            ButtonVariant::Text => space::XS,
            _ if large => size::ICON_LARGE + space::SM,
            _ if small => px(14.),
            _ => space::XL,
        };
        let corner = if self.pill {
            radius::pill()
        } else if large {
            radius::medium()
        } else {
            radius::control()
        };

        self.base
            .disabled(self.disabled)
            .when(!self.named, |this| this.label(self.label.clone()))
            .flex()
            .items_center()
            .justify_center()
            .gap(gap)
            .h(self.height)
            .px(padding)
            .map(|this| {
                if self.expand {
                    this.w_full()
                } else {
                    this.flex_shrink_0()
                }
            })
            .rounded(corner)
            .bg(fill.map_or(transparent_black(), faded))
            .when(self.variant == ButtonVariant::Primary, |this| {
                this.shadow(shadow::control(palette))
            })
            .when(self.variant == ButtonVariant::Outline, |this| {
                let line = if self.disabled {
                    palette.line.opacity(0.5)
                } else {
                    palette.line
                };
                this.border_1().border_color(line)
            })
            .type_style(type_style)
            .text_color(ink)
            .when_some(self.icon, |this, icon| {
                this.child(icon.draw(icon_size, self.icon_color.map_or(ink, faded)))
            })
            .child(div().min_w_0().truncate().child(self.label))
    }
}
