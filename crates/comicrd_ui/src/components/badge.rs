//! Small facts about something: a status badge and a neutral pill.

use gpui_kit::prelude::*;
use gpui_kit::{App, SharedString, Window, div, px};

use crate::{
    AppIcon, PaletteExt as _, Style, TypeStyle, TypeStyled as _, style,
    tokens::{radius, space},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BadgeTone {
    Amber,
    Success,
    Accent,
    #[default]
    Neutral,
}

/// A 24 px status badge.
#[derive(IntoElement)]
pub struct SoftBadge {
    label: SharedString,
    tone: BadgeTone,
    icon: Option<AppIcon>,
}

impl SoftBadge {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            tone: BadgeTone::default(),
            icon: None,
        }
    }

    pub fn tone(mut self, tone: BadgeTone) -> Self {
        self.tone = tone;
        self
    }

    pub fn icon(mut self, icon: AppIcon) -> Self {
        self.icon = Some(icon);
        self
    }
}

impl RenderOnce for SoftBadge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let (fill, ink) = match self.tone {
            BadgeTone::Amber => (palette.badge_new, palette.badge_new_foreground),
            BadgeTone::Success => (palette.success_soft, palette.success),
            BadgeTone::Accent => (palette.secondary, palette.secondary_foreground),
            BadgeTone::Neutral => (palette.muted, palette.muted_foreground),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(2.))
            .rounded(radius::tag())
            .bg(fill)
            .type_style(TypeStyle::BADGE)
            .whitespace_nowrap()
            .text_color(ink)
            .children(self.icon.map(|icon| icon.draw(px(12.), ink)))
            .child(self.label)
    }
}

/// A passive fact, such as a count or a format.
#[derive(IntoElement)]
pub struct SoftPill {
    label: SharedString,
    icon: Option<AppIcon>,
}

impl SoftPill {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            icon: None,
        }
    }

    pub fn icon(mut self, icon: AppIcon) -> Self {
        self.icon = Some(icon);
        self
    }
}

impl RenderOnce for SoftPill {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .rounded(radius::tag())
            .map(|this| match style() {
                Style::Soft => this
                    .h(space::XL + space::MD)
                    .px(px(14.))
                    .bg(palette.card)
                    .border_1()
                    .border_color(palette.line),
                Style::Graphite => this.h(px(26.)).px(px(9.)).bg(palette.muted),
            })
            .type_style(TypeStyle::PILL)
            .whitespace_nowrap()
            .text_color(palette.muted_foreground)
            .children(
                self.icon
                    .map(|icon| icon.draw(px(14.), palette.muted_foreground)),
            )
            .child(self.label)
    }
}
