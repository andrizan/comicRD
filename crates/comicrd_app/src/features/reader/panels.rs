//! The two panels under the top bar: how pages are shown, and what is marked.

use comicrd_ui::{
    AppIcon, GlassPanel, Pressable, READER, SoftSlider, SoftSwitch, SpacedText, TypeStyle,
    TypeStyled as _,
};
use gpui_kit::{prelude::*, *};

use super::{marks::Marks, session::ChapterInfo};
use crate::{
    prefs::{PAGE_GAP_RANGE, Prefs, ZOOM_RANGE},
    services::ServicesExt as _,
};

fn title(title: &'static str) -> Div {
    div()
        .text_color(READER.text)
        .child(SpacedText::new(title, TypeStyle::PANEL.letter_spacing).type_style(TypeStyle::PANEL))
}

fn divider() -> Div {
    div().h(px(1.)).my(px(14.)).bg(READER.line)
}

fn slider(
    id: &'static str,
    label: &'static str,
    shown: String,
    value: f32,
    (min, max): (f32, f32),
    step: f32,
    store: fn(&mut Prefs, f32),
) -> Div {
    div()
        .child(
            div()
                .flex()
                .justify_between()
                .type_style(TypeStyle::BODY.weight(FontWeight::BOLD))
                .text_color(READER.text)
                .child(label)
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(READER.muted)
                        .child(shown),
                ),
        )
        .child(
            SoftSlider::new(id, label, value)
                .range(min, max)
                .step(step)
                .on_glass()
                .on_change(move |value, _, cx| cx.update_prefs(|prefs| store(prefs, value))),
        )
}

/// A switch whose whole row can be pressed.
fn switch(
    id: &'static str,
    label: &'static str,
    description: &'static str,
    on: bool,
    store: fn(&mut Prefs, bool),
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_3()
        .min_h(px(56.))
        .cursor_pointer()
        .on_click(move |_, _, cx| cx.update_prefs(|prefs| store(prefs, !on)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .type_style(TypeStyle::BODY.weight(FontWeight::BOLD))
                        .text_color(READER.text)
                        .child(label),
                )
                .child(
                    div()
                        .type_style(TypeStyle::SMALL)
                        .text_color(READER.muted)
                        .child(description),
                ),
        )
        .child(
            SoftSwitch::new("switch", label, on)
                .on_glass()
                .on_change(move |on, _, cx| {
                    cx.update_prefs(|prefs| store(prefs, on));
                    cx.stop_propagation();
                }),
        )
}

fn key_hint(keys: &'static str, label: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .px_2()
                .py(px(1.))
                .rounded(px(8.))
                .bg(READER.key_fill)
                .type_style(TypeStyle::new(12., 18., FontWeight::BOLD))
                .text_color(READER.text)
                .child(keys),
        )
        .child(
            div()
                .type_style(TypeStyle::SMALL)
                .text_color(READER.muted)
                .child(label),
        )
}

fn panel(width: f32, room: f32) -> GlassPanel {
    GlassPanel::elevated()
        .p_5()
        .w(px((width + 40.).min(room - 48.)))
}

/// Zoom, gap, scrolling and the keys.
pub fn display_panel(room: f32, cx: &App) -> impl IntoElement + use<> {
    let (text, prefs) = (cx.strings(), cx.prefs());
    panel(356., room)
        .child(title(text.display_panel))
        .child(
            slider(
                "zoom",
                text.zoom,
                format!("{:.0}%", prefs.zoom * 100.),
                prefs.zoom,
                ZOOM_RANGE,
                0.05,
                |prefs, zoom| prefs.zoom = zoom,
            )
            .mt(px(14.)),
        )
        .child(slider(
            "page-gap",
            text.page_gap,
            format!("{:.0} px", prefs.page_gap),
            prefs.page_gap,
            PAGE_GAP_RANGE,
            5.,
            |prefs, gap| prefs.page_gap = gap,
        ))
        .child(divider())
        .child(switch(
            "unlimited-scroll",
            text.unlimited_scroll,
            text.unlimited_scroll_description,
            prefs.unlimited_scroll,
            |prefs, on| prefs.unlimited_scroll = on,
        ))
        .child(switch(
            "force-portrait",
            text.force_portrait,
            text.force_portrait_description,
            prefs.force_portrait,
            |prefs, on| prefs.force_portrait = on,
        ))
        .child(divider())
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_x(px(14.))
                .gap_y_2()
                .child(key_hint("Esc", text.key_exit))
                .child(key_hint("↑ ↓", text.key_scroll))
                .child(key_hint("← →", text.key_switch_chapter))
                .child(key_hint("Home / 0", text.key_first_page)),
        )
}

struct MarkRow {
    id: &'static str,
    icon: AppIcon,
    title: &'static str,
    subtitle: String,
    on: bool,
}

impl MarkRow {
    fn draw(self, on_press: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
        let on = self.on;
        let line =
            |style: TypeStyle, color: Hsla| div().truncate().type_style(style).text_color(color);
        Pressable::new(self.id)
            .label(format!("{}. {}", self.title, self.subtitle))
            .toggled(on)
            .ring_color(READER.accent)
            .w_full()
            .min_h(px(68.))
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(14.))
            .py_3()
            .rounded(px(20.))
            .bg(if on {
                READER.amber_soft
            } else {
                transparent_black()
            })
            .hover(move |style| style.bg(if on { READER.amber_soft } else { READER.fill }))
            .on_press(on_press)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(40.))
                    .rounded(px(14.))
                    .bg(if on { READER.amber_box } else { READER.fill })
                    .child(
                        self.icon
                            .draw(px(20.), if on { READER.amber } else { READER.text }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .items_start()
                    .child(
                        line(TypeStyle::BODY.weight(FontWeight::BOLD), READER.text)
                            .max_w_full()
                            .child(self.title),
                    )
                    .child(
                        line(TypeStyle::SMALL, READER.muted)
                            .max_w_full()
                            .child(self.subtitle),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(28.))
                    .rounded_full()
                    .map(|this| {
                        if on {
                            this.bg(READER.amber)
                                .child(AppIcon::Check.draw(px(16.), READER.amber_ink))
                        } else {
                            this.border_2().border_color(READER.ring)
                        }
                    }),
            )
    }
}

/// Bookmark of the page, bookmark of the chapter, and the comic's star.
pub fn mark_panel(
    marks: &Entity<Marks>,
    chapter: &ChapterInfo,
    page: u32,
    room: f32,
    cx: &App,
) -> impl IntoElement + use<> {
    let text = cx.strings();
    let this = marks.read(cx);
    let number = page as usize + 1;
    let act = |action: fn(&mut Marks, u32, &mut Context<Marks>)| {
        let marks = marks.clone();
        move |_: &mut Window, cx: &mut App| marks.update(cx, |marks, cx| action(marks, page, cx))
    };
    let (page_on, chapter_on, star_on) = (
        this.is_page_marked(page),
        this.is_chapter_marked(),
        this.is_favorite(),
    );
    let page_row = MarkRow {
        id: "mark-page",
        icon: AppIcon::Bookmark,
        title: if page_on {
            text.remove_page_bookmark
        } else {
            text.add_page_bookmark
        },
        subtitle: if page_on {
            (text.page_bookmarked_template)(number)
        } else {
            (text.page_not_bookmarked_template)(number)
        },
        on: page_on,
    };
    let chapter_row = MarkRow {
        id: "mark-chapter",
        icon: AppIcon::FolderBookmark,
        title: if chapter_on {
            text.remove_bookmark
        } else {
            text.add_bookmark
        },
        subtitle: if chapter_on {
            (text.chapter_bookmarked_template)(&chapter.title)
        } else {
            (text.chapter_not_bookmarked_template)(&chapter.title)
        },
        on: chapter_on,
    };
    let star_row = MarkRow {
        id: "mark-favorite",
        icon: AppIcon::Star,
        title: if star_on {
            text.remove_favorite
        } else {
            text.add_favorite
        },
        subtitle: if star_on {
            (text.in_favorites_template)(&chapter.comic_title)
        } else {
            (text.not_in_favorites_template)(&chapter.comic_title)
        },
        on: star_on,
    };
    panel(372., room)
        .child(
            div()
                .flex()
                .items_baseline()
                .justify_between()
                .child(title(text.mark_panel))
                .child(
                    div()
                        .type_style(TypeStyle::SMALL)
                        .text_color(READER.muted)
                        .child((text.page_of_template)(number, chapter.pages)),
                ),
        )
        .child(
            div()
                .mt(px(14.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(page_row.draw(act(|marks, page, cx| marks.toggle_page(page, cx))))
                .child(chapter_row.draw(act(|marks, _, cx| marks.toggle_chapter(cx))))
                .child(star_row.draw(act(|marks, _, cx| marks.toggle_favorite(cx)))),
        )
}
