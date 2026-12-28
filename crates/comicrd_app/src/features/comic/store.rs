//! State of one comic's page.

use std::collections::HashSet;

use gpui_kit::{App, AppContext as _, Context, Entity, Subscription};

use super::model::{ChapterTab, Stats, chapters_before, has_own_source, resume, shown_chapters};
use crate::{
    nav::{Navigate as _, Route},
    prefs::ChapterSort,
    services::{
        ServicesExt as _,
        events::AppEvent,
        model::{ComicMeta, RawChapter, ReadingHistoryEntry, SortDir},
        query::Query,
    },
};

/// What is out of date.
#[derive(Clone, Copy, Debug, Default)]
struct Stale {
    chapters: bool,
    history: bool,
    marks: bool,
}

pub struct ComicStore {
    path: String,
    chapters: Query<Vec<RawChapter>>,
    info: Query<Option<ComicMeta>>,
    bookmarks: Query<HashSet<String>>,
    favorite: Query<bool>,
    /// The comic's line in the reading history.
    history: Query<Option<ReadingHistoryEntry>>,
    search: String,
    sort: (ChapterSort, SortDir),
    tab: ChapterTab,
    /// Chapters ticked in selection mode; `None` outside of it.
    selection: Option<HashSet<String>>,
    /// Chapters left after searching and filtering, in display order.
    shown: Vec<usize>,
    /// Off screen, changes are only noted and loaded on the next visit.
    visible: bool,
    stale: Stale,
    _subscriptions: [Subscription; 2],
}

impl ComicStore {
    pub fn new(path: String, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let events = cx.services().events.clone();
            let session = cx.services().session.clone();
            Self {
                path,
                chapters: Query::default(),
                info: Query::default(),
                bookmarks: Query::default(),
                favorite: Query::default(),
                history: Query::default(),
                search: String::new(),
                sort: cx.prefs().chapter_sort,
                tab: ChapterTab::default(),
                selection: None,
                shown: Vec::new(),
                visible: false,
                stale: Stale::default(),
                _subscriptions: [
                    events.subscribe(cx, Self::on_event),
                    // The chapter opened last is the highlighted one.
                    cx.observe(&session, |_, _, cx| cx.notify()),
                ],
            }
        })
    }

    // --- reading -------------------------------------------------------

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn chapters(&self) -> &Query<Vec<RawChapter>> {
        &self.chapters
    }

    fn all_chapters(&self) -> &[RawChapter] {
        self.chapters.value().map_or(&[], Vec::as_slice)
    }

    /// The chapters to list, in display order.
    pub fn shown(&self) -> impl ExactSizeIterator<Item = &RawChapter> {
        self.shown.iter().map(|&at| &self.all_chapters()[at])
    }

    pub fn shown_at(&self, row: usize) -> Option<&RawChapter> {
        self.all_chapters().get(*self.shown.get(row)?)
    }

    pub fn info(&self) -> Option<&ComicMeta> {
        self.info.value()?.as_ref()
    }

    pub fn stats(&self) -> Stats {
        Stats::of(self.all_chapters())
    }

    pub fn is_favorite(&self) -> bool {
        self.favorite.value().copied().unwrap_or_default()
    }

    pub fn is_bookmarked(&self, chapter: &str) -> bool {
        self.bookmarks
            .value()
            .is_some_and(|bookmarks| bookmarks.contains(chapter))
    }

    pub fn bookmark_count(&self) -> usize {
        self.bookmarks.value().map_or(0, HashSet::len)
    }

    pub fn history(&self) -> Option<&ReadingHistoryEntry> {
        self.history.value()?.as_ref()
    }

    /// The chapter "Continue" opens and the list highlights.
    pub fn resume(&self, cx: &App) -> Option<&RawChapter> {
        let session = cx.services().session.read(cx);
        resume(self.all_chapters(), session.last_opened(&self.path))
    }

    pub fn sort(&self) -> (ChapterSort, SortDir) {
        self.sort
    }

    pub fn tab(&self) -> ChapterTab {
        self.tab
    }

    pub fn selection(&self) -> Option<&HashSet<String>> {
        self.selection.as_ref()
    }

    // --- coming and going ------------------------------------------------

    /// The page is shown: lists the chapters again (what was listed before
    /// stays on screen meanwhile) and looks for new ComicInfo.xml files.
    pub fn enter(&mut self, cx: &mut Context<Self>) {
        self.visible = true;
        let first = self.favorite.is_first_load();
        self.load(
            Stale {
                chapters: true,
                history: first || self.stale.history,
                marks: first || self.stale.marks,
            },
            cx,
        );
        self.stale = Stale::default();
        self.refresh_info(cx);
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.visible = false;
        self.stop_selecting(cx);
    }

    /// The Refresh button: reads the disk again, past every cache.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        cx.backend().forget_listings();
        self.load(
            Stale {
                chapters: true,
                history: true,
                marks: true,
            },
            cx,
        );
        self.refresh_info(cx);
    }

    fn load(&mut self, stale: Stale, cx: &mut Context<Self>) {
        if !self.visible {
            self.stale.chapters |= stale.chapters;
            self.stale.history |= stale.history;
            self.stale.marks |= stale.marks;
            return;
        }
        let backend = cx.backend();
        if stale.chapters {
            let chapters = backend.chapters(self.path.clone(), cx);
            Query::load(
                self,
                |this| &mut this.chapters,
                chapters,
                cx,
                Self::refilter,
            );
        }
        if stale.history {
            let (history, path) = (backend.history(cx), self.path.clone());
            let own = cx.background_executor().spawn(async move {
                let entries = history.await?;
                Ok(entries
                    .into_iter()
                    .find(|entry| entry.comic_source_path == path))
            });
            Query::load(self, |this| &mut this.history, own, cx, |_, _| {});
        }
        if stale.marks {
            let (favorites, path) = (backend.favorites(cx), self.path.clone());
            let favorite = cx.background_executor().spawn(async move {
                let favorites = favorites.await?;
                Ok(favorites.iter().any(|item| item.comic_source_path == path))
            });
            Query::load(self, |this| &mut this.favorite, favorite, cx, |_, _| {});
            let bookmarks = backend.chapter_bookmarks(self.path.clone(), cx);
            let bookmarks = cx
                .background_executor()
                .spawn(async move { Ok(HashSet::from_iter(bookmarks.await?)) });
            Query::load(
                self,
                |this| &mut this.bookmarks,
                bookmarks,
                cx,
                Self::refilter,
            );
        }
    }

    /// Shows what is stored from ComicInfo.xml, then reads files that changed.
    /// New titles or credits load the page again, and so does the discovery
    /// that this is a comic the app knows under an older name.
    fn refresh_info(&mut self, cx: &mut Context<Self>) {
        let backend = cx.backend();
        if self.info.is_first_load() {
            let info = backend.comic_info(self.path.clone(), cx);
            Query::load(self, |this| &mut this.info, info, cx, |_, _| {});
        }
        let refreshed = backend.refresh_comic_info(self.path.clone(), cx);
        cx.spawn(async move |this, cx| {
            // Metadata never gets in the way of the page.
            if !refreshed.await.unwrap_or(false) {
                return;
            }
            this.update(cx, |this, cx| {
                let info = cx.backend().comic_info(this.path.clone(), cx);
                Query::load(this, |this| &mut this.info, info, cx, |_, _| {});
                // Chapter titles and the library's genres come from there too,
                // and a comic that was renamed gets its progress and marks
                // back.
                let events = cx.services().events.clone();
                let comic = Some(this.path.clone());
                for event in [
                    AppEvent::LibraryChanged {
                        listing: true,
                        comics: vec![this.path.clone()],
                    },
                    AppEvent::ProgressChanged {
                        comic: comic.clone(),
                    },
                    AppEvent::MarksChanged { comic },
                ] {
                    events.emit(event, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn on_event(&mut self, event: &AppEvent, cx: &mut Context<Self>) {
        let concerns =
            |comic: &Option<String>| comic.as_ref().is_none_or(|path| *path == self.path);
        let stale = match event {
            AppEvent::LibraryChanged { listing, comics }
                if comics.contains(&self.path) || (*listing && comics.is_empty()) =>
            {
                Stale {
                    chapters: true,
                    ..Stale::default()
                }
            }
            AppEvent::ProgressChanged { comic } if concerns(comic) => Stale {
                chapters: true,
                history: true,
                marks: false,
            },
            AppEvent::MarksChanged { comic } if concerns(comic) => Stale {
                marks: true,
                ..Stale::default()
            },
            _ => return,
        };
        self.load(stale, cx);
    }

    // --- the list ------------------------------------------------------

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let none = HashSet::new();
        self.shown = shown_chapters(
            self.all_chapters(),
            self.bookmarks.value().unwrap_or(&none),
            &self.search,
            self.tab,
            self.sort,
        );
        self.untick_what_is_gone();
        cx.notify();
    }

    pub fn set_search(&mut self, text: String, cx: &mut Context<Self>) {
        if self.search != text {
            self.search = text;
            self.refilter(cx);
        }
    }

    pub fn set_tab(&mut self, tab: ChapterTab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.refilter(cx);
    }

    /// Sorts this comic's chapters, and those of comics opened from now on.
    pub fn set_sort(&mut self, sort: (ChapterSort, SortDir), cx: &mut Context<Self>) {
        self.sort = sort;
        cx.update_prefs(|prefs| prefs.chapter_sort = sort);
        self.refilter(cx);
    }

    // --- reading and marking ---------------------------------------------

    /// Opens a chapter in the reader.
    pub fn open(&mut self, chapter: String, cx: &mut Context<Self>) {
        let opening = cx.backend().open_chapter(self.path.clone(), chapter, cx);
        cx.spawn(async move |_, cx| match opening.await {
            Ok(id) => cx.update(|cx| cx.go(Route::Reader(id))),
            Err(error) => log::warn!("opening a chapter: {error}"),
        })
        .detach();
    }

    pub fn continue_reading(&mut self, cx: &mut Context<Self>) {
        if let Some(chapter) = self.resume(cx).map(|it| it.source_path.clone()) {
            self.open(chapter, cx);
        }
    }

    pub fn start_from_beginning(&mut self, cx: &mut Context<Self>) {
        let first = self
            .all_chapters()
            .iter()
            .min_by_key(|chapter| chapter.chapter_index);
        if let Some(chapter) = first.map(|it| it.source_path.clone()) {
            self.open(chapter, cx);
        }
    }

    pub fn toggle_favorite(&mut self, cx: &mut Context<Self>) {
        let on = !self.is_favorite();
        // Shown at once; the event that follows brings the stored state.
        self.favorite.set(on);
        cx.backend()
            .set_favorite(self.path.clone(), on, cx)
            .detach();
        cx.notify();
    }

    pub fn toggle_bookmark(&mut self, chapter: String, cx: &mut Context<Self>) {
        let on = !self.is_bookmarked(&chapter);
        cx.backend()
            .set_chapter_bookmark(self.path.clone(), chapter, on, cx)
            .detach();
    }

    /// Marks chapters read or unread. "Continue" and the history keep
    /// following what was read in the reader.
    pub fn mark(&mut self, chapters: Vec<String>, is_read: bool, cx: &mut Context<Self>) {
        if !chapters.is_empty() {
            cx.backend()
                .set_chapters_read(self.path.clone(), chapters, is_read, cx)
                .detach();
        }
    }

    pub fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        let all = self
            .all_chapters()
            .iter()
            .map(|chapter| chapter.source_path.clone())
            .collect();
        self.mark(all, true, cx);
    }

    /// Marks everything before a chapter, in reading order, as read.
    pub fn mark_previous_read(&mut self, chapter: &str, cx: &mut Context<Self>) {
        let chapters = self.all_chapters();
        if let Some(chapter) = chapters.iter().find(|it| it.source_path == chapter) {
            self.mark(chapters_before(chapters, chapter), true, cx);
        }
    }

    /// Forgets the comic's progress: it leaves the history and "Continue"
    /// starts from the first chapter. Asked for behind a confirmation.
    pub fn reset_progress(&mut self, cx: &mut Context<Self>) {
        let session = cx.services().session.clone();
        session.update(cx, |session, cx| session.forget_opened(&self.path, cx));
        cx.backend().reset_progress(self.path.clone(), cx).detach();
    }

    // --- selection mode ------------------------------------------------

    pub fn start_selecting(&mut self, cx: &mut Context<Self>) {
        self.selection = Some(HashSet::new());
        cx.notify();
    }

    pub fn stop_selecting(&mut self, cx: &mut Context<Self>) {
        if self.selection.take().is_some() {
            cx.notify();
        }
    }

    pub fn toggle_selected(&mut self, chapter: &str, cx: &mut Context<Self>) {
        if let Some(selection) = &mut self.selection {
            if !selection.remove(chapter) {
                selection.insert(chapter.to_string());
            }
            cx.notify();
        }
    }

    /// Ticks every chapter the list shows.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selection = Some(self.shown().map(|it| it.source_path.clone()).collect());
        cx.notify();
    }

    /// Selecting ends with the last ticked chapter that was deleted.
    fn untick_what_is_gone(&mut self) {
        let Some(mut selection) = self.selection.take_if(|it| !it.is_empty()) else {
            return;
        };
        let chapters = self.all_chapters();
        selection.retain(|path| chapters.iter().any(|it| it.source_path == *path));
        if !selection.is_empty() {
            self.selection = Some(selection);
        }
    }

    /// The ticked chapters that can be deleted.
    pub fn deletable_selected(&self) -> impl Iterator<Item = &RawChapter> {
        self.all_chapters().iter().filter(|chapter| {
            has_own_source(chapter, &self.path)
                && self
                    .selection
                    .as_ref()
                    .is_some_and(|selection| selection.contains(&chapter.source_path))
        })
    }

    pub fn mark_selected(&mut self, is_read: bool, cx: &mut Context<Self>) {
        if let Some(selection) = self.selection.take() {
            self.mark(selection.into_iter().collect(), is_read, cx);
            cx.notify();
        }
    }
}
