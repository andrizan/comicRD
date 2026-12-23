//! The user's settings: typed here, stored as JSON values under the keys the
//! app has always used, so a database from the Flutter app keeps its settings.

mod keys;
mod store;

pub use keys::PrefKey;
pub use store::PrefsStore;

use crate::{
    i18n::Locale,
    services::model::{SortBy, SortDir},
};

/// Limits of the reader's zoom and page gap.
pub const ZOOM_RANGE: (f32, f32) = (0.2, 1.5);
pub const PAGE_GAP_RANGE: (f32, f32) = (0., 80.);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
    #[default]
    System,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibraryTab {
    #[default]
    Library,
    History,
    Favorites,
}

/// Which comics the library lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibraryFilter {
    #[default]
    All,
    Unread,
    Reading,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisplayMode {
    #[default]
    Grid,
    List,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChapterSort {
    #[default]
    Number,
    Name,
    FolderDate,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub appearance: Appearance,
    pub locale: Locale,
    pub zoom: f32,
    pub page_gap: f32,
    pub unlimited_scroll: bool,
    pub force_portrait: bool,
    pub library_folder: String,
    pub library_tab: LibraryTab,
    pub library_filter: LibraryFilter,
    pub library_sort: (SortBy, SortDir),
    pub library_display: DisplayMode,
    pub favorites_sort: (SortBy, SortDir),
    pub favorites_display: DisplayMode,
    pub chapter_sort: (ChapterSort, SortDir),
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            locale: Locale::En,
            zoom: 1.,
            page_gap: 20.,
            unlimited_scroll: false,
            force_portrait: false,
            library_folder: String::new(),
            library_tab: LibraryTab::default(),
            library_filter: LibraryFilter::default(),
            library_sort: (SortBy::Name, SortDir::Asc),
            library_display: DisplayMode::default(),
            favorites_sort: (SortBy::Name, SortDir::Asc),
            favorites_display: DisplayMode::default(),
            chapter_sort: (ChapterSort::default(), SortDir::Asc),
        }
    }
}
