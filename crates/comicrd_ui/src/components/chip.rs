//! The filter chip.

use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, FontWeight, SharedString, Window, div, px};

use super::Pressable;
use crate::{
    PaletteExt as _, TypeStyle, TypeStyled as _,
    tokens::{radius, size, space},
};

/// A full-pill filter with an optional count; selected, it takes the accent.
#[derive(IntoElement)]
pub struct SoftChip {
    base: Pressable,
    label: SharedString,
    count: Option<usize>,
    selected: bool,
}

impl SoftChip {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            base: Pressable::new(id),
            label: label.into(),
            count: None,
            selected: false,
        }
    }

    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn on_press(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.base = self.base.on_press(handler);
        self
    }
}

impl RenderOnce for SoftChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let (type_style, ink, count_ink) = if self.selected {
            let ink = palette.primary_foreground;
            (TypeStyle::LABEL_STRONG, ink, ink)
        } else {
            let muted = palette.muted_foreground;
            (TypeStyle::LABEL, palette.foreground, muted)
        };
        let name = match self.count {
            Some(count) => format!("{} {count}", self.label).into(),
            None => self.label.clone(),
        };
        self.base
            .label(name)
            .toggled(self.selected)
            .flex()
            .flex_none()
            .items_center()
            .gap(space::SM)
            .h(size::CONTROL)
            .px(px(18.))
            .rounded(radius::PILL)
            .map(|this| {
                if self.selected {
                    this.bg(palette.primary)
                } else {
                    this.bg(palette.card).border_1().border_color(palette.line)
                }
            })
            .type_style(type_style)
            .whitespace_nowrap()
            .text_color(ink)
            .child(self.label)
            .children(self.count.map(|count| {
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(count_ink)
                    .child(count.to_string())
            }))
    }
}
