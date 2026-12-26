//! The panels beside the tools: how pages are shown, what is marked, and the
//! keys.

use comicrd_ui::{GlassPanel, TypeStyle, TypeStyled as _, reader_palette, tokens::radius};
use gpui_kit::{base::TestSupportExt as _, prelude::*, *};

use super::super::{marks::Marks, panels, session::ChapterInfo};
use crate::{
    prefs::{AUTO_SCROLL_RANGE, DIM_RANGE, PAGE_GAP_RANGE},
    services::ServicesExt as _,
};

pub fn title(title: &'static str) -> Div {
    div()
        .type_style(TypeStyle::new(15., 22., FontWeight::BOLD))
        .text_color(reader_palette().text)
        .child(title)
}

/// A panel whose content is as high as it is, scrolling where that is higher
/// than the window.
fn frame(height: f32) -> impl Styled + ParentElement + IntoElement {
    div()
        .id("panel")
        .test_support()
        .max_h(px(height))
        .overflow_y_scroll()
        .p_4()
        .flex()
        .flex_col()
        .gap_3()
}

/// The surface of a panel, `width` pixels wide.
pub fn surface(width: f32) -> GlassPanel {
    GlassPanel::elevated().w(px(width)).overflow_hidden()
}

pub fn display(height: f32, cx: &App) -> impl IntoElement + use<> {
    let (text, prefs) = (cx.strings(), cx.prefs());
    frame(height)
        .child(title(text.display_panel))
        .child(panels::slider(
            "page-gap",
            text.page_gap,
            format!("{:.0} px", prefs.page_gap),
            prefs.page_gap,
            PAGE_GAP_RANGE,
            5.,
            |prefs, gap| prefs.page_gap = gap,
        ))
        .child(panels::slider(
            "dim",
            text.dim_pages,
            format!("{:.0}%", prefs.dim * 100.),
            prefs.dim,
            DIM_RANGE,
            0.05,
            |prefs, dim| prefs.dim = dim,
        ))
        .child(panels::slider(
            "speed",
            text.auto_scroll_speed,
            format!("{:.0} {}", prefs.auto_scroll_speed, text.pixels_per_second),
            prefs.auto_scroll_speed,
            AUTO_SCROLL_RANGE,
            10.,
            |prefs, speed| prefs.auto_scroll_speed = speed,
        ))
        .child(panels::switch(
            "unlimited-scroll",
            text.unlimited_scroll,
            text.unlimited_scroll_description,
            prefs.unlimited_scroll,
            |prefs, on| prefs.unlimited_scroll = on,
        ))
}

pub fn mark(
    marks: &Entity<Marks>,
    chapter: &ChapterInfo,
    page: u32,
    height: f32,
    cx: &App,
) -> impl IntoElement + use<> {
    frame(height)
        .child(title(cx.strings().mark_panel))
        .child(panels::mark_rows(marks, chapter, page, cx).gap_1())
}

pub fn shortcuts(height: f32, cx: &App) -> impl IntoElement + use<> {
    let text = cx.strings();
    let rows: [(&'static str, &[&'static str]); 12] = [
        (text.shortcut_scroll, &["↑", "↓", "W", "S"]),
        (text.shortcut_screen, &[text.key_space, "PgUp", "PgDn"]),
        (text.shortcut_chapter, &["←", "→", "[", "]"]),
        (text.shortcut_ends, &["Home", "End"]),
        (text.zoom, &["+", "−"]),
        (text.page_gap, &["<", ">"]),
        (text.auto_scroll, &["P"]),
        (text.chapter_list, &["L"]),
        (text.shortcut_controls, &["X"]),
        (text.fullscreen, &["F", "F11"]),
        (text.shortcut_help, &["?", "H"]),
        (text.shortcut_back, &["Esc"]),
    ];
    let palette = reader_palette();
    let key = |key: &'static str| {
        div()
            .flex()
            .justify_center()
            .min_w(px(26.))
            .px(px(7.))
            .rounded(radius::small())
            .bg(palette.key_fill)
            .type_style(TypeStyle::new(11.5, 24., FontWeight::MEDIUM))
            .figures()
            .text_color(palette.text)
            .child(key)
    };
    frame(height)
        .gap_2()
        .pb(px(10.))
        .child(title(text.keyboard_shortcuts))
        .child(div().flex().flex_col().children(rows.map(|(what, keys)| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .min_h(px(34.))
                .child(
                    div()
                        .min_w_0()
                        .type_style(TypeStyle::new(13., 20., FontWeight::MEDIUM))
                        .text_color(palette.icon)
                        .child(what),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .gap_1()
                        .children(keys.iter().copied().map(key)),
                )
        })))
}
