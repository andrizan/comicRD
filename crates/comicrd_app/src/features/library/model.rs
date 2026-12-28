//! What the library page shows, worked out from the listings. No UI, no IO.

use std::collections::{HashMap, HashSet};

use jiff::civil::Date;

use crate::{
    format,
    i18n::Strings,
    prefs::LibraryFilter,
    services::model::{Favorite, RawComic, ReadingHistoryEntry, SortBy, SortDir},
};

/// At most this many genres are offered as filters, the most common first.
const GENRE_LIMIT: usize = 12;

/// The listed comics with what searching them needs worked out once.
#[derive(Default)]
pub struct Comics {
    list: Vec<RawComic>,
    /// Title and path of each comic in lower case, a line each.
    haystacks: Vec<String>,
    by_path: HashMap<String, usize>,
    pub total_size: i64,
    pub counts: Counts,
}

/// How many comics each filter leaves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub all: usize,
    pub reading: usize,
    pub unread: usize,
}

impl Comics {
    pub fn new(list: Vec<RawComic>) -> Self {
        let counts = Counts {
            all: list.len(),
            reading: list.iter().filter(|c| is_reading(c)).count(),
            unread: list.iter().filter(|c| is_unread(c)).count(),
        };
        Self {
            haystacks: list
                .iter()
                .map(|comic| haystack(&comic.title, &comic.source_path))
                .collect(),
            by_path: list
                .iter()
                .enumerate()
                .map(|(at, comic)| (comic.source_path.clone(), at))
                .collect(),
            total_size: list.iter().map(|comic| comic.size_bytes).sum(),
            counts,
            list,
        }
    }

    pub fn get(&self, at: usize) -> Option<&RawComic> {
        self.list.get(at)
    }

    pub fn by_path(&self, path: &str) -> Option<&RawComic> {
        self.by_path.get(path).map(|&at| &self.list[at])
    }

    /// The comics that pass the search, the filter and the genre, in listing
    /// order.
    pub fn matching(&self, query: &str, filter: LibraryFilter, genre: Option<&str>) -> Vec<usize> {
        let query = needle(query);
        (0..self.list.len())
            .filter(|&at| {
                let comic = &self.list[at];
                self.haystacks[at].contains(&query)
                    && match filter {
                        LibraryFilter::All => true,
                        LibraryFilter::Unread => is_unread(comic),
                        LibraryFilter::Reading => is_reading(comic),
                    }
                    && genre.is_none_or(|genre| comic.genres.iter().any(|own| own == genre))
            })
            .collect()
    }

    /// The most common genres with how many comics carry them, most common
    /// first, then by name. The selected one is always among them, so that it
    /// can be cleared.
    pub fn genres(&self, selected: Option<&str>) -> Vec<(String, usize)> {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for genre in self.list.iter().flat_map(|comic| &comic.genres) {
            *counts.entry(genre).or_default() += 1;
        }
        let mut genres: Vec<_> = counts
            .iter()
            .map(|(genre, count)| ((*genre).to_string(), *count))
            .collect();
        genres.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        genres.truncate(GENRE_LIMIT);
        if let Some(selected) = selected
            && !genres.iter().any(|(genre, _)| genre == selected)
        {
            let count = counts.get(selected).copied().unwrap_or_default();
            genres.push((selected.to_string(), count));
        }
        genres
    }
}

fn is_reading(comic: &RawComic) -> bool {
    comic.in_progress_chapter_count > 0
}

fn is_unread(comic: &RawComic) -> bool {
    comic.read_chapter_count == 0 && comic.in_progress_chapter_count == 0
}

/// Two texts searched as one; the line break keeps a query from matching
/// across them.
fn haystack(first: &str, second: &str) -> String {
    format!("{first}\n{second}").to_lowercase()
}

fn needle(query: &str) -> String {
    query.trim().to_lowercase()
}

/// The history entries that match a search, in order.
pub fn matching_history<'a>(
    entries: &'a [ReadingHistoryEntry],
    query: &str,
) -> Vec<&'a ReadingHistoryEntry> {
    let query = needle(query);
    entries
        .iter()
        .filter(|entry| haystack(&entry.comic_title, &entry.chapter_title).contains(&query))
        .collect()
}

/// The favourites that match a search, sorted. A favourite that is not in the
/// listing any more sorts as the oldest and the smallest.
pub fn matching_favorites<'a>(
    favorites: &'a [Favorite],
    comics: &Comics,
    query: &str,
    (by, dir): (SortBy, SortDir),
) -> Vec<&'a Favorite> {
    let query = needle(query);
    let mut found: Vec<&Favorite> = favorites
        .iter()
        .filter(|item| haystack(&item.comic_title, &item.comic_source_path).contains(&query))
        .collect();
    let listed = |item: &Favorite, value: fn(&RawComic) -> i64| {
        comics.by_path(&item.comic_source_path).map_or(0, value)
    };
    match by {
        SortBy::Name => found.sort_by_cached_key(|item| item.comic_title.to_lowercase()),
        SortBy::FolderDate => found.sort_by_key(|item| listed(item, |comic| comic.date_modified)),
        SortBy::Size => found.sort_by_key(|item| listed(item, |comic| comic.size_bytes)),
    }
    if dir == SortDir::Desc {
        found.reverse();
    }
    found
}

/// What a card says about a comic, whether it comes from the listing or from
/// the favourites.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub title: String,
    pub path: String,
    pub chapters: usize,
    /// Finished chapters.
    pub read: usize,
    /// Whether any chapter was opened, finished or not.
    pub begun: bool,
    pub modified: i64,
    pub size: i64,
    pub favorite: bool,
    /// Its folder changed today.
    pub is_new: bool,
}

impl Card {
    pub fn of_comic(comic: &RawComic, favorites: &HashSet<String>, today: Option<Date>) -> Self {
        let count = |n: i64| usize::try_from(n).unwrap_or_default();
        let chapters = count(comic.chapter_count);
        Self {
            title: comic.title.clone(),
            path: comic.source_path.clone(),
            chapters,
            read: count(comic.read_chapter_count).min(chapters),
            begun: !is_unread(comic),
            modified: comic.date_modified,
            size: comic.size_bytes,
            favorite: favorites.contains(&comic.source_path),
            is_new: today.is_some() && format::local_day(comic.date_modified) == today,
        }
    }

    pub fn of_favorite(
        favorite: &Favorite,
        comics: &Comics,
        favorites: &HashSet<String>,
        today: Option<Date>,
    ) -> Self {
        match comics.by_path(&favorite.comic_source_path) {
            Some(comic) => Self {
                title: favorite.comic_title.clone(),
                ..Self::of_comic(comic, favorites, today)
            },
            None => Self {
                title: favorite.comic_title.clone(),
                path: favorite.comic_source_path.clone(),
                chapters: 0,
                read: 0,
                begun: false,
                modified: 0,
                size: 0,
                favorite: true,
                is_new: false,
            },
        }
    }

    /// Share of the chapters that are finished, 0 to 1.
    pub fn progress(&self) -> f32 {
        if self.chapters == 0 {
            0.
        } else {
            self.read as f32 / self.chapters as f32
        }
    }

    pub fn percent(&self) -> u32 {
        (self.progress() * 100.).round() as u32
    }

    /// "26 of 30 chapters" once begun, else the chapter count.
    pub fn summary(&self, text: &Strings) -> String {
        if self.chapters == 0 {
            text.unread.to_string()
        } else if self.begun {
            (text.chapters_read_template)(self.read, self.chapters)
        } else {
            (text.chapters_count_template)(self.chapters)
        }
    }
}

/// How far a history entry got.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntryProgress {
    /// The page last seen, counted from 1; 0 when the page count is unknown.
    pub page: usize,
    pub total: usize,
    pub finished: bool,
}

impl EntryProgress {
    pub fn of(entry: &ReadingHistoryEntry) -> Self {
        let total = usize::try_from(entry.total_pages).unwrap_or_default();
        let page = if total == 0 {
            0
        } else if entry.is_read {
            total
        } else {
            usize::try_from(entry.last_page.saturating_add(1))
                .unwrap_or_default()
                .clamp(1, total)
        };
        Self {
            page,
            total,
            finished: entry.is_read,
        }
    }

    /// 0 to 1.
    pub fn share(self) -> f32 {
        if self.finished {
            1.
        } else if self.total == 0 {
            0.
        } else {
            self.page as f32 / self.total as f32
        }
    }
}

/// Columns of the grid and the width of one card, for a page width.
pub fn card_grid(width: f32) -> (usize, f32) {
    const WIDEST: f32 = 200.;
    const NARROWEST: f32 = 150.;
    let gap = GRID_GAP;
    let fit = |columns: usize| (width - (columns - 1) as f32 * gap) / columns as f32;
    let mut columns = (((width + gap) / (WIDEST + gap)).floor() as usize).clamp(1, 12);
    if fit(columns) < NARROWEST && columns > 1 {
        columns -= 1;
    }
    (columns, fit(columns))
}

/// Room between two cards of the grid, beside and below each other.
pub const GRID_GAP: f32 = 20.;

/// Cards on the "Continue Reading" shelf, for a page width.
pub fn shelf_columns(width: f32) -> usize {
    const NARROWEST: f32 = 300.;
    const GAP: f32 = 16.;
    (((width + GAP) / (NARROWEST + GAP)).floor() as usize).clamp(1, 4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::EN;

    fn comic(title: &str, chapters: i64, read: i64, begun: i64) -> RawComic {
        RawComic {
            title: title.to_string(),
            source_path: format!("/lib/{title}"),
            source_type: "folder".to_string(),
            date_modified: 0,
            chapter_count: chapters,
            read_chapter_count: read,
            in_progress_chapter_count: begun,
            size_bytes: 10,
            genres: Vec::new(),
        }
    }

    fn with_genres(title: &str, genres: &[&str]) -> RawComic {
        RawComic {
            genres: genres.iter().map(ToString::to_string).collect(),
            ..comic(title, 1, 0, 0)
        }
    }

    fn shelf() -> Comics {
        Comics::new(vec![
            comic("Twilight Keeper", 30, 25, 1),
            comic("City Beneath the Rain", 22, 0, 0),
            comic("Paper Ocean", 18, 18, 0),
        ])
    }

    fn titles(comics: &Comics, found: &[usize]) -> Vec<String> {
        found
            .iter()
            .filter_map(|&at| comics.get(at))
            .map(|comic| comic.title.clone())
            .collect()
    }

    #[test]
    fn searching_ignores_case_and_outer_spaces_and_looks_at_the_path_too() {
        let comics = shelf();
        let find = |query| titles(&comics, &comics.matching(query, LibraryFilter::All, None));
        assert_eq!(find("  RAIN "), ["City Beneath the Rain"]);
        assert_eq!(find("/lib/paper"), ["Paper Ocean"]);
        assert_eq!(find("").len(), 3);
        assert!(find("nothing like it").is_empty());
    }

    #[test]
    fn filters_and_their_counts_agree() {
        let comics = shelf();
        let count = |filter| comics.matching("", filter, None).len();
        assert_eq!(count(LibraryFilter::All), comics.counts.all);
        assert_eq!(count(LibraryFilter::Reading), comics.counts.reading);
        assert_eq!(count(LibraryFilter::Unread), comics.counts.unread);
        // Read to the end is neither being read nor unread.
        assert_eq!((comics.counts.reading, comics.counts.unread), (1, 1));
    }

    #[test]
    fn genres_come_most_common_first_and_keep_the_selected_one() {
        let mut list = vec![
            with_genres("A", &["Drama", "Action"]),
            with_genres("B", &["Drama"]),
        ];
        list.extend((0..14).map(|n| with_genres(&format!("C{n}"), &[&format!("Rare {n:02}")])));
        let comics = Comics::new(list);
        let genres = comics.genres(None);
        assert_eq!(genres.len(), GENRE_LIMIT);
        assert_eq!(genres[0], ("Drama".to_string(), 2));
        assert_eq!(genres[1].0, "Action");
        let kept = comics.genres(Some("Rare 13"));
        assert_eq!(kept.last(), Some(&("Rare 13".to_string(), 1)));
        assert_eq!(
            comics.matching("", LibraryFilter::All, Some("Drama")).len(),
            2
        );
    }

    #[test]
    fn a_card_counts_the_finished_chapters_and_never_past_the_end() {
        let none = HashSet::new();
        let card = Card::of_comic(&comic("A", 30, 26, 1), &none, None);
        assert_eq!((card.read, card.percent()), (26, 87));
        assert_eq!(card.summary(&EN), "26 of 30 chapters");
        let over = Card::of_comic(&comic("B", 3, 4, 0), &none, None);
        assert_eq!(over.progress(), 1.);
        // The first chapter is open: that is not one finished, but not the
        // same as never begun either.
        let begun = Card::of_comic(&comic("E", 22, 0, 1), &none, None);
        assert_eq!((begun.begun, begun.percent()), (true, 0));
        assert_eq!(begun.summary(&EN), "0 of 22 chapters");
        let fresh = Card::of_comic(&comic("C", 18, 0, 0), &none, None);
        assert_eq!(fresh.summary(&EN), "18 chapters");
        let unknown = Card::of_comic(&comic("D", 0, 0, 0), &none, None);
        assert_eq!(unknown.summary(&EN), EN.unread);
    }

    #[test]
    fn favourites_sort_by_name_date_or_size_and_survive_a_missing_comic() {
        let favorite = |title: &str| Favorite {
            id: 0,
            comic_source_path: format!("/lib/{title}"),
            comic_title: title.to_string(),
            created_at: 0,
        };
        let mut newer = comic("alpha", 1, 0, 0);
        newer.date_modified = 50;
        newer.size_bytes = 3;
        let mut older = comic("Beta", 1, 0, 0);
        older.date_modified = 10;
        older.size_bytes = 700;
        let comics = Comics::new(vec![newer, older]);
        let favorites = [favorite("Beta"), favorite("Gone"), favorite("alpha")];
        let order = |sort| {
            matching_favorites(&favorites, &comics, "", sort)
                .iter()
                .map(|item| item.comic_title.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            order((SortBy::Name, SortDir::Asc)),
            ["alpha", "Beta", "Gone"]
        );
        assert_eq!(
            order((SortBy::Name, SortDir::Desc)),
            ["Gone", "Beta", "alpha"]
        );
        assert_eq!(
            order((SortBy::FolderDate, SortDir::Asc)),
            ["Gone", "Beta", "alpha"]
        );
        assert_eq!(
            order((SortBy::Size, SortDir::Desc)),
            ["Beta", "alpha", "Gone"]
        );
        let card = Card::of_favorite(&favorites[1], &comics, &HashSet::new(), None);
        assert!(card.favorite && card.chapters == 0);
    }

    #[test]
    fn a_history_entry_shows_the_page_after_the_last_one_seen() {
        let entry = |last_page, total_pages, is_read| ReadingHistoryEntry {
            comic_source_path: String::new(),
            comic_title: "A".to_string(),
            chapter_title: "Chapter 4".to_string(),
            chapter_source_path: String::new(),
            chapter_id: 1,
            last_page,
            total_pages,
            is_read,
            updated_at: 0,
        };
        let half = EntryProgress::of(&entry(9, 20, false));
        assert_eq!((half.page, half.share()), (10, 0.5));
        let done = EntryProgress::of(&entry(3, 20, true));
        assert_eq!((done.page, done.share()), (20, 1.));
        let unknown = EntryProgress::of(&entry(0, 0, false));
        assert_eq!((unknown.page, unknown.share()), (0, 0.));
        let entries = [entry(0, 1, false)];
        assert_eq!(matching_history(&entries, "chapter 4").len(), 1);
        // Not across the two texts.
        assert!(matching_history(&entries, "a chapter").is_empty());
    }

    #[test]
    fn the_grid_keeps_cards_between_their_limits() {
        for width in (180..3000).step_by(7) {
            let width = width as f32;
            let (columns, card) = card_grid(width);
            let used = card * columns as f32 + GRID_GAP * (columns - 1) as f32;
            assert!((used - width).abs() < 0.01);
            assert!(columns == 1 || card >= 150., "{width}: {columns} of {card}");
        }
        assert_eq!(card_grid(1112.).0, 5);
        assert_eq!((shelf_columns(1112.), shelf_columns(200.)), (3, 1));
    }
}
