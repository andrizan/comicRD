//! What reading progress to write, and when.
//!
//! The rules are the Flutter reader's. The engine only says what to write;
//! the app writes it, in the order it was told.

use std::collections::BTreeMap;

use crate::model::{ChapterId, ChapterMeta, StoredProgress};

/// One row of reading progress to store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProgressWrite {
    pub chapter: ChapterId,
    pub last_page: u32,
    pub total_pages: u32,
    pub is_read: bool,
}

impl ProgressWrite {
    /// Being on `page` of a chapter with `pages` pages. Reaching the last
    /// page marks the chapter read. Nothing for a chapter without pages.
    #[must_use]
    pub fn at(chapter: ChapterId, page: u32, pages: usize) -> Option<Self> {
        let total_pages = u32::try_from(pages).unwrap_or(u32::MAX);
        let last = total_pages.checked_sub(1)?;
        let last_page = page.min(last);
        Some(Self {
            chapter,
            last_page,
            total_pages,
            is_read: last_page >= last,
        })
    }
}

/// How soon a write has to reach the database.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum When {
    /// At once, in the order given: a chapter was left or entered, or the
    /// reader is closing. It replaces a write still waiting for the same
    /// chapter.
    Now,
    /// After a short quiet spell (the Flutter reader waited 450 ms), keeping
    /// only the latest write per chapter: the page changed while reading on.
    Coalesced,
}

/// The page a chapter opens at: where reading stopped, or the first page for
/// a chapter never opened or already finished.
#[must_use]
pub fn initial_page(progress: Option<StoredProgress>, pages: usize) -> u32 {
    let Some(last) = pages.checked_sub(1) else {
        return 0;
    };
    match progress {
        Some(stored) if !stored.is_read => {
            let last = u32::try_from(last).unwrap_or(u32::MAX);
            u32::try_from(stored.last_page.max(0)).map_or(last, |page| page.min(last))
        }
        _ => 0,
    }
}

/// Remembers what was last sent for every chapter, so the same page is not
/// written twice in a row.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    /// The page last sent for a chapter, by any route. `-1` stands for "none
    /// yet", which no page equals.
    sent: BTreeMap<ChapterId, i64>,
    /// The chapter whose latest write was sent as [`When::Coalesced`]: the
    /// app may still be holding it back.
    waiting: Option<ChapterId>,
}

impl Progress {
    /// The chapter the reader opens at. A chapter never opened, or already
    /// finished, starts over: it is written as unread at its first page.
    /// One in progress is left as it is.
    #[must_use = "the write is only made if the caller passes it on"]
    pub fn opened(&mut self, chapter: &ChapterMeta, initial: u32) -> Option<ProgressWrite> {
        self.sent.insert(chapter.id, i64::from(initial));
        if chapter.progress.is_some_and(|stored| !stored.is_read) {
            return None;
        }
        // Deliberately not `ProgressWrite::at`: a chapter of one page is not
        // finished by being opened.
        Some(ProgressWrite {
            chapter: chapter.id,
            last_page: 0,
            total_pages: u32::try_from(chapter.pages.len())
                .ok()
                .filter(|&pages| pages > 0)?,
            is_read: false,
        })
    }

    /// A chapter chained into the strip: what is stored for it counts as
    /// already written.
    pub fn chained(&mut self, chapter: ChapterId, stored: Option<StoredProgress>) {
        let page = match stored {
            Some(stored) if !stored.is_read => stored.last_page,
            _ => -1,
        };
        self.sent.insert(chapter, page);
    }

    /// Takes `page` as stored without writing it: the view moved by itself
    /// (a relayout), nobody read on.
    pub fn assume(&mut self, chapter: ChapterId, page: u32) {
        self.sent.insert(chapter, i64::from(page));
    }

    fn is_sent(&self, write: &ProgressWrite) -> bool {
        self.sent.get(&write.chapter) == Some(&i64::from(write.last_page))
    }

    /// Reading moved to another page of the same chapter.
    #[must_use = "the write is only made if the caller passes it on"]
    pub fn page_changed(
        &mut self,
        chapter: ChapterId,
        page: u32,
        pages: usize,
    ) -> Option<ProgressWrite> {
        let write = ProgressWrite::at(chapter, page, pages)?;
        if self.is_sent(&write) {
            return None;
        }
        self.sent.insert(chapter, i64::from(write.last_page));
        self.waiting = Some(chapter);
        Some(write)
    }

    /// A chapter was left or entered: written at once, unless that page is
    /// what the database already has.
    ///
    /// A write that may still be waiting in the app is repeated here even
    /// when the page is the same: sent now, in order, it cannot land after
    /// the chapter entered next and make the wrong chapter the latest one.
    #[must_use = "the write is only made if the caller passes it on"]
    pub fn crossed(
        &mut self,
        chapter: ChapterId,
        page: u32,
        pages: usize,
    ) -> Option<ProgressWrite> {
        let write = ProgressWrite::at(chapter, page, pages)?;
        let waiting = self.waiting == Some(chapter);
        if self.is_sent(&write) && !waiting {
            return None;
        }
        if waiting {
            self.waiting = None;
        }
        self.sent.insert(chapter, i64::from(write.last_page));
        Some(write)
    }

    /// Leaving the reader: always written, so the chapter being read is the
    /// most recently written one.
    #[must_use = "the write is only made if the caller passes it on"]
    pub fn leaving(
        &mut self,
        chapter: ChapterId,
        page: u32,
        pages: usize,
    ) -> Option<ProgressWrite> {
        let write = ProgressWrite::at(chapter, page, pages)?;
        if self.waiting == Some(chapter) {
            self.waiting = None;
        }
        self.sent.insert(chapter, i64::from(write.last_page));
        Some(write)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PageMeta;

    fn stored(last_page: i64, is_read: bool) -> Option<StoredProgress> {
        Some(StoredProgress { last_page, is_read })
    }

    fn chapter(id: ChapterId, pages: usize, progress: Option<StoredProgress>) -> ChapterMeta {
        ChapterMeta {
            id,
            prev: None,
            next: None,
            pages: vec![PageMeta::sized(900, 1300); pages],
            progress,
        }
    }

    #[test]
    fn starts_from_the_saved_page_when_the_chapter_is_in_progress() {
        assert_eq!(initial_page(stored(11, false), 33), 11);
    }

    #[test]
    fn starts_from_the_first_page_when_the_chapter_is_already_read() {
        assert_eq!(initial_page(stored(32, true), 33), 0);
        assert_eq!(initial_page(None, 33), 0);
    }

    #[test]
    fn clamps_a_saved_page_past_the_pages_there_are() {
        assert_eq!(initial_page(stored(99, false), 33), 32);
        assert_eq!(initial_page(stored(-4, false), 33), 0);
        assert_eq!(initial_page(stored(5, false), 0), 0);
    }

    #[test]
    fn the_last_page_marks_the_chapter_read() {
        let write = ProgressWrite::at(7, 5, 6).expect("write");
        assert_eq!(
            (write.last_page, write.total_pages, write.is_read),
            (5, 6, true)
        );
        let write = ProgressWrite::at(7, 4, 6).expect("write");
        assert!(!write.is_read);
        // Past the end is the end.
        assert_eq!(ProgressWrite::at(7, 40, 6).map(|w| w.last_page), Some(5));
        assert_eq!(ProgressWrite::at(7, 0, 0), None);
    }

    #[test]
    fn opening_restarts_a_chapter_that_was_finished_or_never_opened() {
        let mut progress = Progress::default();
        let fresh = progress.opened(&chapter(7, 6, None), 0).expect("write");
        assert_eq!(
            (fresh.last_page, fresh.total_pages, fresh.is_read),
            (0, 6, false)
        );
        assert!(
            progress
                .opened(&chapter(8, 6, stored(5, true)), 0)
                .is_some()
        );
        // A chapter of one page is not finished by being opened.
        let single = progress.opened(&chapter(9, 1, None), 0).expect("write");
        assert!(!single.is_read);
        // One in progress is left alone.
        assert_eq!(progress.opened(&chapter(10, 6, stored(3, false)), 3), None);
    }

    #[test]
    fn the_same_page_is_not_written_twice() {
        let mut progress = Progress::default();
        assert_eq!(progress.opened(&chapter(7, 6, stored(3, false)), 3), None);
        assert_eq!(progress.page_changed(7, 3, 6), None);
        assert!(progress.page_changed(7, 4, 6).is_some());
        assert_eq!(progress.page_changed(7, 4, 6), None);
    }

    #[test]
    fn a_chained_chapter_counts_its_stored_page_as_written() {
        let mut progress = Progress::default();
        progress.chained(8, stored(0, false));
        assert_eq!(progress.crossed(8, 0, 6), None);
        progress.chained(9, None);
        assert!(progress.crossed(9, 0, 6).is_some());
        progress.chained(10, stored(5, true));
        assert!(progress.crossed(10, 5, 6).is_some());
    }

    #[test]
    fn leaving_a_chapter_repeats_a_write_that_may_still_be_waiting() {
        let mut progress = Progress::default();
        assert_eq!(progress.opened(&chapter(7, 6, stored(0, false)), 0), None);
        assert!(progress.page_changed(7, 2, 6).is_some());
        // The same page, but the app may not have written it yet.
        assert!(progress.crossed(7, 2, 6).is_some());
        // Now it has been sent for good.
        assert_eq!(progress.crossed(7, 2, 6), None);
    }

    #[test]
    fn closing_always_writes() {
        let mut progress = Progress::default();
        assert_eq!(progress.opened(&chapter(7, 6, stored(2, false)), 2), None);
        let write = progress.leaving(7, 2, 6).expect("write");
        assert_eq!((write.chapter, write.last_page), (7, 2));
        assert_eq!(progress.leaving(7, 2, 0), None);
    }

    #[test]
    fn a_page_assumed_stored_is_not_written() {
        let mut progress = Progress::default();
        progress.chained(8, None);
        progress.assume(8, 1);
        assert_eq!(progress.page_changed(8, 1, 6), None);
    }
}
