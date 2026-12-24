//! The chapters of the comic being read, in a panel of the reader.

use std::cmp::Reverse;

use comicrd_ui::{AppIcon, Pressable, TypeStyle, TypeStyled as _, reader_palette, tokens::radius};
use gpui_kit::{component::scroll::ScrollableElement as _, prelude::*, *};

use super::super::{session::ChapterInfo, view::ReaderView};
use crate::services::{ServicesExt as _, events::AppEvent, model::RawChapter, query::Query};

/// Height of a row, and the gap under it.
const ROW: f32 = 38.;
const GAP: f32 = 1.;

/// What the panel shows. It loads when the panel opens, not while reading.
pub struct ChapterList {
    comic: String,
    /// The newest chapter first.
    chapters: Query<Vec<RawChapter>>,
    /// The path of the chapter to bring into view once the list is there.
    wanted: Option<String>,
    scroll: UniformListScrollHandle,
    /// Something changed since it was loaded.
    stale: bool,
    _events: Subscription,
}

impl ChapterList {
    pub fn new(comic: String, cx: &mut App) -> Entity<Self> {
        let events = cx.services().events.clone();
        cx.new(|cx| Self {
            comic,
            chapters: Query::default(),
            wanted: None,
            scroll: UniformListScrollHandle::new(),
            stale: true,
            _events: events.subscribe(cx, |this: &mut Self, event, _| {
                this.stale |= match event {
                    AppEvent::ProgressChanged { comic } => {
                        comic.as_ref().is_none_or(|comic| *comic == this.comic)
                    }
                    AppEvent::LibraryChanged { .. } => true,
                    _ => false,
                };
            }),
        })
    }

    /// The panel opened while `current` is being read.
    pub fn enter(&mut self, current: &str, cx: &mut Context<Self>) {
        self.wanted = Some(current.to_string());
        self.bring_into_view();
        if !std::mem::take(&mut self.stale) {
            return;
        }
        let loading = cx.backend().chapters(self.comic.clone(), cx);
        let sorted = cx.background_executor().spawn(async move {
            let mut chapters = loading.await?;
            chapters.sort_by_key(|chapter| Reverse(chapter.chapter_index));
            Ok(chapters)
        });
        Query::load(
            self,
            |this| &mut this.chapters,
            sorted,
            cx,
            |this, _| this.bring_into_view(),
        );
    }

    /// Puts the chapter being read in the middle, once per opening.
    fn bring_into_view(&mut self) {
        let Some(chapters) = self.chapters.value() else {
            return;
        };
        if let Some(wanted) = self.wanted.take()
            && let Some(row) = chapters.iter().position(|it| it.source_path == wanted)
        {
            self.scroll
                .scroll_to_item_strict(row, ScrollStrategy::Center);
        }
    }

    fn rows(&self) -> &[RawChapter] {
        self.chapters.value().map_or(&[], Vec::as_slice)
    }
}

fn row(chapter: &RawChapter, current: bool, view: &WeakEntity<ReaderView>) -> Div {
    let palette = reader_palette();
    let (ink, weight) = if current {
        (palette.accent_ink, FontWeight::BOLD)
    } else if chapter.is_read {
        (palette.muted, FontWeight::MEDIUM)
    } else {
        (palette.text, FontWeight::MEDIUM)
    };
    let fill = if current {
        palette.accent_soft
    } else {
        transparent_black()
    };
    let hover = if current {
        palette.accent_soft
    } else {
        palette.fill
    };
    let (view, path) = (view.clone(), chapter.source_path.clone());
    let line = Pressable::new(SharedString::from(format!("read:{path}")))
        .label(chapter.title.clone())
        .toggled(current)
        .ring_color(palette.accent)
        .w_full()
        .h(px(ROW))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(radius::small())
        .bg(fill)
        .hover(move |style| style.bg(hover))
        .on_press(move |_, cx| {
            view.update(cx, |view, cx| view.read_chapter(path.clone(), cx))
                .ok();
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .type_style(TypeStyle::new(13., 20., weight))
                .text_color(ink)
                .child(chapter.title.clone()),
        )
        .when(chapter.is_read, |this| {
            this.child(AppIcon::Check.draw(px(14.), palette.success))
        });
    div().h(px(ROW + GAP)).child(line)
}

/// The panel's content: a heading that stays, and the rows under it.
pub fn draw(list: &Entity<ChapterList>, chapter: &ChapterInfo, cx: &Context<ReaderView>) -> Div {
    let palette = reader_palette();
    let this = list.read(cx);
    let count = this.rows().len();
    let scroll = this.scroll.clone();
    let failed = this.chapters.error().map(str::to_string);
    let current = chapter.path.clone();
    let (rows_of, view) = (list.clone(), cx.weak_entity());
    let rows = uniform_list("chapter-list", count, move |range, _, cx| {
        let chapters = rows_of.read(cx).rows();
        chapters[range]
            .iter()
            .map(|chapter| row(chapter, chapter.source_path == current, &view))
            .collect()
    })
    .track_scroll(&scroll)
    .size_full()
    .pl(px(6.))
    // The scrollbar runs beside the rows, not over them.
    .pr(px(14.))
    .pb(px(6.));
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_none()
                .items_baseline()
                .justify_between()
                .gap_3()
                .px_4()
                .pt(px(14.))
                .pb(px(10.))
                .child(super::panels::title(cx.strings().chapter_list))
                .when(chapter.total > 0, |this| {
                    this.child(
                        div()
                            .flex_none()
                            .type_style(TypeStyle::new(12., 18., FontWeight::MEDIUM))
                            .figures()
                            .text_color(palette.muted)
                            .child(format!("{} / {}", chapter.number, chapter.total)),
                    )
                }),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .map(|this| match failed {
                    Some(failed) if count == 0 => this.child(
                        div()
                            .px_4()
                            .type_style(TypeStyle::new(13., 20., FontWeight::MEDIUM))
                            .text_color(palette.muted)
                            .child(failed),
                    ),
                    _ => this.child(rows),
                })
                .vertical_scrollbar(&scroll),
        )
}
