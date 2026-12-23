//! One line of the chapter list.

use comicrd_ui::{
    AppIcon, BadgeTone, MenuItem, MenuState, PaletteExt as _, SoftBadge, SoftButton,
    SoftIconButton, SoftMenu, SoftProgressBar, TypeStyle, TypeStyled as _, tokens::radius,
};
use gpui_kit::{base::TestSupportExt as _, prelude::*, *};
use jiff::ZonedDateTime;

use super::{model::is_being_read, store::ComicStore};
use crate::{
    format,
    i18n::Strings,
    services::{ServicesExt as _, model::RawChapter},
};

/// Height of a row with the gap under it.
pub const HEIGHT: f32 = 72.;
/// The gap, which the list draws.
pub const GAP: f32 = 4.;

#[derive(IntoElement)]
pub struct ChapterRow {
    pub store: Entity<ComicStore>,
    pub chapter: RawChapter,
    pub bookmarked: bool,
    /// The chapter "Continue" opens: it stands out and has a button.
    pub current: bool,
    /// Ticked or not, in selection mode.
    pub selected: Option<bool>,
}

/// The number in the box: the place in the reading order.
fn number(chapter: &RawChapter) -> String {
    if chapter.chapter_index > 0 {
        chapter.chapter_index.to_string()
    } else {
        "·".to_string()
    }
}

fn facts(chapter: &RawChapter, text: &Strings) -> String {
    let mut facts = Vec::new();
    if let Ok(pages @ 1..) = usize::try_from(chapter.page_count) {
        facts.push((text.pages_count_template)(pages));
    }
    if chapter.date_modified > 0 {
        facts.push(format::date(chapter.date_modified));
    }
    if chapter.size_bytes > 0 {
        facts.push(format::bytes(chapter.size_bytes));
    }
    facts.join(" · ")
}

/// The page last seen, counted from 1, and how many there are.
fn place(chapter: &RawChapter) -> (usize, usize) {
    let total = if chapter.total_pages > 0 {
        chapter.total_pages
    } else {
        chapter.page_count
    };
    let total = usize::try_from(total).unwrap_or_default();
    let page = usize::try_from(chapter.last_page + 1).unwrap_or_default();
    (if total == 0 { 0 } else { page.clamp(1, total) }, total)
}

impl ChapterRow {
    fn status(&self, current: bool, text: &Strings, cx: &App) -> AnyElement {
        let palette = *cx.palette();
        let chapter = &self.chapter;
        let word = |color: Hsla, weight: FontWeight, word: &'static str| {
            div()
                .type_style(TypeStyle::PILL.weight(weight))
                .text_color(color)
                .child(word)
        };
        let resume = || {
            let (store, path) = (self.store.clone(), chapter.source_path.clone());
            SoftButton::new("resume", text.continue_reading)
                .primary()
                .on_press(move |_, cx| {
                    store.update(cx, |store, cx| store.open(path.clone(), cx));
                    cx.stop_propagation();
                })
        };
        if is_being_read(chapter) {
            let (page, total) = place(chapter);
            let share = if total == 0 {
                0.
            } else {
                page as f32 / total as f32
            };
            return div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(px(6.))
                        .child(
                            div()
                                .type_style(TypeStyle::new(13., 18., FontWeight::BOLD))
                                .text_color(palette.secondary_foreground)
                                .child((text.page_of_template)(page, total)),
                        )
                        .child(
                            div().w(px(96.)).child(
                                SoftProgressBar::new(share)
                                    .when(current, |bar| bar.track_color(palette.card)),
                            ),
                        ),
                )
                .when(current, |this| this.child(resume()))
                .into_any_element();
        }
        if chapter.is_read {
            return div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(AppIcon::Check.draw(px(16.), palette.success))
                .child(word(palette.success, FontWeight::BOLD, text.finished))
                .into_any_element();
        }
        if current {
            // Reading picks up here though nothing of it was read yet.
            return resume().into_any_element();
        }
        if format::local_day(chapter.date_modified) == Some(ZonedDateTime::now().date()) {
            return SoftBadge::new(text.new_badge)
                .tone(BadgeTone::Amber)
                .into_any_element();
        }
        word(palette.muted_foreground, FontWeight::SEMIBOLD, text.unread).into_any_element()
    }

    /// The box at the start of a row: its number, or its tick.
    fn mark(&self, current: bool, cx: &App) -> Div {
        let palette = *cx.palette();
        let tile = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(44.))
            .rounded(px(14.));
        if let Some(selected) = self.selected {
            return if selected {
                tile.bg(palette.primary)
                    .child(AppIcon::Check.draw(px(20.), palette.primary_foreground))
            } else {
                tile.bg(palette.card)
                    .border(px(1.5))
                    .border_color(palette.border)
            };
        }
        let number = number(&self.chapter);
        let size = if number.chars().count() > 3 { 12. } else { 15. };
        let (fill, ink) = if current {
            (palette.card, palette.secondary_foreground)
        } else {
            (palette.muted, palette.muted_foreground)
        };
        tile.bg(fill)
            .type_style(TypeStyle::new(size, size * 1.26, FontWeight::EXTRA_BOLD))
            .text_color(ink)
            .child(number)
    }
}

fn menu_items(
    store: Entity<ComicStore>,
    chapter: RawChapter,
) -> impl FnOnce(&mut Window, &mut App) -> Vec<MenuItem> + 'static {
    move |_, cx| {
        let text = cx.strings();
        let mark = |is_read: bool| {
            let (store, path) = (store.clone(), chapter.source_path.clone());
            move |_: &mut Window, cx: &mut App| {
                store.update(cx, |store, cx| store.mark(vec![path.clone()], is_read, cx));
            }
        };
        let mut items = Vec::new();
        if !chapter.is_read {
            items.push(MenuItem::new(text.mark_as_read, mark(true)).icon(AppIcon::CircleCheck));
        }
        if chapter.is_read || chapter.last_page > 0 {
            items.push(MenuItem::new(text.mark_as_unread, mark(false)).icon(AppIcon::Restart));
        }
        if chapter.chapter_index > 1 {
            let (store, path) = (store.clone(), chapter.source_path.clone());
            items.push(
                MenuItem::new(text.mark_previous_as_read, move |_, cx| {
                    store.update(cx, |store, cx| store.mark_previous_read(&path, cx));
                })
                .icon(AppIcon::ListChecks),
            );
        }
        items
    }
}

impl RenderOnce for ChapterRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::from(SharedString::from(format!(
            "chapter:{}",
            self.chapter.source_path
        )));
        let menu = window.use_keyed_state((id.clone(), "menu"), cx, |_, cx| MenuState::new(cx));
        let focus = window
            .use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let (text, palette) = (cx.strings(), *cx.palette());
        let selecting = self.selected.is_some();
        let current = self.current && !selecting;
        let status = self.status(current, text, cx);
        let mark = self.mark(current, cx);
        let facts = facts(&self.chapter, text);
        let Self {
            store,
            chapter,
            bookmarked,
            ..
        } = self;

        let press = {
            let (store, path) = (store.clone(), chapter.source_path.clone());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                store.update(cx, |store, cx| {
                    if selecting {
                        store.toggle_selected(&path, cx);
                    } else {
                        store.open(path.clone(), cx);
                    }
                });
            }
        };
        let toggle_bookmark = {
            let (store, path) = (store.clone(), chapter.source_path.clone());
            move |_: &mut Window, cx: &mut App| {
                store.update(cx, |store, cx| store.toggle_bookmark(path.clone(), cx));
                cx.stop_propagation();
            }
        };
        let (label, color) = if bookmarked {
            (text.remove_bookmark, palette.star)
        } else {
            (text.add_bookmark, palette.muted_foreground)
        };
        let fill = if current {
            palette.secondary
        } else {
            transparent_black()
        };
        let hover = if current {
            palette.secondary
        } else {
            palette.muted
        };
        div()
            .id(id)
            .test_support()
            .track_focus(&focus.tab_stop(true))
            .role(Role::Button)
            .aria_label(chapter.title.clone())
            .h(px(HEIGHT - GAP))
            .pl(px(10.5))
            .pr(px(6.5))
            .flex()
            .items_center()
            .gap_4()
            .rounded(radius::MEDIUM)
            .border(px(1.5))
            .border_color(if focused {
                palette.primary
            } else {
                transparent_black()
            })
            .bg(fill)
            .hover(move |style| style.bg(hover))
            .cursor_pointer()
            .on_click(press)
            .when(!selecting, |this| {
                let menu = menu.clone();
                this.on_mouse_down(MouseButton::Right, move |_, window, cx| {
                    menu.update(cx, |menu, cx| menu.open(window, cx));
                })
            })
            .child(mark)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .type_style(TypeStyle::new(15., 22., FontWeight::BOLD))
                            .text_color(palette.foreground)
                            .child(chapter.title.clone()),
                    )
                    .when(!facts.is_empty(), |this| {
                        this.child(
                            div()
                                .truncate()
                                .type_style(TypeStyle::SMALL)
                                .text_color(palette.muted_foreground)
                                .child(facts),
                        )
                    }),
            )
            .child(div().flex_none().child(status))
            .when(!selecting, |this| {
                this.child(
                    div()
                        .id("actions")
                        .flex()
                        .flex_none()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            SoftIconButton::new("bookmark", AppIcon::Bookmark, label)
                                .ghost()
                                .round()
                                .color(color)
                                .toggled(bookmarked)
                                .on_press(toggle_bookmark),
                        )
                        .child(
                            SoftMenu::new(
                                "chapter-menu",
                                SoftIconButton::new("more", AppIcon::More, text.chapter_actions)
                                    .ghost()
                                    .round(),
                            )
                            .state(&menu)
                            .anchor(Anchor::TopRight)
                            .items(menu_items(store, chapter)),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{RawChapter, facts, number, place};
    use crate::i18n::EN;

    fn chapter() -> RawChapter {
        RawChapter {
            title: "Chapter 4".to_string(),
            chapter_index: 4,
            source_path: "/lib/A/Chapter 4".to_string(),
            source_type: "folder".to_string(),
            date_modified: 0,
            page_count: 20,
            is_read: false,
            last_page: 0,
            total_pages: 0,
            size_bytes: 0,
            progress_updated_at: 0,
        }
    }

    #[test]
    fn the_page_shown_is_the_one_after_the_last_index_and_stays_in_the_chapter() {
        let mut chapter = chapter();
        chapter.last_page = 7;
        assert_eq!(place(&chapter), (8, 20));
        // Pages were removed since.
        chapter.total_pages = 5;
        assert_eq!(place(&chapter), (5, 5));
        chapter.total_pages = 0;
        chapter.page_count = 0;
        assert_eq!(place(&chapter), (0, 0));
    }

    #[test]
    fn unknown_facts_are_left_out() {
        let mut chapter = chapter();
        assert_eq!(facts(&chapter, &EN), "20 pages");
        chapter.page_count = 0;
        assert_eq!(facts(&chapter, &EN), "");
        chapter.size_bytes = 2048;
        assert_eq!(facts(&chapter, &EN), "2.0 KB");
        chapter.chapter_index = 0;
        assert_eq!(number(&chapter), "·");
    }
}
