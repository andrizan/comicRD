//! One comic's page.

use comicrd_ui::{
    AppIcon, EmptyState, PaletteExt as _, SearchField, SectionHeading, Segment, SoftButton,
    SoftIconButton, SoftPill, SoftSegmented, SoftSortMenu, Style, TypeStyle, shadow, style,
    tokens::radius,
};
use gpui_kit::{
    component::{input::InputState, scroll::ScrollableElement as _},
    prelude::*,
    *,
};

use super::{
    chapter_row::{self, ChapterRow},
    header,
    model::ChapterTab,
    store::ComicStore,
};
use crate::{
    deletion::ask_for_chapters,
    nav::{Navigate as _, Route},
    page::{BLEED, PAD_RIGHT, Page, PageList, PressExt as _, Rows, track_width},
    prefs::ChapterSort,
    services::{ServicesExt as _, model::SortDir},
};

/// The title, the progress card and the bar over the list.
const HEAD: usize = 1;
const COVER_WIDTH: f32 = 300.;
/// Between the edge of the list's card and its rows.
const INSET: f32 = 8.;

pub struct ComicView {
    store: Entity<ComicStore>,
    focus: FocusHandle,
    search: Entity<InputState>,
    list: PageList,
    /// Width of the whole page, cover included.
    width: Option<f32>,
    /// The summary is shown in full.
    unfolded: bool,
    /// The chapter the list was scrolled to last, so that it only moves when
    /// another one was read.
    shown_chapter: Option<String>,
}

impl ComicView {
    pub fn new(store: Entity<ComicStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let placeholder = cx.strings().filter_chapters;
        Self {
            search: cx.new(|cx| InputState::new(window, cx).placeholder(placeholder)),
            store,
            focus: cx.focus_handle(),
            list: PageList::new(HEAD),
            width: None,
            unfolded: false,
            shown_chapter: None,
        }
    }

    /// The page is shown.
    pub fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// After reading, brings the chapter read last into view.
    fn show_last_opened(&mut self, cx: &App) {
        let store = self.store.read(cx);
        let session = cx.services().session.read(cx);
        let Some(opened) = session.last_opened(store.path()) else {
            return;
        };
        if self.shown_chapter.as_deref() == Some(opened) {
            return;
        }
        let row = store
            .shown()
            .position(|chapter| chapter.source_path == opened);
        if let Some(row) = row {
            self.shown_chapter = Some(opened.to_string());
            if !self.list.is_row_visible(row) {
                self.list.show_row(row);
            }
        }
    }

    // --- the bar over the list -----------------------------------------

    fn draw_bar(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let text = cx.strings();
        let selected = self.store.read(cx).selection().map(|it| it.len());
        let controls = match selected {
            Some(count) => self.draw_selection_controls(count, cx),
            None => self.draw_list_controls(width, cx),
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .child(SectionHeading::new(text.chapter).style(TypeStyle::HEADING))
            .child(controls)
    }

    fn draw_list_controls(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let text = cx.strings();
        let store = self.store.read(cx);
        let (by, dir) = store.sort();
        let sort = |this: &Entity<ComicStore>| {
            let store = this.clone();
            move |sort: (ChapterSort, SortDir), cx: &mut App| {
                store.update(cx, |store, cx| store.set_sort(sort, cx));
            }
        };
        let (sort_by, sort_dir) = (sort(&self.store), sort(&self.store));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(
                SoftSegmented::new("chapter-tab", store.tab())
                    .segment(Segment::new(ChapterTab::All, text.all).count(store.stats().chapters))
                    .segment(
                        Segment::new(ChapterTab::Bookmarks, text.bookmark_chapters)
                            .count(store.bookmark_count()),
                    )
                    .on_change(cx.change(|this, tab, _, cx| {
                        this.store.update(cx, |store, cx| store.set_tab(tab, cx));
                    })),
            )
            .child(
                SearchField::new("chapter-search", &self.search, text.close)
                    // Gives way a little before the last button has to wrap, which
                    // the Indonesian labels do first.
                    .w(px((width - 570.).clamp(160., 220.)))
                    .on_change(cx.change(|this, query: SharedString, _, cx| {
                        this.store
                            .update(cx, |store, cx| store.set_search(query.to_string(), cx));
                    })),
            )
            .child(
                SoftSortMenu::new("chapter-sort", text.sort_label, by)
                    .hide_prefix()
                    .option(ChapterSort::Number, text.chapter)
                    .option(ChapterSort::Name, text.name)
                    .option(ChapterSort::FolderDate, text.folder_date)
                    .option(ChapterSort::Size, text.size)
                    .descending(dir == SortDir::Desc)
                    .direction_labels(text.sort_ascending, text.sort_descending)
                    .on_change(move |by, _, cx| sort_by((by, dir), cx))
                    .on_descending_change(move |descending, _, cx| {
                        let dir = if descending {
                            SortDir::Desc
                        } else {
                            SortDir::Asc
                        };
                        sort_dir((by, dir), cx);
                    }),
            )
            .child(
                SoftIconButton::new("refresh", AppIcon::Refresh, text.refresh)
                    .on_press(self.act(ComicStore::refresh)),
            )
            .child(
                SoftIconButton::new("select", AppIcon::ListChecks, text.select_chapters)
                    .on_press(self.act(ComicStore::start_selecting)),
            )
    }

    fn draw_selection_controls(&self, count: usize, cx: &App) -> Div {
        let text = cx.strings();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .child(SoftPill::new((text.selected_count_template)(count)))
            .child(
                SoftButton::new("select-all", text.select_all)
                    .on_press(self.act(ComicStore::select_all)),
            )
            .child(
                SoftButton::new("mark-read", text.mark_as_read)
                    .primary()
                    .icon(AppIcon::CircleCheck)
                    .disabled(count == 0)
                    .on_press(self.act(|store, cx| store.mark_selected(true, cx))),
            )
            .child(
                SoftButton::new("mark-unread", text.mark_as_unread)
                    .soft()
                    .icon(AppIcon::Restart)
                    .disabled(count == 0)
                    .on_press(self.act(|store, cx| store.mark_selected(false, cx))),
            )
            .child(
                SoftIconButton::new("delete-selected", AppIcon::Trash, text.move_to_trash)
                    .disabled(self.store.read(cx).deletable_selected().next().is_none())
                    .on_press(self.delete_selected()),
            )
            .child(
                SoftIconButton::new("stop-selecting", AppIcon::Close, text.cancel)
                    .on_press(self.act(ComicStore::stop_selecting)),
            )
    }

    /// Asks about the ticked chapters. They stay ticked until it is done.
    fn delete_selected(&self) -> impl Fn(&mut Window, &mut App) + 'static {
        let store = self.store.clone();
        move |window, cx| {
            let this = store.read(cx);
            let comic = this.path().to_string();
            let title = this.deletable_selected().next().map(|it| it.title.clone());
            let chapters = this
                .deletable_selected()
                .map(|chapter| chapter.source_path.clone())
                .collect();
            ask_for_chapters(comic, chapters, &title.unwrap_or_default(), window, cx);
        }
    }

    fn act(
        &self,
        action: impl Fn(&mut ComicStore, &mut Context<ComicStore>) + 'static,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let store = self.store.clone();
        move |_, cx| store.update(cx, |store, cx| action(store, cx))
    }

    // --- the page ------------------------------------------------------

    /// Two columns as soon as the cover and a column of 480 pixels fit; below
    /// that the cover sits beside the title, so the chapters still start on
    /// the first screen.
    fn is_wide(width: f32) -> bool {
        width - BLEED - PAD_RIGHT >= 820.
    }

    fn draw_head(&self, width: f32, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let text = cx.strings();
        let page = self.width.unwrap_or(width);
        let wide = Self::is_wide(page);
        let narrow = page < 640.;
        let cover_width = if narrow { 104. } else { 140. };
        let room = if wide {
            width
        } else {
            width - cover_width - 20.
        };
        let toggle = cx.press(|this, _, cx| {
            this.unfolded = !this.unfolded;
            cx.notify();
        });
        let title = header::header(&self.store, room, !wide, self.unfolded, toggle, window, cx);
        let store = self.store.read(cx);
        let failed = store.chapters().error().map(str::to_string);
        let empty = store.shown().len() == 0 && !store.chapters().is_first_load();
        div()
            .flex()
            .flex_col()
            .map(|this| {
                if wide {
                    return this.child(title);
                }
                this.child(
                    div()
                        .flex()
                        .items_start()
                        .gap_5()
                        .child(header::cover(&self.store, cover_width, window, cx).flex_none())
                        .child(title),
                )
                .child(div().mt_5().child(header::actions(&self.store, true, cx)))
            })
            .child(
                div()
                    .mt(px(28.))
                    .child(header::progress_card(&self.store, width, cx)),
            )
            .child(div().mt(px(28.)).mb_4().child(self.draw_bar(width, cx)))
            .map(|this| match failed {
                Some(failed) => {
                    this.child(div().h(px(280.)).child(EmptyState::new(failed).error()))
                }
                None if empty => this.child(
                    div()
                        .h(px(280.))
                        .child(EmptyState::new(text.empty_library).icon(AppIcon::Library)),
                ),
                None => this,
            })
            .into_any_element()
    }

    /// A row. The Soft ones lie on one card, of which each draws its slice.
    fn draw_chapter(&self, row: usize, width: f32, cx: &App) -> AnyElement {
        let palette = *cx.palette();
        let store = self.store.read(cx);
        let Some(chapter) = store.shown_at(row).cloned() else {
            return Empty.into_any_element();
        };
        let current = store
            .resume(cx)
            .is_some_and(|it| it.source_path == chapter.source_path);
        let last = row + 1 == store.shown().len();
        div()
            .pb(px(chapter_row::gap()))
            .when(style() == Style::Soft, |this| {
                this.bg(palette.card)
                    .px(px(INSET))
                    .when(row == 0, |this| {
                        this.pt(px(INSET)).rounded_t(radius::large())
                    })
                    .when(last, |this| {
                        this.pb(px(INSET))
                            .rounded_b(radius::large())
                            .shadow(shadow::card(&palette))
                    })
            })
            .child(ChapterRow {
                bookmarked: store.is_bookmarked(&chapter.source_path),
                selected: store
                    .selection()
                    .map(|selection| selection.contains(&chapter.source_path)),
                current,
                store: self.store.clone(),
                chapter,
                width,
            })
            .into_any_element()
    }
}

impl Page for ComicView {
    fn page_list(&mut self) -> &mut PageList {
        &mut self.list
    }

    fn draw_item(
        &mut self,
        item: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = (self.list.width(window) - BLEED - PAD_RIGHT).max(1.);
        let content = if item < HEAD {
            self.draw_head(width, window, cx)
        } else if let Some(row) = self.list.row_of(item) {
            self.draw_chapter(row, width, cx)
        } else {
            div().h(px(56.)).into_any_element()
        };
        div()
            .ml(px(BLEED))
            .w(px(width))
            .child(content)
            .into_any_element()
    }

    fn back(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.store.read(cx).selection().is_some() {
            self.store.update(cx, |store, cx| store.stop_selecting(cx));
        } else {
            cx.go(Route::Library);
        }
    }
}

impl Focusable for ComicView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ComicView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = cx.strings();
        let page = self
            .width
            .unwrap_or_else(|| window.viewport_size().width.as_f32() - 264.);
        self.list.sync(Rows {
            count: self.store.read(cx).shown().len(),
            height: chapter_row::height(),
            per_row: 1,
        });
        self.show_last_opened(cx);
        let list = self.draw_list(text.back_to_top, window, cx);
        let body = if Self::is_wide(page) {
            div()
                .flex()
                .gap(px(40. - BLEED))
                .child(
                    div().flex_none().w(px(COVER_WIDTH + BLEED)).h_full().child(
                        div()
                            .id("comic-side")
                            .size_full()
                            .pl(px(BLEED))
                            .pb(px(56.))
                            .flex()
                            .flex_col()
                            .gap_5()
                            .child(header::cover(&self.store, COVER_WIDTH, window, cx).flex_none())
                            .child(header::actions(&self.store, false, cx).flex_none())
                            .overflow_y_scrollbar(),
                    ),
                )
                .child(div().flex_1().min_w_0().h_full().child(list))
        } else {
            div().child(list)
        };
        let root = Self::page_keys(div().size_full(), &self.focus.clone(), cx);
        track_width(root, cx, |this| &mut this.width)
            .flex()
            .flex_col()
            .pt_5()
            .child(
                div().flex_none().flex().pl(px(BLEED)).mb_6().child(
                    SoftButton::new("back", text.back_to_library)
                        .icon(AppIcon::ChevronLeft)
                        .pill()
                        .on_press(|_, cx| cx.go(Route::Library)),
                ),
            )
            .child(body.flex_1().min_h_0())
    }
}
