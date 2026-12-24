//! Titles of pages and sections.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, Window, div};

use super::SpacedText;
use crate::{PaletteExt as _, TypeStyle, TypeStyled as _, tokens::space};

/// A heading of `level` in `style`, announced as one to screen readers.
fn heading(title: SharedString, style: TypeStyle, level: usize, cx: &App) -> impl IntoElement {
    div()
        .id((ElementId::from("heading"), title.clone()))
        .test_support()
        .role(Role::Heading)
        .aria_level(level)
        .aria_label(title.clone())
        .type_style(style)
        .text_color(cx.palette().foreground)
        .child(SpacedText::new(title, style.letter_spacing))
}

/// The title of a page over a muted line.
#[derive(IntoElement)]
pub struct PageHeading {
    title: SharedString,
    subtitle: Option<AnyElement>,
}

impl PageHeading {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            subtitle: None,
        }
    }

    /// Text or a row of elements; it inherits the muted style.
    pub fn subtitle(mut self, subtitle: impl IntoElement) -> Self {
        self.subtitle = Some(subtitle.into_any_element());
        self
    }
}

impl RenderOnce for PageHeading {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(space::XS)
            .child(heading(self.title, TypeStyle::page_title(), 1, cx))
            .children(self.subtitle.map(|subtitle| {
                div()
                    .type_style(TypeStyle::BODY)
                    .text_color(cx.palette().muted_foreground)
                    .child(subtitle)
            }))
    }
}

/// The title of a section.
#[derive(IntoElement)]
pub struct SectionHeading {
    title: SharedString,
    style: TypeStyle,
}

impl SectionHeading {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            style: TypeStyle::SECTION,
        }
    }

    /// Another role than [`TypeStyle::SECTION`], such as `HEADING`.
    pub fn style(mut self, style: TypeStyle) -> Self {
        self.style = style;
        self
    }
}

impl RenderOnce for SectionHeading {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        heading(self.title, self.style, 2, cx)
    }
}
