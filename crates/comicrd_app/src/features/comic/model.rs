//! What the comic page shows, worked out from the chapter list. No UI, no IO.

use std::collections::HashSet;

use crate::{
    prefs::ChapterSort,
    services::model::{RawChapter, SortDir, resume_chapter},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChapterTab {
    #[default]
    All,
    Bookmarks,
}

/// What the progress card and the buttons under the cover say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub chapters: usize,
    /// Finished ones; a chapter that was only begun does not count.
    pub read: usize,
    pub size: i64,
}

impl Stats {
    pub fn of(chapters: &[RawChapter]) -> Self {
        Self {
            chapters: chapters.len(),
            read: chapters.iter().filter(|chapter| chapter.is_read).count(),
            size: chapters.iter().map(|chapter| chapter.size_bytes).sum(),
        }
    }

    /// 0 to 1.
    pub fn progress(&self) -> f32 {
        if self.chapters == 0 {
            0.
        } else {
            self.read as f32 / self.chapters as f32
        }
    }
}

pub fn is_being_read(chapter: &RawChapter) -> bool {
    chapter.last_page > 0 && !chapter.is_read
}

/// The chapters that match, sorted as chosen, as indices into `chapters`.
pub fn shown_chapters(
    chapters: &[RawChapter],
    bookmarks: &HashSet<String>,
    query: &str,
    tab: ChapterTab,
    (by, dir): (ChapterSort, SortDir),
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<usize> = (0..chapters.len())
        .filter(|&at| {
            let chapter = &chapters[at];
            (query.is_empty()
                || chapter.title.to_lowercase().contains(&query)
                || chapter.source_path.to_lowercase().contains(&query))
                && (tab == ChapterTab::All || bookmarks.contains(&chapter.source_path))
        })
        .collect();
    // Stable, so that chapters of the same date or size keep their reading order.
    match by {
        ChapterSort::Number => found.sort_by_key(|&at| chapters[at].chapter_index),
        ChapterSort::Name => found.sort_by_cached_key(|&at| chapters[at].title.to_lowercase()),
        ChapterSort::FolderDate => found.sort_by_key(|&at| chapters[at].date_modified),
        ChapterSort::Size => found.sort_by_key(|&at| chapters[at].size_bytes),
    }
    if dir == SortDir::Desc {
        found.reverse();
    }
    found
}

/// The chapter "Continue" opens, which is also the highlighted row.
pub fn resume<'a>(chapters: &'a [RawChapter], last_opened: Option<&str>) -> Option<&'a RawChapter> {
    resume_chapter(chapters, last_opened).map(|at| &chapters[at])
}

/// The chapters before `chapter` in reading order.
pub fn chapters_before(chapters: &[RawChapter], chapter: &RawChapter) -> Vec<String> {
    chapters
        .iter()
        .filter(|other| other.chapter_index < chapter.chapter_index)
        .map(|other| other.source_path.clone())
        .collect()
}

/// Whether a chapter is a folder or file of its own, which can be deleted.
/// Loose pages and a comic that is one archive go by the comic's path.
pub fn has_own_source(chapter: &RawChapter, comic: &str) -> bool {
    chapter.source_path != comic
}

/// A comic's name when nothing better is known: the last part of its path.
pub fn name_of(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(index: i64, title: &str) -> RawChapter {
        RawChapter {
            title: title.to_string(),
            chapter_index: index,
            source_path: format!("/lib/Comic/{title}.cbz"),
            source_type: "cbz".to_string(),
            date_modified: 100 - index,
            page_count: 20,
            is_read: false,
            last_page: 0,
            total_pages: 0,
            size_bytes: 5,
            progress_updated_at: 0,
        }
    }

    fn comic() -> Vec<RawChapter> {
        let mut chapters = vec![
            chapter(0, "Chapter 1"),
            chapter(1, "chapter 2"),
            chapter(2, "Chapter 10"),
            chapter(3, "Epilogue"),
        ];
        chapters[0].is_read = true;
        chapters[0].last_page = 19;
        chapters[1].last_page = 4;
        chapters
    }

    fn titles(chapters: &[RawChapter], shown: &[usize]) -> Vec<String> {
        shown.iter().map(|&at| chapters[at].title.clone()).collect()
    }

    #[test]
    fn chapters_sort_by_number_name_date_or_size_in_both_directions() {
        let mut chapters = comic();
        chapters[1].size_bytes = 90;
        chapters[3].size_bytes = 1;
        let none = HashSet::new();
        let order = |sort| {
            titles(
                &chapters,
                &shown_chapters(&chapters, &none, "", ChapterTab::All, sort),
            )
        };
        assert_eq!(
            order((ChapterSort::Number, SortDir::Asc)),
            ["Chapter 1", "chapter 2", "Chapter 10", "Epilogue"]
        );
        assert_eq!(
            order((ChapterSort::Name, SortDir::Asc)),
            ["Chapter 1", "Chapter 10", "chapter 2", "Epilogue"]
        );
        assert_eq!(
            order((ChapterSort::FolderDate, SortDir::Asc)),
            ["Epilogue", "Chapter 10", "chapter 2", "Chapter 1"]
        );
        assert_eq!(
            order((ChapterSort::Size, SortDir::Asc)),
            ["Epilogue", "Chapter 1", "Chapter 10", "chapter 2"]
        );
        assert_eq!(order((ChapterSort::Number, SortDir::Desc))[0], "Epilogue");
        assert_eq!(order((ChapterSort::Size, SortDir::Desc))[0], "chapter 2");
    }

    #[test]
    fn search_and_the_bookmark_tab_narrow_the_list() {
        let chapters = comic();
        let marked = HashSet::from([chapters[3].source_path.clone()]);
        let sort = (ChapterSort::Number, SortDir::Asc);
        let find = |query, tab| {
            titles(
                &chapters,
                &shown_chapters(&chapters, &marked, query, tab, sort),
            )
        };
        assert_eq!(
            find(" CHAPTER 1", ChapterTab::All),
            ["Chapter 1", "Chapter 10"]
        );
        assert_eq!(find("", ChapterTab::Bookmarks), ["Epilogue"]);
        assert!(find("chapter 1", ChapterTab::Bookmarks).is_empty());
    }

    #[test]
    fn stats_count_the_finished_chapters() {
        // One is finished, another one begun.
        let chapters = comic();
        assert!(chapters.iter().any(is_being_read));
        let stats = Stats::of(&chapters);
        assert_eq!((stats.read, stats.chapters), (1, 4));
        assert_eq!((stats.size, stats.progress()), (20, 0.25));
        assert_eq!(Stats::default().progress(), 0.);
    }

    #[test]
    fn everything_before_a_chapter_goes_by_reading_order() {
        let chapters = comic();
        assert_eq!(chapters_before(&chapters, &chapters[2]).len(), 2);
        assert!(chapters_before(&chapters, &chapters[0]).is_empty());
    }

    #[test]
    fn a_comic_is_named_after_its_folder_on_every_system() {
        assert_eq!(name_of("/lib/Paper Ocean"), "Paper Ocean");
        assert_eq!(name_of(r"D:\Komik\Paper Ocean\"), "Paper Ocean");
        assert_eq!(name_of("Paper Ocean.cbz"), "Paper Ocean.cbz");
    }
}
