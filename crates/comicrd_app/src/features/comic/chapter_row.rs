//! One line of the chapter list.

use comicrd_ui::{
    AppIcon, BadgeTone, MenuItem, MenuState, PaletteExt as _, SoftBadge, SoftButton,
    SoftIconButton, SoftMenu, SoftProgressBar, Style, TypeStyle, TypeStyled as _, pick, style,
    tokens::{radius, ring, size},
};
use gpui_kit::{base::TestSupportExt as _, prelude::*, *};
use jiff::ZonedDateTime;

use super::{
    model::{has_own_source, is_being_read},
    store::ComicStore,
};
use crate::{
    deletion::ask_for_chapters,
    format,
    i18n::Strings,
    services::{ServicesExt as _, model::RawChapter},
};

/// Height of a row with the gap under it.
pub fn height() -> f32 {
    pick(72., 44.)
}

/// The gap, which the list draws.
pub fn gap() -> f32 {
    pick(4., 2.)
}

/// From this width on a Graphite row has room for the date and size, and for
/// the bar of a chapter that is being read.
const FACTS_FROM: f32 = 600.;
const BAR_FROM: f32 = 700.;

#[derive(IntoElement)]
pub struct ChapterRow {
    pub store: Entity<ComicStore>,
    pub chapter: RawChapter,
    pub bookmarked: bool,
    /// The chapter "Continue" opens: it stands out and has a button.
    pub current: bool,
    /// Ticked or not, in selection mode.
    pub selected: Option<bool>,
    /// The room it has.
    pub width: f32,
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
    // A Graphite row is one line: the pages show once it is being read.
    if let Ok(pages @ 1..) = usize::try_from(chapter.page_count)
        && style() == Style::Soft
    {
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
    /// The button of the chapter "Continue" opens.
    fn resume(&self, text: &Strings) -> SoftButton {
        let (store, path) = (self.store.clone(), self.chapter.source_path.clone());
        SoftButton::new("resume", text.continue_reading)
            .primary()
            .on_press(move |_, cx| {
                store.update(cx, |store, cx| store.open(path.clone(), cx));
                cx.stop_propagation();
            })
    }

    fn is_new(&self) -> bool {
        format::local_day(self.chapter.date_modified) == Some(ZonedDateTime::now().date())
    }

    fn status(&self, current: bool, text: &Strings, cx: &App) -> AnyElement {
        let palette = *cx.palette();
        let chapter = &self.chapter;
        let word = |color: Hsla, weight: FontWeight, word: &'static str| {
            div()
                .type_style(TypeStyle::PILL.weight(weight))
                .text_color(color)
                .child(word)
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
                .when(current, |this| this.child(self.resume(text)))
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
            return self.resume(text).into_any_element();
        }
        if self.is_new() {
            return SoftBadge::new(text.new_badge)
                .tone(BadgeTone::Amber)
                .into_any_element();
        }
        word(palette.muted_foreground, FontWeight::SEMIBOLD, text.unread).into_any_element()
    }

    /// The same in one line, for a Graphite row. There a chapter that was not
    /// read says so by its title, bold and in the accent.
    fn line_status(&self, current: bool, text: &Strings, cx: &App) -> Div {
        let palette = *cx.palette();
        let status = div().flex().flex_none().items_center();
        let resume = || self.resume(text).height(px(30.));
        if is_being_read(&self.chapter) {
            let (page, total) = place(&self.chapter);
            let share = if total == 0 {
                0.
            } else {
                page as f32 / total as f32
            };
            return status
                .gap_3()
                .when(self.width >= BAR_FROM, |this| {
                    this.child(
                        div().w(px(72.)).child(
                            SoftProgressBar::new(share)
                                .height(px(4.))
                                .track_color(palette.background),
                        ),
                    )
                })
                .child(
                    div()
                        .type_style(TypeStyle::new(12., 18., FontWeight::MEDIUM))
                        .figures()
                        .text_color(palette.secondary_foreground)
                        .child(format!("{page}/{total}")),
                )
                .when(current, |this| this.child(resume()));
        }
        if self.chapter.is_read {
            return status
                .gap(px(6.))
                .child(AppIcon::Check.draw(px(14.), palette.success))
                .child(
                    div()
                        .type_style(TypeStyle::new(12., 18., FontWeight::BOLD))
                        .text_color(palette.success)
                        .child(text.finished),
                );
        }
        if current {
            return status.child(resume());
        }
        status.when(self.is_new(), |this| {
            this.child(SoftBadge::new(text.new_badge).tone(BadgeTone::Amber))
        })
    }

    /// The tick at the start of a Graphite row, in selection mode.
    fn tick(selected: bool, cx: &App) -> Div {
        let palette = *cx.palette();
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(20.))
            .rounded(radius::tile())
            .map(|this| {
                if selected {
                    this.bg(palette.primary)
                        .child(AppIcon::Check.draw(px(14.), palette.primary_foreground))
                } else {
                    this.border_1().border_color(palette.border)
                }
            })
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
            .rounded(radius::tile());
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

impl ChapterRow {
    /// What a Soft row holds before its buttons.
    fn draw_card(&self, current: bool, facts: String, text: &Strings, cx: &App) -> Vec<AnyElement> {
        let palette = *cx.palette();
        let title = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .type_style(TypeStyle::new(15., 22., FontWeight::BOLD))
                    .text_color(palette.foreground)
                    .child(self.chapter.title.clone()),
            )
            .when(!facts.is_empty(), |this| {
                this.child(
                    div()
                        .truncate()
                        .type_style(TypeStyle::SMALL)
                        .text_color(palette.muted_foreground)
                        .child(facts),
                )
            });
        let status = div().flex_none().child(self.status(current, text, cx));
        vec![
            self.mark(current, cx).into_any_element(),
            title.into_any_element(),
            status.into_any_element(),
        ]
    }

    /// The same for a Graphite row, in one line.
    fn draw_line(&self, current: bool, facts: String, text: &Strings, cx: &App) -> Vec<AnyElement> {
        let palette = *cx.palette();
        let (ink, weight) = if self.chapter.is_read {
            (palette.muted_foreground, FontWeight::SEMIBOLD)
        } else {
            (palette.secondary_foreground, FontWeight::BOLD)
        };
        let title = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .type_style(TypeStyle::new(14., 20., weight))
            .text_color(ink)
            .child(self.chapter.title.clone());
        let mut content = Vec::with_capacity(4);
        content.extend(
            self.selected
                .map(|selected| Self::tick(selected, cx).into_any_element()),
        );
        content.push(title.into_any_element());
        content.push(self.line_status(current, text, cx).into_any_element());
        if self.width >= FACTS_FROM {
            let facts = div()
                .flex()
                .flex_none()
                .justify_end()
                // Tighter where the title needs the room.
                .w(px(if self.width >= BAR_FROM { 188. } else { 152. }))
                .whitespace_nowrap()
                .type_style(TypeStyle::new(12., 18., FontWeight::MEDIUM))
                .figures()
                .text_color(if current {
                    palette.foreground
                } else {
                    palette.muted_foreground
                })
                .child(facts);
            content.push(facts.into_any_element());
        }
        content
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
        let comic = store.read(cx).path().to_string();
        if has_own_source(&chapter, &comic) {
            items.push(MenuItem::separator());
            items.push(
                MenuItem::new(text.move_to_trash, move |window, cx| {
                    let chapters = vec![chapter.source_path.clone()];
                    ask_for_chapters(comic.clone(), chapters, &chapter.title, window, cx);
                })
                .icon(AppIcon::Trash),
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
        let facts = facts(&self.chapter, text);
        let content = match style() {
            Style::Soft => self.draw_card(current, facts, text, cx),
            Style::Graphite => self.draw_line(current, facts, text, cx),
        };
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
            pick(transparent_black(), palette.card)
        };
        let hover = if current {
            palette.secondary
        } else {
            palette.muted
        };
        let button = |id: &'static str, icon: AppIcon, label: &'static str| {
            SoftIconButton::new(id, icon, label)
                .ghost()
                .round()
                .size(pick(size::control(), size::CONTROL_SMALL))
                .icon_size(pick(size::ICON, size::ICON_SMALL))
        };
        div()
            .id(id)
            .test_support()
            .track_focus(&focus.tab_stop(true))
            .role(Role::Button)
            .aria_label(chapter.title.clone())
            .relative()
            .h(px(height() - gap()))
            .pl(pick(px(12.), px(13.)))
            .pr(pick(px(8.), px(5.)))
            .flex()
            .items_center()
            .gap(pick(px(16.), px(14.)))
            .rounded(pick(radius::medium(), radius::tile()))
            .border(ring())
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
            .children(content)
            .when(!selecting, |this| {
                this.child(
                    div()
                        .id("actions")
                        .flex()
                        .flex_none()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            button("bookmark", AppIcon::Bookmark, label)
                                .color(color)
                                .toggled(bookmarked)
                                .on_press(toggle_bookmark),
                        )
                        .child(
                            SoftMenu::new(
                                "chapter-menu",
                                button("more", AppIcon::More, text.chapter_actions),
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
