//! What a list shows when it has nothing to list.

use gpui_kit::prelude::*;
use gpui_kit::{App, SharedString, Window, div, px};

use crate::{
    AppIcon, PaletteExt as _, TypeStyle, TypeStyled as _, pick,
    tokens::{radius, space},
};

/// A centred message, with an icon over it, that fills its parent.
#[derive(IntoElement)]
pub struct EmptyState {
    message: SharedString,
    icon: Option<AppIcon>,
    error: bool,
}

impl EmptyState {
    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            message: message.into(),
            icon: None,
            error: false,
        }
    }

    pub fn icon(mut self, icon: AppIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Something went wrong, as opposed to there being nothing: the message
    /// takes the strong colour and the icon the quiet one.
    pub fn error(mut self) -> Self {
        self.error = true;
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let (fill, ink, text) = if self.error {
            let muted = palette.muted_foreground;
            (palette.muted, muted, palette.foreground)
        } else {
            let ink = palette.secondary_foreground;
            (palette.secondary, ink, palette.muted_foreground)
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .p(space::XXL)
            .gap(space::LG)
            .children(self.icon.map(|icon| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(56.))
                    .rounded(pick(px(18.), radius::icon_box()))
                    .bg(fill)
                    .child(icon.draw(px(24.), ink))
            }))
            .child(
                div()
                    .max_w_full()
                    .type_style(TypeStyle::MESSAGE)
                    .text_center()
                    .text_color(text)
                    .child(self.message),
            )
    }
}
