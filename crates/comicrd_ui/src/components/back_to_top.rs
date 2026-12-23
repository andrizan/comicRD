//! The button that floats over a long list.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, SharedString, Window, div, px};

use super::{PressHandler, Pressable};
use crate::{AppIcon, PaletteExt as _, motion, shadow};

/// A 52 px floating button that fades in and out.
///
/// Keep it in the tree while hidden: that is what lets it fade. Hidden, it
/// takes neither the pointer nor the focus.
#[derive(IntoElement)]
pub struct BackToTopButton {
    id: ElementId,
    tooltip: SharedString,
    visible: bool,
    on_press: Option<PressHandler>,
}

impl BackToTopButton {
    pub fn new(id: impl Into<ElementId>, tooltip: impl Into<SharedString>, visible: bool) -> Self {
        Self {
            id: id.into(),
            tooltip: tooltip.into(),
            visible,
            on_press: None,
        }
    }

    pub fn on_press(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_press = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for BackToTopButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let opacity = motion::progress(
            (self.id.clone(), "opacity"),
            self.visible,
            motion::FAST,
            window,
            cx,
        );
        if opacity == 0. {
            return div().size(px(52.)).into_any_element();
        }
        let icon = AppIcon::ArrowUp.draw(px(24.), palette.secondary_foreground);
        let surface = |this: Pressable| {
            this.size(px(52.))
                .rounded(px(8.))
                .border_1()
                .border_color(palette.border)
                .bg(palette.background)
                .shadow(shadow::floating(palette))
                .opacity(opacity)
        };
        let button = Pressable::new(self.id)
            .label(self.tooltip.clone())
            .tooltip(self.tooltip)
            .disabled(!self.visible)
            .when_some(self.on_press, |this, on_press| this.on_press_rc(on_press))
            .hover(|this| this.bg(palette.secondary));
        surface(button).child(icon).into_any_element()
    }
}
