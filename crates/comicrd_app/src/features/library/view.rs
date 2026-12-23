//! The library page with its three tabs.

use comicrd_ui::{
    AppIcon, EmptyState, PageHeading, PaletteExt as _, SearchField, Segment, SoftButton, SoftCard,
    SoftChip, SoftIconButton, SoftSegmented, SoftSortMenu, TypeStyle, TypeStyled as _,
    tokens::radius,
};
use gpui_kit::{component::input::InputState, prelude::*, *};
use jiff::ZonedDateTime;

use super::{
    cards::{CAPTION_HEIGHT, GridCard, ROW_HEIGHT, RowCard},
    history::{ContinueShelf, HistoryRow, NARROW_ROW, WIDE_ROW, is_wide},
    model::{COVER_GAP, Card, cover_grid},
    store::LibraryStore,
    welcome::Welcome,
};
use crate::{
    format,
    nav::{Navigate as _, Route},
    page::{BLEED, PAD_RIGHT, Page, PageList, PressExt as _, Rows},
    prefs::{DisplayMode, LibraryFilter, LibraryTab},
    services::{
        ServicesExt as _,
        model::{SortBy, SortDir},
    },
};

/// Room between two rows of covers, and between two cards of a list.
const COVER_ROW_GAP: f32 = 32.;
const CARD_GAP: f32 = 12.;
/// Every tab has one item over its rows: the shelf and the filters, or the
/// sort menu.
const HEAD: usize = 1;

const TABS: [LibraryTab; 3] = [
    LibraryTab::Library,
    LibraryTab::History,
    LibraryTab::Favorites,
];

pub struct LibraryView {
    store: Entity<LibraryStore>,
    focus: FocusHandle,
    search: Entity<InputState>,
    /// The search field shows this tab's text.
    searching: LibraryTab,
    /// One per tab, so that each keeps its place.
    lists: [PageList; 3],
    /// Shelf and filters as drawn last; a change of either may change how tall
    /// they are.
    head: (usize, usize),
}

impl LibraryView {
    pub fn new(store: Entity<LibraryStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let prefs = cx.services().prefs.clone();
        cx.observe_in(&prefs, window, |this, _, window, cx| {
            this.sync_search(window, cx);
            cx.notify();
        })
        .detach();
        let placeholder = format!("{}…", cx.strings().search);
        let searching = cx.prefs().library_tab;
        let query = store.read(cx).search(searching).to_string();
        Self {
            search: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(query)
            }),
            store,
            focus: cx.focus_handle(),
            searching,
            lists: TABS.map(|_| PageList::new(HEAD)),
            head: (0, 0),
        }
    }

    /// The page is shown.
    pub fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn tab(cx: &App) -> LibraryTab {
        cx.prefs().library_tab
    }

    /// Puts the text of the tab now shown into the search field, and the
    /// placeholder into the language now used.
    fn sync_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = Self::tab(cx);
        let placeholder = format!("{}…", cx.strings().search);
        let query = (tab != self.searching).then(|| self.store.read(cx).search(tab).to_string());
        self.searching = tab;
        self.search.update(cx, |search, cx| {
            search.set_placeholder(placeholder, window, cx);
            if let Some(query) = query {
                search.set_value(query, window, cx);
            }
        });
    }

    // --- the header ----------------------------------------------------

    fn draw_header(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let text = cx.strings();
        let tab = Self::tab(cx);
        let store = self.store.read(cx);
        let (title, subtitle) = match tab {
            LibraryTab::Library => {
                let count = (text.library_subtitle_template)(store.shown().len());
                let size = store.comics().value().map_or(0, |comics| comics.total_size);
                let line = if size > 0 {
                    format!("{count} · {}", format::bytes(size))
                } else {
                    count
                };
                (text.library, line)
            }
            LibraryTab::History => (text.history, text.latest_reading.to_string()),
            LibraryTab::Favorites => (
                text.favorites,
                (text.favorites_subtitle_template)(store.favorite_paths().len()),
            ),
        };
        let heading = PageHeading::new(title).subtitle(div().child(subtitle));
        let stacked = width < 840.;
        let field = if stacked {
            (width - 108.).clamp(160., 320.)
        } else {
            320.
        };
        let toolbar = self.draw_toolbar(tab, field, cx);
        if stacked {
            div()
                .flex()
                .flex_col()
                .gap_4()
                .child(heading)
                .child(toolbar)
        } else {
            div()
                .flex()
                .items_end()
                .justify_between()
                .gap_6()
                .child(div().flex_1().min_w_0().child(heading))
                .child(toolbar)
        }
    }

    fn draw_toolbar(
        &self,
        tab: LibraryTab,
        field: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let text = cx.strings();
        let display = match tab {
            LibraryTab::Library => Some(cx.prefs().library_display),
            LibraryTab::Favorites => Some(cx.prefs().favorites_display),
            LibraryTab::History => None,
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .child(
                SearchField::new("library-search", &self.search, text.close)
                    .w(px(field))
                    .on_change(cx.change(move |this, query: SharedString, _, cx| {
                        this.lists[tab as usize].scroll_to_top(cx);
                        this.store
                            .update(cx, |store, cx| store.set_search(tab, query.to_string(), cx));
                    })),
            )
            .child(
                SoftIconButton::new("refresh", AppIcon::Refresh, text.refresh).on_press(
                    cx.press(|this, _, cx| this.store.update(cx, |store, cx| store.refresh(cx))),
                ),
            )
            .when_some(display, |this, display| {
                this.child(
                    SoftSegmented::new("display", display)
                        .segment(Segment::icon_only(
                            DisplayMode::Grid,
                            AppIcon::GridView,
                            text.grid,
                        ))
                        .segment(Segment::icon_only(
                            DisplayMode::List,
                            AppIcon::List,
                            text.list,
                        ))
                        .on_change(move |mode, _, cx| {
                            cx.update_prefs(|prefs| match tab {
                                LibraryTab::Favorites => prefs.favorites_display = mode,
                                _ => prefs.library_display = mode,
                            });
                        }),
                )
            })
    }

    /// Shown when the library folder cannot be read.
    fn draw_source_error(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let error = self.store.read(cx).source_error()?.to_string();
        let palette = *cx.palette();
        Some(
            SoftCard::new()
                .radius(radius::MEDIUM)
                .mt_5()
                .p(px(14.))
                .flex()
                .items_center()
                .gap(px(14.))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(40.))
                        .rounded(px(13.))
                        .bg(palette.badge_new)
                        .child(AppIcon::CircleAlert.draw(px(20.), palette.badge_new_foreground)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .type_style(TypeStyle::MESSAGE)
                        .text_color(palette.foreground)
                        .child(error),
                )
                .child(
                    SoftButton::new("change-folder", cx.strings().change_folder)
                        .icon(AppIcon::FolderOpen)
                        .on_press(|_, cx| cx.go(Route::Settings)),
                ),
        )
    }

    // --- the lists -----------------------------------------------------

    /// Tells the list of the tab on screen how many rows it has and how tall
    /// they are.
    fn sync_list(&mut self, width: f32, cx: &App) {
        let tab = Self::tab(cx);
        let store = self.store.read(cx);
        let grid = |count: usize| {
            let (columns, cover) = cover_grid(width);
            Rows {
                count: count.div_ceil(columns),
                height: cover * 1.5 + CAPTION_HEIGHT + COVER_ROW_GAP,
                per_row: columns,
            }
        };
        let lines = |count, height| Rows {
            count,
            height: height + CARD_GAP,
            per_row: 1,
        };
        let cards = |count, display| match display {
            DisplayMode::Grid => grid(count),
            DisplayMode::List => lines(count, ROW_HEIGHT),
        };
        let rows = match tab {
            LibraryTab::Library => cards(store.shown().len(), cx.prefs().library_display),
            LibraryTab::Favorites => cards(
                store.shown_favorites(cx).len(),
                cx.prefs().favorites_display,
            ),
            LibraryTab::History => lines(
                store.shown_history().len(),
                if is_wide(width) { WIDE_ROW } else { NARROW_ROW },
            ),
        };
        let genres = store
            .comics()
            .value()
            .map_or(0, |comics| comics.genres(store.genre()).len());
        let head = (store.unfinished().count().min(4), genres);
        let list = &mut self.lists[tab as usize];
        list.sync(rows);
        if self.head != head {
            self.head = head;
            list.head_changed();
        }
    }

    /// What is above the rows of the library: the shelf, filters and genres.
    fn draw_library_head(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let text = cx.strings();
        let store = self.store.read(cx);
        let shelf = ContinueShelf::new(store.unfinished(), width);
        let counts = store.comics().value().map(|comics| comics.counts);
        let counts = counts.unwrap_or_default();
        let selected = store.genre().map(str::to_string);
        let genres = store
            .comics()
            .value()
            .map(|comics| comics.genres(selected.as_deref()))
            .unwrap_or_default();
        let empty = store.shown().is_empty() && !store.comics().is_first_load();
        let filter = cx.prefs().library_filter;
        let chip = |id: &'static str, label, count, own| {
            SoftChip::new(id, label)
                .count(count)
                .selected(filter == own)
                .on_press(move |_, cx| cx.update_prefs(|prefs| prefs.library_filter = own))
        };
        div()
            .when_some(shelf, |this, shelf| this.child(div().pb_8().child(shelf)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(chip("filter-all", text.all, counts.all, LibraryFilter::All))
                            .child(chip(
                                "filter-reading",
                                text.reading,
                                counts.reading,
                                LibraryFilter::Reading,
                            ))
                            .child(chip(
                                "filter-unread",
                                text.unread,
                                counts.unread,
                                LibraryFilter::Unread,
                            )),
                    )
                    .child(self.draw_sort(LibraryTab::Library, cx)),
            )
            .when(!genres.is_empty(), |this| {
                this.child(div().mt_3().flex().flex_wrap().gap_2().children(
                    genres.into_iter().map(|(genre, count)| {
                        let own = genre.clone();
                        SoftChip::new(SharedString::from(format!("genre:{genre}")), genre.clone())
                            .count(count)
                            .selected(selected.as_deref() == Some(genre.as_str()))
                            .on_press(cx.press(move |this, _, cx| {
                                this.store
                                    .update(cx, |store, cx| store.toggle_genre(&own, cx));
                            }))
                    }),
                ))
            })
            .pb_6()
            .when(empty, |this| {
                this.child(draw_empty(text.empty_library, AppIcon::Library))
            })
            .into_any_element()
    }

    fn draw_sort(&self, tab: LibraryTab, cx: &App) -> impl IntoElement + use<> {
        let text = cx.strings();
        let (by, dir) = match tab {
            LibraryTab::Favorites => cx.prefs().favorites_sort,
            _ => cx.prefs().library_sort,
        };
        let store = move |sort: (SortBy, SortDir), cx: &mut App| {
            cx.update_prefs(|prefs| match tab {
                LibraryTab::Favorites => prefs.favorites_sort = sort,
                _ => prefs.library_sort = sort,
            });
        };
        SoftSortMenu::new("sort", text.sort_label, by)
            .option(SortBy::Name, text.name)
            .option(SortBy::FolderDate, text.folder_date)
            .descending(dir == SortDir::Desc)
            .direction_labels(text.sort_ascending, text.sort_descending)
            .on_change(move |by, _, cx| store((by, dir), cx))
            .on_descending_change(move |descending, _, cx| {
                let dir = if descending {
                    SortDir::Desc
                } else {
                    SortDir::Asc
                };
                store((by, dir), cx);
            })
    }

    fn draw_head(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let text = cx.strings();
        let store = self.store.read(cx);
        match Self::tab(cx) {
            LibraryTab::Library => self.draw_library_head(width, cx),
            LibraryTab::History => {
                let empty = store.shown_history().is_empty() && !store.history().is_first_load();
                div()
                    .when(empty, |this| {
                        this.child(draw_empty(text.empty_library, AppIcon::Clock))
                    })
                    .into_any_element()
            }
            LibraryTab::Favorites => {
                let empty =
                    store.shown_favorites(cx).is_empty() && !store.favorites().is_first_load();
                div()
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .pb_6()
                            .child(self.draw_sort(LibraryTab::Favorites, cx)),
                    )
                    .when(empty, |this| {
                        this.child(draw_empty(text.empty_library, AppIcon::Star))
                    })
                    .into_any_element()
            }
        }
    }

    /// The comics of one row, `per_row` of them at most.
    fn cards(&self, row: usize, per_row: usize, cx: &App) -> Vec<Card> {
        let store = self.store.read(cx);
        let today = Some(ZonedDateTime::now().date());
        let marks = store.favorite_paths();
        let Some(comics) = store.comics().value() else {
            return Vec::new();
        };
        let range = row * per_row..(row + 1) * per_row;
        match Self::tab(cx) {
            LibraryTab::Favorites => store
                .shown_favorites(cx)
                .into_iter()
                .skip(range.start)
                .take(per_row)
                .map(|favorite| Card::of_favorite(favorite, comics, marks, today))
                .collect(),
            _ => range
                .filter_map(|at| comics.get(*store.shown().get(at)?))
                .map(|comic| Card::of_comic(comic, marks, today))
                .collect(),
        }
    }

    fn draw_row(&self, row: usize, width: f32, cx: &App) -> AnyElement {
        let display = match Self::tab(cx) {
            LibraryTab::History => {
                let entry = self
                    .store
                    .read(cx)
                    .shown_history()
                    .get(row)
                    .map(|entry| (*entry).clone());
                return div()
                    .pb(px(CARD_GAP))
                    .children(entry.map(|entry| HistoryRow::new(entry, width)))
                    .into_any_element();
            }
            LibraryTab::Library => cx.prefs().library_display,
            LibraryTab::Favorites => cx.prefs().favorites_display,
        };
        match display {
            DisplayMode::Grid => {
                let (columns, cover) = cover_grid(width);
                div()
                    .flex()
                    .gap(px(COVER_GAP))
                    .pb(px(COVER_ROW_GAP))
                    .children(
                        self.cards(row, columns, cx)
                            .into_iter()
                            .map(|card| GridCard::new(card, cover)),
                    )
                    .into_any_element()
            }
            DisplayMode::List => div()
                .pb(px(CARD_GAP))
                .children(
                    self.cards(row, 1, cx)
                        .into_iter()
                        .map(|card| RowCard::new(card, width)),
                )
                .into_any_element(),
        }
    }
}

fn draw_empty(message: &'static str, icon: AppIcon) -> impl IntoElement {
    div().h(px(280.)).child(EmptyState::new(message).icon(icon))
}

impl Page for LibraryView {
    fn page_list(&mut self) -> &mut PageList {
        &mut self.lists[self.searching as usize]
    }

    fn draw_item(
        &mut self,
        item: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let list = &self.lists[Self::tab(cx) as usize];
        // The list is as wide as the page; its rows keep clear of the
        // scrollbar.
        let width = content_width(list.width(window));
        let content = if item < HEAD {
            self.draw_head(width, cx)
        } else if let Some(row) = list.row_of(item) {
            self.draw_row(row, width, cx)
        } else {
            div().h(px(56.)).into_any_element()
        };
        div()
            .ml(px(BLEED))
            .w(px(width))
            .child(content)
            .into_any_element()
    }
}

fn content_width(list: f32) -> f32 {
    (list - BLEED - PAD_RIGHT).max(1.)
}

impl Focusable for LibraryView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for LibraryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.searching = Self::tab(cx);
        let list_width = self.page_list().width(window);
        let root = Self::page_keys(div().size_full(), &self.focus.clone(), cx);
        if self.store.read(cx).is_unconfigured() {
            return root.child(Welcome { width: list_width });
        }
        let width = content_width(list_width);
        self.sync_list(width, cx);
        let header = self.draw_header(width, cx);
        let error = self.draw_source_error(cx);
        let failed = self.store.read(cx).comics().error().map(str::to_string);
        root.flex()
            .flex_col()
            .pt(px(28.))
            .child(
                div()
                    .flex_none()
                    .ml(px(BLEED))
                    .w(px(width))
                    .child(header)
                    .children(error),
            )
            .child(
                div().flex_1().min_h_0().mt_6().child(match failed {
                    Some(failed) => EmptyState::new(failed).error().into_any_element(),
                    None => self
                        .draw_list(cx.strings().back_to_top, window, cx)
                        .into_any_element(),
                }),
            )
    }
}
