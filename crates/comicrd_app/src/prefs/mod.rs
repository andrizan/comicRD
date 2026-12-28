//! The user's settings: typed here, stored as JSON values under the keys the
//! app has always used, so a database from 2.x keeps its settings.

mod keys;
mod store;

pub use keys::PrefKey;
pub use store::PrefsStore;

use comicrd_ui::Style;

use crate::{
    i18n::Locale,
    services::model::{SortBy, SortDir},
};

/// Limits of the reader's zoom and page gap.
pub const ZOOM_RANGE: (f32, f32) = (0.2, 1.5);
pub const PAGE_GAP_RANGE: (f32, f32) = (0., 80.);
/// How much the pages can be dimmed.
pub const DIM_RANGE: (f32, f32) = (0., 0.8);
/// How fast the reader scrolls by itself, in logical pixels per second.
pub const AUTO_SCROLL_RANGE: (f32, f32) = (30., 600.);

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
    Size,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub appearance: Appearance,
    pub style: Style,
    pub locale: Locale,
    pub zoom: f32,
    pub page_gap: f32,
    pub unlimited_scroll: bool,
    pub force_portrait: bool,
    /// How dark the pages are made, from nothing to 1. Only the reader of the
    /// Graphite style has a control for it, and only there it counts.
    pub dim: f32,
    pub auto_scroll_speed: f32,
    pub library_folder: String,
    pub library_tab: LibraryTab,
    pub library_filter: LibraryFilter,
    pub library_sort: (SortBy, SortDir),
    pub library_display: DisplayMode,
    pub favorites_sort: (SortBy, SortDir),
    pub favorites_display: DisplayMode,
    pub chapter_sort: (ChapterSort, SortDir),
    /// The version of a release the user does not want to hear about.
    pub ignored_release: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            style: Style::default(),
            locale: Locale::En,
            zoom: 1.,
            page_gap: 20.,
            unlimited_scroll: false,
            force_portrait: false,
            dim: 0.,
            auto_scroll_speed: 150.,
            library_folder: String::new(),
            library_tab: LibraryTab::default(),
            library_filter: LibraryFilter::default(),
            library_sort: (SortBy::Name, SortDir::Asc),
            library_display: DisplayMode::default(),
            favorites_sort: (SortBy::Name, SortDir::Asc),
            favorites_display: DisplayMode::default(),
            chapter_sort: (ChapterSort::default(), SortDir::Asc),
            ignored_release: String::new(),
        }
    }
}
