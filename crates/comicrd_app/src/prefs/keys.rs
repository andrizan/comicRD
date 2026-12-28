//! The stored name and format of every setting.

use comicrd_ui::Style;
use serde_json::{Value, json};

use super::{
    AUTO_SCROLL_RANGE, Appearance, ChapterSort, DIM_RANGE, DisplayMode, LibraryFilter, LibraryTab,
    PAGE_GAP_RANGE, Prefs, ZOOM_RANGE,
};
use crate::{
    i18n::Locale,
    services::model::{SortBy, SortDir},
};

/// One stored setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrefKey {
    Appearance,
    Locale,
    Zoom,
    PageGap,
    UnlimitedScroll,
    ForcePortrait,
    Style,
    Dim,
    AutoScrollSpeed,
    LibraryFolder,
    LibraryTab,
    LibraryFilter,
    LibrarySortBy,
    LibrarySortDir,
    LibraryDisplay,
    FavoritesSortBy,
    FavoritesSortDir,
    FavoritesDisplay,
    ChapterSortBy,
    ChapterSortDir,
    IgnoredRelease,
}

impl PrefKey {
    pub const ALL: [Self; 21] = [
        Self::Appearance,
        Self::Locale,
        Self::Zoom,
        Self::PageGap,
        Self::UnlimitedScroll,
        Self::ForcePortrait,
        Self::Style,
        Self::Dim,
        Self::AutoScrollSpeed,
        Self::LibraryFolder,
        Self::LibraryTab,
        Self::LibraryFilter,
        Self::LibrarySortBy,
        Self::LibrarySortDir,
        Self::LibraryDisplay,
        Self::FavoritesSortBy,
        Self::FavoritesSortDir,
        Self::FavoritesDisplay,
        Self::ChapterSortBy,
        Self::ChapterSortDir,
        Self::IgnoredRelease,
    ];

    /// The key in the database.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Appearance => "app_theme",
            Self::Locale => "app_locale",
            Self::Zoom => "default_zoom",
            Self::PageGap => "page_gap",
            Self::UnlimitedScroll => "unlimited_scroll",
            Self::ForcePortrait => "force_portrait",
            Self::Style => "app_style",
            Self::Dim => "page_dim",
            Self::AutoScrollSpeed => "auto_scroll_speed",
            Self::LibraryFolder => "library_source_input",
            Self::LibraryTab => "library_selected_tab",
            Self::LibraryFilter => "library_view_mode",
            Self::LibrarySortBy => "library_sort_by",
            Self::LibrarySortDir => "library_sort_dir",
            Self::LibraryDisplay => "library_display_mode",
            Self::FavoritesSortBy => "favorites_sort_by",
            Self::FavoritesSortDir => "favorites_sort_dir",
            Self::FavoritesDisplay => "favorites_display_mode",
            Self::ChapterSortBy => "chapter_sort_by",
            Self::ChapterSortDir => "chapter_sort_dir",
            Self::IgnoredRelease => "ignored_release",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|key| key.name() == name)
    }

    /// The setting as stored: a JSON value, in the exact form 2.x writes
    /// it.
    pub fn encode(self, prefs: &Prefs) -> String {
        match self {
            Self::Appearance => text(match prefs.appearance {
                Appearance::Light => "light",
                Appearance::Dark => "dark",
                Appearance::System => "system",
            }),
            Self::Locale => text(prefs.locale.code()),
            Self::Zoom => format!("{:.1}", prefs.zoom),
            Self::PageGap => format!("{:.0}", prefs.page_gap),
            Self::UnlimitedScroll => prefs.unlimited_scroll.to_string(),
            Self::ForcePortrait => prefs.force_portrait.to_string(),
            Self::Style => text(match prefs.style {
                Style::Soft => "soft",
                Style::Graphite => "graphite",
            }),
            Self::Dim => format!("{:.2}", prefs.dim),
            Self::AutoScrollSpeed => format!("{:.0}", prefs.auto_scroll_speed),
            Self::LibraryFolder => text(&prefs.library_folder),
            Self::LibraryTab => text(match prefs.library_tab {
                LibraryTab::Library => "library",
                LibraryTab::History => "history",
                LibraryTab::Favorites => "favorites",
            }),
            Self::LibraryFilter => text(match prefs.library_filter {
                LibraryFilter::All => "all",
                LibraryFilter::Unread => "unread",
                LibraryFilter::Reading => "reading",
            }),
            Self::LibrarySortBy => sort_by_text(prefs.library_sort.0),
            Self::LibrarySortDir => sort_dir_text(prefs.library_sort.1),
            Self::LibraryDisplay => display_text(prefs.library_display),
            Self::FavoritesSortBy => sort_by_text(prefs.favorites_sort.0),
            Self::FavoritesSortDir => sort_dir_text(prefs.favorites_sort.1),
            Self::FavoritesDisplay => display_text(prefs.favorites_display),
            Self::ChapterSortBy => text(match prefs.chapter_sort.0 {
                ChapterSort::Number => "chapter_index",
                ChapterSort::Name => "name",
                ChapterSort::FolderDate => "folder_date",
                ChapterSort::Size => "size",
            }),
            Self::ChapterSortDir => sort_dir_text(prefs.chapter_sort.1),
            Self::IgnoredRelease => text(&prefs.ignored_release),
        }
    }

    /// Reads a stored value into `prefs`. Anything that is not a value of this
    /// setting leaves it as it is.
    pub fn decode(self, stored: &str, prefs: &mut Prefs) {
        // A value that is not JSON is taken as plain text.
        let value: Value = serde_json::from_str(stored).unwrap_or_else(|_| json!(stored));
        let word = value.as_str().unwrap_or_default();
        match self {
            Self::Appearance => {
                prefs.appearance = match word {
                    "light" => Appearance::Light,
                    "dark" => Appearance::Dark,
                    "system" => Appearance::System,
                    _ => return,
                }
            }
            Self::Locale => prefs.locale = Locale::from_code(word),
            Self::Zoom => {
                if let Some(zoom) = number(&value) {
                    prefs.zoom = zoom.clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
                }
            }
            Self::PageGap => {
                if let Some(gap) = number(&value) {
                    prefs.page_gap = gap.clamp(PAGE_GAP_RANGE.0, PAGE_GAP_RANGE.1);
                }
            }
            Self::UnlimitedScroll => {
                if let Some(on) = flag(&value) {
                    prefs.unlimited_scroll = on;
                }
            }
            Self::ForcePortrait => {
                if let Some(on) = flag(&value) {
                    prefs.force_portrait = on;
                }
            }
            Self::Style => {
                prefs.style = match word {
                    "soft" => Style::Soft,
                    "graphite" => Style::Graphite,
                    _ => return,
                }
            }
            Self::Dim => {
                if let Some(dim) = number(&value) {
                    prefs.dim = dim.clamp(DIM_RANGE.0, DIM_RANGE.1);
                }
            }
            Self::AutoScrollSpeed => {
                if let Some(speed) = number(&value) {
                    prefs.auto_scroll_speed = speed.clamp(AUTO_SCROLL_RANGE.0, AUTO_SCROLL_RANGE.1);
                }
            }
            Self::LibraryFolder => prefs.library_folder = word.to_string(),
            Self::LibraryTab => {
                prefs.library_tab = match word {
                    "library" => LibraryTab::Library,
                    "history" => LibraryTab::History,
                    "favorites" => LibraryTab::Favorites,
                    _ => return,
                }
            }
            Self::LibraryFilter => {
                prefs.library_filter = match word {
                    "all" => LibraryFilter::All,
                    "unread" => LibraryFilter::Unread,
                    "reading" => LibraryFilter::Reading,
                    _ => return,
                }
            }
            Self::LibrarySortBy => set(&mut prefs.library_sort.0, sort_by(word)),
            Self::LibrarySortDir => set(&mut prefs.library_sort.1, sort_dir(word)),
            Self::LibraryDisplay => set(&mut prefs.library_display, display(word)),
            Self::FavoritesSortBy => set(&mut prefs.favorites_sort.0, sort_by(word)),
            Self::FavoritesSortDir => set(&mut prefs.favorites_sort.1, sort_dir(word)),
            Self::FavoritesDisplay => set(&mut prefs.favorites_display, display(word)),
            Self::ChapterSortBy => {
                prefs.chapter_sort.0 = match word {
                    "chapter_index" => ChapterSort::Number,
                    "name" => ChapterSort::Name,
                    "folder_date" => ChapterSort::FolderDate,
                    "size" => ChapterSort::Size,
                    _ => return,
                }
            }
            Self::ChapterSortDir => set(&mut prefs.chapter_sort.1, sort_dir(word)),
            Self::IgnoredRelease => prefs.ignored_release = word.to_string(),
        }
    }
}

fn set<T>(field: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *field = value;
    }
}

fn text(value: &str) -> String {
    json!(value).to_string()
}

fn number(value: &Value) -> Option<f32> {
    let number = match value {
        Value::String(text) => text.parse().ok()?,
        other => other.as_f64()? as f32,
    };
    number.is_finite().then_some(number)
}

fn flag(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(on) => Some(*on),
        Value::String(text) => Some(text.eq_ignore_ascii_case("true")),
        _ => None,
    }
}

fn sort_by_text(value: SortBy) -> String {
    text(match value {
        SortBy::Name => "name",
        SortBy::FolderDate => "folder_date",
        SortBy::Size => "size",
    })
}

fn sort_by(word: &str) -> Option<SortBy> {
    match word {
        "name" => Some(SortBy::Name),
        "folder_date" => Some(SortBy::FolderDate),
        "size" => Some(SortBy::Size),
        _ => None,
    }
}

fn sort_dir_text(value: SortDir) -> String {
    text(match value {
        SortDir::Asc => "asc",
        SortDir::Desc => "desc",
    })
}

fn sort_dir(word: &str) -> Option<SortDir> {
    match word {
        "asc" => Some(SortDir::Asc),
        "desc" => Some(SortDir::Desc),
        _ => None,
    }
}

fn display_text(value: DisplayMode) -> String {
    text(match value {
        DisplayMode::Grid => "grid",
        DisplayMode::List => "list",
    })
}

fn display(word: &str) -> Option<DisplayMode> {
    match word {
        "grid" => Some(DisplayMode::Grid),
        "list" => Some(DisplayMode::List),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings that differ from the defaults everywhere.
    fn changed() -> Prefs {
        Prefs {
            appearance: Appearance::Dark,
            locale: Locale::Id,
            zoom: 0.7,
            page_gap: 0.,
            unlimited_scroll: true,
            force_portrait: true,
            style: Style::Graphite,
            dim: 0.35,
            auto_scroll_speed: 240.,
            library_folder: r"D:\Komik \ Baru".to_string(),
            library_tab: LibraryTab::Favorites,
            library_filter: LibraryFilter::Reading,
            library_sort: (SortBy::FolderDate, SortDir::Desc),
            library_display: DisplayMode::List,
            favorites_sort: (SortBy::FolderDate, SortDir::Desc),
            favorites_display: DisplayMode::List,
            chapter_sort: (ChapterSort::FolderDate, SortDir::Desc),
            ignored_release: "9.1.0".to_string(),
        }
    }

    #[test]
    fn every_setting_survives_being_stored() {
        let by_size = Prefs {
            library_sort: (SortBy::Size, SortDir::Desc),
            favorites_sort: (SortBy::Size, SortDir::Desc),
            chapter_sort: (ChapterSort::Size, SortDir::Desc),
            ..Prefs::default()
        };
        for prefs in [Prefs::default(), changed(), by_size] {
            // Start from the opposite, so a key that does nothing shows.
            let mut read = if prefs == Prefs::default() {
                changed()
            } else {
                Prefs::default()
            };
            for key in PrefKey::ALL {
                key.decode(&key.encode(&prefs), &mut read);
            }
            assert_eq!(read, prefs);
        }
    }

    #[test]
    fn values_are_written_the_way_2_x_writes_them() {
        let prefs = changed();
        for (key, stored) in [
            (PrefKey::Appearance, r#""dark""#),
            (PrefKey::Locale, r#""id""#),
            (PrefKey::Zoom, "0.7"),
            (PrefKey::PageGap, "0"),
            (PrefKey::UnlimitedScroll, "true"),
            (PrefKey::LibraryTab, r#""favorites""#),
            (PrefKey::LibrarySortBy, r#""folder_date""#),
            (PrefKey::ChapterSortBy, r#""folder_date""#),
        ] {
            assert_eq!(key.encode(&prefs), stored);
        }
        assert_eq!(PrefKey::PageGap.encode(&Prefs::default()), "20");
        assert_eq!(PrefKey::Zoom.encode(&Prefs::default()), "1.0");
    }

    #[test]
    fn numbers_and_switches_stored_as_text_are_understood() {
        let mut prefs = Prefs::default();
        PrefKey::Zoom.decode(r#""0.8""#, &mut prefs);
        PrefKey::UnlimitedScroll.decode(r#""True""#, &mut prefs);
        assert_eq!((prefs.zoom, prefs.unlimited_scroll), (0.8, true));
    }

    #[test]
    fn what_makes_no_sense_leaves_the_setting_alone() {
        for key in PrefKey::ALL {
            // Any text names a folder or a version, and any code but "id" is
            // English.
            if matches!(
                key,
                PrefKey::LibraryFolder | PrefKey::Locale | PrefKey::IgnoredRelease
            ) {
                continue;
            }
            for stored in ["", "null", "{}", r#""nonsense""#, "[1]"] {
                let mut prefs = changed();
                key.decode(stored, &mut prefs);
                let switch = matches!(key, PrefKey::UnlimitedScroll | PrefKey::ForcePortrait);
                if !(switch && (stored == r#""nonsense""# || stored.is_empty())) {
                    assert_eq!(prefs, changed(), "{key:?} from {stored:?}");
                }
            }
        }
    }

    #[test]
    fn numbers_stay_in_range() {
        let mut prefs = Prefs::default();
        PrefKey::Zoom.decode("9", &mut prefs);
        PrefKey::PageGap.decode("-4", &mut prefs);
        // Pages that are all black would look like a broken reader.
        PrefKey::Dim.decode("1", &mut prefs);
        PrefKey::AutoScrollSpeed.decode("0", &mut prefs);
        assert_eq!((prefs.zoom, prefs.page_gap), (1.5, 0.));
        assert_eq!((prefs.dim, prefs.auto_scroll_speed), (0.8, 30.));
    }

    #[test]
    fn names_lead_back_to_their_key() {
        for key in PrefKey::ALL {
            assert_eq!(PrefKey::named(key.name()), Some(key));
        }
        assert_eq!(PrefKey::named("unlimited_scroll_up"), None);
    }
}
