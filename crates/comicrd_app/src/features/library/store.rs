//! State of the library page: the listings, what is searched for and what is
//! left after filtering.

use std::collections::HashSet;

use gpui_kit::{App, AppContext as _, Context, Entity, Subscription};

use super::model::{Comics, matching_favorites, matching_history};
use crate::{
    prefs::{LibraryTab, PrefKey},
    services::{
        ServicesExt as _,
        events::AppEvent,
        model::{Favorite, LibrarySourceStatus, ReadingHistoryEntry},
        query::Query,
    },
};

/// Which listings are out of date.
#[derive(Clone, Copy, Debug, Default)]
struct Stale {
    comics: bool,
    history: bool,
    favorites: bool,
}

#[derive(Default)]
pub struct LibraryStore {
    status: Query<LibrarySourceStatus>,
    comics: Query<Comics>,
    history: Query<Vec<ReadingHistoryEntry>>,
    favorites: Query<Vec<Favorite>>,
    favorite_paths: HashSet<String>,
    /// What is typed into the search field of each tab.
    searches: [String; 3],
    /// Only for this session; a filter that outlives it would hide comics.
    genre: Option<String>,
    /// Comics left after searching and filtering.
    shown: Vec<usize>,
    /// While a chapter is being read nobody sees the listings, and every page
    /// turn changes them: they are only marked stale then and load again when
    /// the reader closes.
    paused: bool,
    stale: Stale,
    subscriptions: Vec<Subscription>,
}

impl LibraryStore {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let events = cx.services().events.clone();
            let mut this = Self::default();
            this.subscriptions
                .push(events.subscribe(cx, Self::on_event));
            this.reload(cx);
            this.show_last_listing(cx);
            this
        })
    }

    // --- reading -------------------------------------------------------

    pub fn status(&self) -> Option<&LibrarySourceStatus> {
        self.status.value()
    }

    /// Nothing is chosen as the library yet. Unknown until the first answer.
    pub fn is_unconfigured(&self) -> bool {
        self.status().is_some_and(|status| !status.configured)
    }

    /// Why the library folder cannot be read, if it cannot.
    pub fn source_error(&self) -> Option<&str> {
        self.status
            .error()
            .or_else(|| self.status()?.error.as_deref())
    }

    pub fn comics(&self) -> &Query<Comics> {
        &self.comics
    }

    pub fn history(&self) -> &Query<Vec<ReadingHistoryEntry>> {
        &self.history
    }

    pub fn favorites(&self) -> &Query<Vec<Favorite>> {
        &self.favorites
    }

    pub fn favorite_paths(&self) -> &HashSet<String> {
        &self.favorite_paths
    }

    /// The comics left after searching and filtering, as indices into
    /// [`Self::comics`].
    pub fn shown(&self) -> &[usize] {
        &self.shown
    }

    pub fn genre(&self) -> Option<&str> {
        self.genre.as_deref()
    }

    pub fn search(&self, tab: LibraryTab) -> &str {
        &self.searches[tab as usize]
    }

    /// History entries that match the search of the history tab.
    pub fn shown_history(&self) -> Vec<&ReadingHistoryEntry> {
        let entries = self.history.value().map_or(&[][..], Vec::as_slice);
        matching_history(entries, self.search(LibraryTab::History))
    }

    /// Favourites that match the search of their tab, sorted as chosen.
    pub fn shown_favorites(&self, cx: &App) -> Vec<&Favorite> {
        let none = Comics::default();
        matching_favorites(
            self.favorites.value().map_or(&[][..], Vec::as_slice),
            self.comics.value().unwrap_or(&none),
            self.search(LibraryTab::Favorites),
            cx.prefs().favorites_sort,
        )
    }

    /// The chapters to offer on the "Continue Reading" shelf: the last one of
    /// each comic that is not finished.
    pub fn unfinished(&self) -> impl Iterator<Item = &ReadingHistoryEntry> {
        self.history
            .value()
            .into_iter()
            .flatten()
            .filter(|entry| !entry.is_read)
    }

    // --- changing ------------------------------------------------------

    pub fn set_search(&mut self, tab: LibraryTab, text: String, cx: &mut Context<Self>) {
        if self.searches[tab as usize] != text {
            self.searches[tab as usize] = text;
            self.refilter(cx);
        }
    }

    /// Filters by a genre, or clears the filter when it is the one in use.
    pub fn toggle_genre(&mut self, genre: &str, cx: &mut Context<Self>) {
        self.genre = (self.genre.as_deref() != Some(genre)).then(|| genre.to_string());
        self.refilter(cx);
    }

    /// Stops reloading while a chapter is being read; afterwards loads what
    /// changed meanwhile.
    pub fn set_paused(&mut self, paused: bool, cx: &mut Context<Self>) {
        if self.paused == paused {
            return;
        }
        self.paused = paused;
        if !paused {
            let stale = std::mem::take(&mut self.stale);
            self.load(stale, cx);
        }
    }

    /// The Refresh button: reads the disk again, past every cache.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        cx.backend().forget_listings();
        self.reload(cx);
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.load(
            Stale {
                comics: true,
                history: true,
                favorites: true,
            },
            cx,
        );
    }

    fn load(&mut self, stale: Stale, cx: &mut Context<Self>) {
        if self.paused {
            self.stale.comics |= stale.comics;
            self.stale.history |= stale.history;
            self.stale.favorites |= stale.favorites;
            return;
        }
        let backend = cx.backend();
        if stale.comics {
            let status = backend.library_status(cx);
            Query::load(self, |this| &mut this.status, status, cx, Self::load_comics);
        }
        if stale.history {
            let history = backend.history(cx);
            Query::load(self, |this| &mut this.history, history, cx, |_, _| {});
        }
        if stale.favorites {
            let favorites = backend.favorites(cx);
            Query::load(
                self,
                |this| &mut this.favorites,
                favorites,
                cx,
                |this, _| {
                    this.favorite_paths = this
                        .favorites
                        .value()
                        .into_iter()
                        .flatten()
                        .map(|item| item.comic_source_path.clone())
                        .collect();
                },
            );
        }
    }

    /// Fills the page with the listing of the last time until the disk has
    /// answered: a hard disk that was just switched on takes seconds.
    fn show_last_listing(&self, cx: &mut Context<Self>) {
        let (by, dir) = cx.prefs().library_sort;
        let last = cx.backend().last_library_comics(by, dir, cx);
        let last = cx
            .background_executor()
            .spawn(async move { last.await.map(|last| last.map(Comics::new)) });
        cx.spawn(async move |this, cx| {
            let Ok(Some(comics)) = last.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.comics.show_meanwhile(comics) {
                    this.refilter(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Lists the comics once the folder is known to be readable.
    fn load_comics(&mut self, cx: &mut Context<Self>) {
        if self
            .status()
            .is_none_or(|status| !status.configured || status.error.is_some())
        {
            self.comics.set(Comics::default());
            self.refilter(cx);
            return;
        }
        let (by, dir) = cx.prefs().library_sort;
        let listing = cx.backend().library_comics(by, dir, cx);
        let comics = cx
            .background_executor()
            .spawn(async move { listing.await.map(Comics::new) });
        Query::load(self, |this| &mut this.comics, comics, cx, Self::refilter);
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let filter = cx.prefs().library_filter;
        self.shown = self.comics.value().map_or_else(Vec::new, |comics| {
            comics.matching(
                &self.searches[LibraryTab::Library as usize],
                filter,
                self.genre.as_deref(),
            )
        });
        cx.notify();
    }

    fn on_event(&mut self, event: &AppEvent, cx: &mut Context<Self>) {
        let stale = match event {
            AppEvent::LibraryChanged { listing, comics } => Stale {
                comics: *listing || !comics.is_empty(),
                ..Stale::default()
            },
            AppEvent::ProgressChanged { .. } => Stale {
                comics: true,
                history: true,
                ..Stale::default()
            },
            AppEvent::MarksChanged { .. } => Stale {
                favorites: true,
                ..Stale::default()
            },
            AppEvent::PrefsChanged(PrefKey::LibrarySortBy | PrefKey::LibrarySortDir) => {
                self.load_comics(cx);
                return;
            }
            AppEvent::PrefsChanged(PrefKey::LibraryFilter) => {
                self.refilter(cx);
                return;
            }
            _ => return,
        };
        self.load(stale, cx);
    }
}
