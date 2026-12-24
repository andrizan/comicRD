//! What was read last: the "Continue Reading" shelf over the library, and the
//! full list on the history tab.

use comicrd_ui::{
    AppIcon, Cover, HoverCard, PaletteExt as _, SectionHeading, SoftButton, SoftIconButton,
    SoftProgressBar, TypeStyle, TypeStyled as _, tokens::radius,
};
use gpui_kit::{prelude::*, *};

use super::{
    cards::{beside_or_under, cover_image, row_cover},
    model::{EntryProgress, shelf_columns},
};
use crate::{
    format,
    nav::{Navigate as _, Route},
    prefs::LibraryTab,
    services::{ServicesExt as _, model::ReadingHistoryEntry},
};

fn open_comic(entry: &ReadingHistoryEntry) -> impl Fn(&mut Window, &mut App) + 'static {
    let comic = entry.comic_source_path.clone();
    move |_, cx| cx.go(Route::Comic(comic.clone()))
}

fn read_on(entry: &ReadingHistoryEntry) -> impl Fn(&mut Window, &mut App) + 'static {
    let chapter = entry.chapter_id;
    move |_, cx| {
        cx.go(Route::Reader(chapter));
        cx.stop_propagation();
    }
}

/// The unfinished chapters, one row of cards.
#[derive(IntoElement)]
pub struct ContinueShelf {
    entries: Vec<ReadingHistoryEntry>,
    columns: usize,
}

impl ContinueShelf {
    /// As many of `entries` as fit side by side in `width`.
    pub fn new<'a>(
        entries: impl Iterator<Item = &'a ReadingHistoryEntry>,
        width: f32,
    ) -> Option<Self> {
        let columns = shelf_columns(width);
        let entries: Vec<_> = entries.take(columns).cloned().collect();
        (!entries.is_empty()).then_some(Self { entries, columns })
    }
}

impl RenderOnce for ContinueShelf {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = cx.strings();
        let empty = self.columns - self.entries.len();
        let cards: Vec<_> = self
            .entries
            .iter()
            .map(|entry| continue_card(entry, window, cx).into_any_element())
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(SectionHeading::new(text.continue_reading_section))
                    .child(
                        SoftButton::new("view-history", text.view_history)
                            .text()
                            .icon(AppIcon::ChevronRight)
                            .on_press(|_, cx| {
                                cx.update_prefs(|prefs| prefs.library_tab = LibraryTab::History);
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .children(
                        cards
                            .into_iter()
                            .map(|card| div().flex_1().min_w_0().child(card)),
                    )
                    // Fewer cards than columns keep the width of a full row.
                    .children((0..empty).map(|_| div().flex_1())),
            )
    }
}

fn continue_card(
    entry: &ReadingHistoryEntry,
    window: &Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let image = cover_image(&entry.comic_source_path, 64., window, cx);
    let (text, palette) = (cx.strings(), *cx.palette());
    let progress = EntryProgress::of(entry);
    let place = if progress.total == 0 {
        entry.chapter_title.clone()
    } else {
        (text.chapter_page_template)(&entry.chapter_title, progress.page, progress.total)
    };
    HoverCard::new(("continue", entry.chapter_id as u64))
        .label(format!("{}. {place}", entry.comic_title))
        .on_press(open_comic(entry))
        .p(px(14.))
        .flex()
        .items_center()
        .gap_4()
        .child(
            div().flex_none().w(px(64.)).h(px(92.)).child(
                Cover::new()
                    .image(image)
                    .radius(radius::tile())
                    .placeholder_size(px(20.))
                    .size_full(),
            ),
        )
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
                        .child(entry.comic_title.clone()),
                )
                .child(
                    div()
                        .mt_1()
                        .truncate()
                        .type_style(TypeStyle::CAPTION)
                        .text_color(palette.muted_foreground)
                        .child(place),
                )
                .child(
                    div()
                        .mt(px(10.))
                        .child(SoftProgressBar::new(progress.share())),
                ),
        )
        .child(
            SoftIconButton::new(
                "play",
                AppIcon::Play,
                format!("{}: {}", text.continue_reading, entry.comic_title),
            )
            .primary()
            .round()
            .on_press(read_on(entry)),
        )
}

/// A comic on the history tab, with the chapter read last.
#[derive(IntoElement)]
pub struct HistoryRow {
    entry: ReadingHistoryEntry,
    wide: bool,
}

/// Height of a row with everything on one line, and with the progress and the
/// button under the titles.
pub const WIDE_ROW: f32 = 147.;
pub const NARROW_ROW: f32 = 226.;

pub fn is_wide(width: f32) -> bool {
    width >= 784.
}

impl HistoryRow {
    pub fn new(entry: ReadingHistoryEntry, width: f32) -> Self {
        Self {
            entry,
            wide: is_wide(width),
        }
    }
}

impl RenderOnce for HistoryRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { entry, wide } = self;
        let cover = row_cover(&entry.comic_source_path, window, cx);
        let (text, palette) = (cx.strings(), *cx.palette());
        let progress = EntryProgress::of(&entry);
        let tone = if progress.finished {
            palette.success
        } else {
            palette.secondary_foreground
        };
        let state = if progress.finished {
            text.finished.to_string()
        } else {
            format!("{:.0}%", progress.share() * 100.)
        };
        let bar = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .type_style(TypeStyle::new(14., 20., FontWeight::EXTRA_BOLD))
                            .text_color(tone)
                            .child(state),
                    )
                    .when(progress.total > 0, |this| {
                        this.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .type_style(TypeStyle::SMALL)
                                .text_color(palette.muted_foreground)
                                .child((text.page_of_template)(progress.page, progress.total)),
                        )
                    }),
            )
            .child(
                SoftProgressBar::new(progress.share())
                    .when(progress.finished, |bar| bar.color(palette.success)),
            );
        let line = |style: TypeStyle, color: Hsla, line: String| {
            div()
                .truncate()
                .type_style(style)
                .text_color(color)
                .child(line)
        };
        let read_at = format::date(entry.updated_at);
        let action = if progress.finished {
            SoftButton::new("read", text.read_again).icon(AppIcon::Restart)
        } else {
            SoftButton::new("read", text.continue_reading)
                .soft()
                .icon(AppIcon::Play)
        }
        .on_press(read_on(&entry));
        let facts = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(line(
                TypeStyle::new(16., 24., FontWeight::BOLD),
                palette.foreground,
                entry.comic_title.clone(),
            ))
            .child(
                line(
                    TypeStyle::MESSAGE,
                    palette.foreground,
                    entry.chapter_title.clone(),
                )
                .mt_1(),
            )
            .when(!read_at.is_empty(), |this| {
                this.child(
                    line(
                        TypeStyle::SMALL,
                        palette.muted_foreground,
                        format!("{}: {read_at}", text.last_read),
                    )
                    .mt_1(),
                )
            });
        let (facts, beside) = beside_or_under(wide, 260., facts, bar);
        HoverCard::new(("history", entry.chapter_id as u64))
            .label(format!("{}. {}", entry.comic_title, entry.chapter_title))
            .on_press(open_comic(&entry))
            .p_3()
            .flex()
            .items_center()
            .gap_4()
            .child(cover)
            .map(|card| match beside {
                Some(beside) => card.child(facts).child(beside).child(action),
                None => card.child(facts.child(div().mt_3().flex().justify_end().child(action))),
            })
    }
}
