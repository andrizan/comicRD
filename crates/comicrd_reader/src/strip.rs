//! The chain of chapters: which neighbour to load, where a loaded one goes,
//! and which chapter is too far away to keep.

use std::collections::BTreeSet;

use crate::layout::{ChapterLayout, StripLayout};
use crate::model::{ChapterId, ChapterMeta, End, ViewSpec};
use crate::progress::initial_page;

/// A neighbouring chapter is loaded once the viewport is this many screens
/// from that end of the strip.
pub const PRELOAD_SCREENS: i64 = 3;
/// A chapter lying entirely further than this from the viewport leaves the
/// strip. Well past [`PRELOAD_SCREENS`], so a chapter that left does not
/// come straight back.
pub const TRIM_SCREENS: i64 = 8;

/// One chained chapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub meta: ChapterMeta,
    /// The page the chapter opens at, from the progress stored when it was
    /// loaded.
    pub initial_page: u32,
}

/// What became of a chapter that finished loading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chained {
    Appended,
    Prepended,
    /// Not chained: it has no pages, or the strip no longer ends where it
    /// was asked for.
    Refused,
}

const fn index(end: End) -> usize {
    match end {
        End::Top => 0,
        End::Bottom => 1,
    }
}

/// The chapters chained together in the reader, in reading order.
#[derive(Clone, Debug, Default)]
pub struct Strip {
    entries: Vec<Entry>,
    layout: StripLayout,
    /// The chapter being loaded for each end. One at a time per end.
    loading: [Option<ChapterId>; 2],
    /// Chapters that failed to load or have no pages. Not tried again.
    failed: BTreeSet<ChapterId>,
}

impl Strip {
    /// Starts the strip over as the single chapter the reader opens at.
    pub fn open(&mut self, chapter: ChapterMeta, view: &ViewSpec) {
        *self = Self {
            layout: StripLayout::new(view, [(chapter.id, chapter.pages.as_slice())]),
            entries: vec![Entry {
                initial_page: initial_page(chapter.progress, chapter.pages.len()),
                meta: chapter,
            }],
            ..Self::default()
        };
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn entry(&self, slot: usize) -> Option<&Entry> {
        self.entries.get(slot)
    }

    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    #[must_use]
    pub const fn layout(&self) -> &StripLayout {
        &self.layout
    }

    /// Position of a chapter in the strip, when it is chained in.
    #[must_use]
    pub fn slot_of(&self, id: ChapterId) -> Option<usize> {
        self.layout.slot_of(id)
    }

    /// Lays the chapters out again for `view`. Says whether any page
    /// changed size.
    pub fn relayout(&mut self, view: &ViewSpec) -> bool {
        self.layout.relayout(
            view,
            self.entries.iter().map(|entry| entry.meta.pages.as_slice()),
        )
    }

    /// The chapter being loaded for `end`.
    #[must_use]
    pub const fn loading(&self, end: End) -> Option<ChapterId> {
        self.loading[index(end)]
    }

    /// Has the strip say where it ends because the chapter that would follow
    /// cannot be read. Answers whether such a notice came or went.
    fn mark_stops(&mut self) -> bool {
        let unreadable = |id: Option<ChapterId>| id.filter(|id| self.failed.contains(id));
        let stops = [
            unreadable(self.entries.first().and_then(|entry| entry.meta.prev)),
            unreadable(self.entries.last().and_then(|entry| entry.meta.next)),
        ];
        self.layout.set_stops(stops)
    }

    /// Whether the middle of chapter `slot` is at or above row `centre`.
    fn past_middle(&self, slot: usize, centre: i64) -> bool {
        let Some(entry) = self.entries.get(slot) else {
            return false;
        };
        let middle = entry.meta.pages.len() / 2;
        // The first page stands for the whole stretch, its break included.
        let threshold = if middle == 0 {
            self.layout.region_top(slot)
        } else {
            self.layout.image_top(slot, middle)
        };
        centre >= threshold
    }

    /// The neighbour to load for `end` now, if any: the one the strip ends
    /// at, when the viewport is close to that end and nothing is being
    /// loaded for it.
    ///
    /// Three screens are not enough lead for a fast scroll through a long
    /// chapter, so the next chapter is also wanted as soon as the viewport's
    /// centre is past the middle of the last one. It is only a list of page
    /// sizes.
    #[must_use]
    pub fn wants(&self, end: End, top: i64, screen: i64) -> Option<ChapterId> {
        let id = match end {
            End::Top => self.entries.first()?.meta.prev?,
            End::Bottom => self.entries.last()?.meta.next?,
        };
        if self.loading[index(end)].is_some()
            || self.failed.contains(&id)
            || self.slot_of(id).is_some()
        {
            return None;
        }
        let reach = PRELOAD_SCREENS * screen;
        let near = match end {
            End::Top => top <= reach,
            End::Bottom => {
                self.layout.max_top(screen) - top <= reach
                    || self.past_middle(self.entries.len() - 1, top + screen / 2)
            }
        };
        near.then_some(id)
    }

    /// Notes that `id` is being loaded for `end`.
    pub const fn mark_loading(&mut self, end: End, id: ChapterId) {
        self.loading[index(end)] = Some(id);
    }

    /// A chapter finished loading: chains it where it was asked for, if the
    /// strip still ends there.
    pub fn loaded(&mut self, chapter: ChapterMeta, view: &ViewSpec) -> Chained {
        let id = chapter.id;
        let Some(end) = [End::Top, End::Bottom]
            .into_iter()
            .find(|&end| self.loading[index(end)] == Some(id))
        else {
            return Chained::Refused;
        };
        self.loading[index(end)] = None;
        if chapter.pages.is_empty() {
            self.load_failed(id);
            return Chained::Refused;
        }
        let edge = match end {
            End::Top => self.entries.first().and_then(|entry| entry.meta.prev),
            End::Bottom => self.entries.last().and_then(|entry| entry.meta.next),
        };
        if edge != Some(id) || self.slot_of(id).is_some() {
            return Chained::Refused;
        }
        let layout = ChapterLayout::new(&chapter.pages, view);
        let entry = Entry {
            initial_page: initial_page(chapter.progress, chapter.pages.len()),
            meta: chapter,
        };
        let chained = match end {
            End::Top => {
                self.layout.push_front(id, layout);
                self.entries.insert(0, entry);
                Chained::Prepended
            }
            End::Bottom => {
                self.layout.push_back(id, layout);
                self.entries.push(entry);
                Chained::Appended
            }
        };
        self.mark_stops();
        chained
    }

    /// A chapter could not be loaded. It is not asked for again. Answers
    /// whether the strip now ends with a notice about it.
    pub fn load_failed(&mut self, id: ChapterId) -> bool {
        for slot in &mut self.loading {
            if *slot == Some(id) {
                *slot = None;
            }
        }
        self.failed.insert(id);
        self.mark_stops()
    }

    /// The end whose chapter lies entirely more than [`TRIM_SCREENS`] from
    /// the viewport, if there is one. Never the chapter being read, and
    /// never one the preload rule would ask for again at once.
    #[must_use]
    pub fn trim_candidate(&self, top: i64, screen: i64, active: usize) -> Option<End> {
        let last = self.entries.len().checked_sub(1).filter(|&last| last > 0)?;
        let far = TRIM_SCREENS * screen;
        if active != 0 && self.layout.content_bottom(0) < top - far {
            return Some(End::Top);
        }
        let below = self.layout.region_top(last) > top + screen + far;
        (active != last && below && !self.past_middle(last - 1, top + screen / 2))
            .then_some(End::Bottom)
    }

    /// Takes the chapter at `end` out of the strip.
    pub fn trim(&mut self, end: End) -> Option<ChapterId> {
        let id = match end {
            End::Top => {
                let id = self.layout.pop_front()?;
                self.entries.remove(0);
                id
            }
            End::Bottom => {
                let id = self.layout.pop_back()?;
                self.entries.pop();
                id
            }
        };
        self.mark_stops();
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PageMeta;

    const VIEW: ViewSpec = ViewSpec {
        width: 1200,
        height: 800,
        scale: 1.0,
        zoom: 1.0,
        page_gap: 10.0,
        force_portrait: false,
        pad_top: 78.0,
        pad_bottom: 90.0,
    };

    fn chapter(id: ChapterId, pages: usize) -> ChapterMeta {
        ChapterMeta {
            id,
            prev: Some(id - 1),
            next: Some(id + 1),
            // 900x240 is a spread: 1176 wide, 314 rows tall.
            pages: vec![PageMeta::sized(900, 240); pages],
            progress: None,
        }
    }

    fn opened(pages: usize) -> Strip {
        let mut strip = Strip::default();
        strip.open(chapter(7, pages), &VIEW);
        strip
    }

    #[test]
    fn a_short_chapter_wants_both_neighbours_at_once() {
        let strip = opened(6);
        assert_eq!(strip.wants(End::Bottom, 78, 800), Some(8));
        assert_eq!(strip.wants(End::Top, 78, 800), Some(6));
    }

    #[test]
    fn a_long_chapter_wants_the_next_one_from_its_middle() {
        let strip = opened(40);
        let page_top = |page| strip.layout().image_top(0, page);
        assert_eq!(strip.wants(End::Bottom, 78, 800), None);
        // Centre still above page 20 of 40.
        assert_eq!(strip.wants(End::Bottom, page_top(19) - 400, 800), None);
        // Past the middle, yet seven screens from the end.
        let top = page_top(21) - 400;
        assert!(strip.layout().max_top(800) - top > 5 * 800);
        assert_eq!(strip.wants(End::Bottom, top, 800), Some(8));
        // The top only counts its distance.
        assert_eq!(strip.wants(End::Top, top, 800), None);
        assert_eq!(strip.wants(End::Top, 3 * 800, 800), Some(6));
    }

    #[test]
    fn one_load_per_end_and_none_for_a_chapter_that_failed() {
        let mut strip = opened(6);
        strip.mark_loading(End::Bottom, 8);
        assert_eq!(strip.wants(End::Bottom, 78, 800), None);
        assert_eq!(strip.loading(End::Bottom), Some(8));
        strip.load_failed(8);
        assert_eq!(strip.loading(End::Bottom), None);
        assert_eq!(strip.wants(End::Bottom, 78, 800), None);
    }

    #[test]
    fn a_loaded_chapter_goes_where_it_was_asked_for() {
        let mut strip = opened(6);
        strip.mark_loading(End::Bottom, 8);
        strip.mark_loading(End::Top, 6);
        assert_eq!(strip.loaded(chapter(8, 6), &VIEW), Chained::Appended);
        assert_eq!(strip.loaded(chapter(6, 6), &VIEW), Chained::Prepended);
        let ids: Vec<ChapterId> = strip.entries().iter().map(|entry| entry.meta.id).collect();
        assert_eq!(ids, [6, 7, 8]);
        assert_eq!(strip.slot_of(7), Some(1));
        // Nobody asked for this one.
        assert_eq!(strip.loaded(chapter(9, 6), &VIEW), Chained::Refused);
    }

    #[test]
    fn a_chapter_without_pages_is_refused_and_not_asked_for_again() {
        let mut strip = opened(6);
        strip.mark_loading(End::Bottom, 8);
        assert_eq!(strip.loaded(chapter(8, 0), &VIEW), Chained::Refused);
        assert_eq!(strip.wants(End::Bottom, 78, 800), None);
    }

    #[test]
    fn a_chapter_far_behind_leaves_and_is_not_wanted_back_at_once() {
        let mut strip = opened(40);
        strip.mark_loading(End::Bottom, 8);
        strip.loaded(chapter(8, 40), &VIEW);
        // Reading chapter 8, a little more than eight screens past the end
        // of chapter 7.
        let top = strip.layout().content_bottom(0) + 8 * 800 + 10;
        assert_eq!(strip.trim_candidate(top, 800, 1), Some(End::Top));
        assert_eq!(strip.trim_candidate(top - 20, 800, 1), None);
        // Never the chapter being read.
        assert_eq!(strip.trim_candidate(top, 800, 0), None);

        let before = strip.layout().content_top(1);
        assert_eq!(strip.trim(End::Top), Some(7));
        let top = top - (before - strip.layout().content_top(0));
        assert_eq!(strip.wants(End::Top, top, 800), None);
        assert_eq!(strip.trim_candidate(top, 800, 0), None);
    }

    #[test]
    fn a_chapter_far_ahead_leaves_only_if_the_middle_rule_lets_it() {
        let mut strip = opened(80);
        strip.mark_loading(End::Bottom, 8);
        strip.loaded(chapter(8, 6), &VIEW);
        // At the top of chapter 7, chapter 8 is 30 screens away.
        assert_eq!(strip.trim_candidate(78, 800, 0), Some(End::Bottom));
        // Past the middle of chapter 7 it would be loaded again at once.
        let top = strip.layout().image_top(0, 41);
        assert!(strip.layout().region_top(1) > top + 9 * 800);
        assert_eq!(strip.trim_candidate(top, 800, 0), None);
        assert_eq!(strip.trim(End::Bottom), Some(8));
        assert_eq!(strip.len(), 1);
    }
}
