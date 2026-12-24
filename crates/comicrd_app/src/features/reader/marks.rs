//! What is marked of the page being read: the page's bookmark, the chapter's
//! and the comic's favourite star.

use std::collections::{BTreeMap, HashSet};

use comicrd_ui::Marked;
use gpui_kit::{App, AppContext as _, Context, Entity, Subscription};

use crate::services::{ServicesExt as _, events::AppEvent, model::PageBookmark, query::Query};

/// How many of the three marks are set, and whether the chapter's is. A
/// favourite comic has one in every chapter, so a number alone would not tell
/// a bookmarked chapter from the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarkLevel {
    #[default]
    None,
    Some,
    /// Not all, but the chapter's.
    Chapter,
    All,
}

impl MarkLevel {
    pub fn of(page: bool, chapter: bool, favorite: bool) -> Self {
        match (page, chapter, favorite) {
            (true, true, true) => Self::All,
            (_, true, _) => Self::Chapter,
            (false, false, false) => Self::None,
            _ => Self::Some,
        }
    }

    /// What the button that opens the marks shows.
    pub fn shown(self) -> Marked {
        match self {
            Self::None => Marked::None,
            Self::Some => Marked::Some,
            Self::Chapter => Marked::Icon,
            Self::All => Marked::All,
        }
    }
}

/// The marks of one chapter and its comic.
pub struct Marks {
    comic: String,
    chapter: i64,
    chapter_path: String,
    /// Bookmark ids by page.
    pages: Query<BTreeMap<u32, i64>>,
    chapters: Query<HashSet<String>>,
    favorite: Query<bool>,
    _events: Subscription,
}

impl Marks {
    pub fn new(comic: String, chapter: i64, chapter_path: String, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let events = cx.services().events.clone();
            let mut this = Self {
                comic,
                chapter,
                chapter_path,
                pages: Query::default(),
                chapters: Query::default(),
                favorite: Query::default(),
                _events: events.subscribe(cx, Self::on_event),
            };
            this.reload(cx);
            this
        })
    }

    pub fn is_page_marked(&self, page: u32) -> bool {
        self.pages
            .value()
            .is_some_and(|pages| pages.contains_key(&page))
    }

    pub fn marked_pages(&self) -> impl Iterator<Item = u32> + '_ {
        self.pages
            .value()
            .into_iter()
            .flat_map(|pages| pages.keys().copied())
    }

    pub fn is_chapter_marked(&self) -> bool {
        self.chapters
            .value()
            .is_some_and(|chapters| chapters.contains(&self.chapter_path))
    }

    pub fn is_favorite(&self) -> bool {
        self.favorite.value().copied().unwrap_or_default()
    }

    pub fn level(&self, page: u32) -> MarkLevel {
        MarkLevel::of(
            self.is_page_marked(page),
            self.is_chapter_marked(),
            self.is_favorite(),
        )
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let backend = cx.backend();
        let pages = backend.page_bookmarks(self.chapter, cx);
        let pages = cx
            .background_executor()
            .spawn(async move { Ok(pages.await?.iter().filter_map(by_page).collect()) });
        Query::load(self, |this| &mut this.pages, pages, cx, |_, _| {});

        let chapters = backend.chapter_bookmarks(self.comic.clone(), cx);
        let chapters = cx
            .background_executor()
            .spawn(async move { Ok(HashSet::from_iter(chapters.await?)) });
        Query::load(self, |this| &mut this.chapters, chapters, cx, |_, _| {});

        let (favorites, comic) = (backend.favorites(cx), self.comic.clone());
        let favorite = cx.background_executor().spawn(async move {
            let favorites = favorites.await?;
            Ok(favorites.iter().any(|it| it.comic_source_path == comic))
        });
        Query::load(self, |this| &mut this.favorite, favorite, cx, |_, _| {});
    }

    fn on_event(&mut self, event: &AppEvent, cx: &mut Context<Self>) {
        if let AppEvent::MarksChanged { comic } = event
            && comic.as_ref().is_none_or(|comic| *comic == self.comic)
        {
            self.reload(cx);
        }
    }

    /// Bookmarking a page bookmarks its chapter too; taking the page's mark
    /// off leaves the chapter's alone.
    pub fn toggle_page(&mut self, page: u32, cx: &mut Context<Self>) {
        let backend = cx.backend();
        let marked = self
            .pages
            .value()
            .and_then(|pages| pages.get(&page).copied());
        match marked {
            Some(bookmark) => backend
                .remove_page_bookmark(self.comic.clone(), bookmark, cx)
                .detach(),
            None => backend
                .add_page_bookmark(self.comic.clone(), self.chapter, i64::from(page), cx)
                .detach(),
        }
    }

    pub fn toggle_chapter(&mut self, cx: &mut Context<Self>) {
        let on = !self.is_chapter_marked();
        cx.backend()
            .set_chapter_bookmark(self.comic.clone(), self.chapter_path.clone(), on, cx)
            .detach();
    }

    pub fn toggle_favorite(&mut self, cx: &mut Context<Self>) {
        let on = !self.is_favorite();
        cx.backend()
            .set_favorite(self.comic.clone(), on, cx)
            .detach();
    }
}

fn by_page(bookmark: &PageBookmark) -> Option<(u32, i64)> {
    Some((u32::try_from(bookmark.page).ok()?, bookmark.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_button_tells_a_bookmarked_chapter_from_a_favorite() {
        let of = MarkLevel::of;
        assert_eq!(of(false, false, false), MarkLevel::None);
        assert_eq!(of(false, false, true), MarkLevel::Some);
        assert_eq!(of(true, false, true), MarkLevel::Some);
        assert_eq!(of(false, true, false), MarkLevel::Chapter);
        assert_eq!(of(false, true, true), MarkLevel::Chapter);
        assert_eq!(of(true, true, false), MarkLevel::Chapter);
        assert_eq!(of(true, true, true), MarkLevel::All);
    }
}
