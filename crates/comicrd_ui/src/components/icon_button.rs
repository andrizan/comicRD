//! The button that is only an icon.

use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Hsla, Pixels, SharedString, Window, transparent_black};

use super::{PressHandler, Pressable};
use crate::{
    AppIcon, PaletteExt as _, shadow,
    tokens::{radius, size},
};

#[derive(Clone, Copy, Default, PartialEq)]
enum Look {
    #[default]
    Outline,
    Filled,
    Primary,
    Ghost,
}

/// A square icon button. Its tooltip is also its spoken name.
#[derive(IntoElement)]
pub struct SoftIconButton {
    base: Pressable,
    icon: AppIcon,
    look: Look,
    side: Pixels,
    icon_size: Pixels,
    round: bool,
    color: Option<Hsla>,
    disabled: bool,
}

impl SoftIconButton {
    pub fn new(id: impl Into<ElementId>, icon: AppIcon, tooltip: impl Into<SharedString>) -> Self {
        let tooltip = tooltip.into();
        Self {
            base: Pressable::new(id).label(tooltip.clone()).tooltip(tooltip),
            icon,
            look: Look::default(),
            side: size::control(),
            icon_size: size::ICON,
            round: false,
            color: None,
            disabled: false,
        }
    }

    /// Soft accent background with accent ink.
    pub fn filled(mut self) -> Self {
        self.look = Look::Filled;
        self
    }

    /// Solid accent background.
    pub fn primary(mut self) -> Self {
        self.look = Look::Primary;
        self
    }

    /// No surface and no hairline.
    pub fn ghost(mut self) -> Self {
        self.look = Look::Ghost;
        self
    }

    /// The side of the square.
    pub fn size(mut self, side: Pixels) -> Self {
        self.side = side;
        self
    }

    pub fn icon_size(mut self, icon_size: Pixels) -> Self {
        self.icon_size = icon_size;
        self
    }

    /// A circle instead of a square, in a style that has circles.
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    /// Tints the icon of an outline or ghost button.
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// Announces the button as a toggle.
    pub fn toggled(mut self, toggled: bool) -> Self {
        self.base = self.base.toggled(toggled);
        self
    }

    /// Ignores presses. The look stays, as in the design: a disabled icon
    /// button is one whose moment has not come, not one that is unavailable.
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

impl RenderOnce for SoftIconButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let tint = self.color.unwrap_or(palette.muted_foreground);
        let (fill, ink) = match self.look {
            Look::Primary => (palette.primary, palette.primary_foreground),
            Look::Filled => (palette.secondary, palette.secondary_foreground),
            Look::Outline => (palette.card, tint),
            Look::Ghost => (transparent_black(), tint),
        };
        self.base
            .disabled(self.disabled)
            .flex_none()
            .size(self.side)
            .rounded(if self.round {
                radius::round(self.side)
            } else {
                radius::control()
            })
            .bg(fill)
            .when(self.look == Look::Outline, |this| {
                this.border_1().border_color(palette.line)
            })
            .when(self.look == Look::Primary, |this| {
                this.shadow(shadow::control(palette))
            })
            .child(self.icon.draw(self.icon_size, ink))
    }
}
