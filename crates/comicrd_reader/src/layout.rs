//! Where everything sits in the strip of chained chapters.
//!
//! Two levels: every chapter keeps the running tops of its own pages, the
//! strip keeps where each chapter starts. Finding what is at a position is
//! two binary searches, and chaining or dropping a chapter moves a handful
//! of chapter starts instead of every page.
//!
//! All positions are whole device pixels ("rows"), counted from the top of
//! the strip. They are `i64`: sums stay exact however long the strip gets.

use std::ops::Range;

use crate::model::{ChapterId, End, PageKey, PageMeta, TileKey, ViewSpec};
use crate::sizing::page_size;
use crate::tiles::{self, TileSpan};

/// Height of the "finished / next chapter" header that stands before every
/// chapter but the first, in logical pixels.
pub const BREAK_HEIGHT: f32 = 168.0;
/// Height of the notice that stands where the strip ends because the chapter
/// that would follow cannot be read, in logical pixels.
pub const STOP_HEIGHT: f32 = 264.0;

/// The size a page is drawn at, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageBox {
    pub width: u32,
    pub height: u32,
    /// The page is one picture that keeps its own shape inside the box
    /// (animated, or of a size nobody could read up front).
    pub contain: bool,
}

impl PageBox {
    /// How many tiles the page is cut into.
    #[must_use]
    pub const fn tile_count(&self) -> u32 {
        tiles::tile_count(self.height, self.contain)
    }

    /// Tile `index` of the page.
    #[must_use]
    pub const fn tile(&self, index: u32) -> Option<TileSpan> {
        tiles::tile_span(self.height, self.contain, index)
    }

    /// The height of every tile, top to bottom. They add up to `height`.
    #[must_use]
    pub fn tile_heights(&self) -> Vec<u32> {
        tiles::tile_heights(self.height, self.contain)
    }
}

/// A page's number as the keys carry it.
fn page_number(page: usize) -> u32 {
    u32::try_from(page).unwrap_or(u32::MAX)
}

/// The pages of one chapter stacked top to bottom, the page gap between them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChapterLayout {
    boxes: Vec<PageBox>,
    /// Top of each page's picture, counted from the first page's top.
    tops: Vec<i64>,
    /// Bottom of each page's picture (the gap comes after it).
    bottoms: Vec<i64>,
    gap: u32,
}

impl ChapterLayout {
    #[must_use]
    pub fn new(pages: &[PageMeta], view: &ViewSpec) -> Self {
        let gap = view.device(view.page_gap);
        let mut layout = Self {
            boxes: Vec::with_capacity(pages.len()),
            tops: Vec::with_capacity(pages.len()),
            bottoms: Vec::with_capacity(pages.len()),
            gap,
        };
        let mut y = 0_i64;
        for (index, page) in pages.iter().enumerate() {
            let previous = index.checked_sub(1).map(|before| &pages[before]);
            let (width, height) = page_size(page, previous, view);
            layout.tops.push(y);
            y += i64::from(height);
            layout.bottoms.push(y);
            y += i64::from(gap);
            layout.boxes.push(PageBox {
                width,
                height,
                contain: page.is_single(),
            });
        }
        layout
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.boxes.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    /// Rows from the first page's top to the last page's bottom. There is no
    /// gap after the last page.
    #[must_use]
    pub fn height(&self) -> i64 {
        self.bottoms.last().copied().unwrap_or(0)
    }

    #[must_use]
    pub fn page(&self, page: usize) -> Option<PageBox> {
        self.boxes.get(page).copied()
    }

    /// Top of a page's picture, counted from the chapter's first row.
    #[must_use]
    pub fn top(&self, page: usize) -> i64 {
        self.tops.get(page).copied().unwrap_or(0)
    }

    #[must_use]
    pub fn bottom(&self, page: usize) -> i64 {
        self.bottoms.get(page).copied().unwrap_or(0)
    }

    /// Rows a page takes in the list: its picture and the gap that follows,
    /// unless it is the chapter's last page.
    #[must_use]
    pub fn extent(&self, page: usize) -> u32 {
        let Some(page_box) = self.boxes.get(page) else {
            return 0;
        };
        if page + 1 == self.len() {
            page_box.height
        } else {
            page_box.height.saturating_add(self.gap)
        }
    }

    /// The page being read when the chapter's row `y` is under the reading
    /// point: the first page whose picture ends at or below it, else the last
    /// page. A point in the gap below a page therefore belongs to the next
    /// one.
    #[must_use]
    pub fn page_at(&self, y: i64) -> usize {
        self.bottoms
            .partition_point(|&bottom| bottom < y)
            .min(self.len().saturating_sub(1))
    }

    /// The page whose list item holds row `y` (a gap belongs to the page
    /// above it), clamped to the chapter.
    #[must_use]
    pub fn item_at(&self, y: i64) -> usize {
        self.tops.partition_point(|&top| top <= y).saturating_sub(1)
    }

    /// The pages with picture rows inside `from..to`.
    #[must_use]
    pub fn pages_in(&self, from: i64, to: i64) -> Range<usize> {
        let first = self.bottoms.partition_point(|&bottom| bottom <= from);
        let end = self.tops.partition_point(|&top| top < to);
        first..end.max(first)
    }
}

/// One entry of the list the app shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemKind {
    /// Free room above the first page or below the last.
    Pad,
    /// The header between two chapters.
    Break {
        finished: ChapterId,
        next: ChapterId,
    },
    /// The notice about a chapter that cannot be read, at the end of the strip
    /// it would have been chained to.
    Stop {
        chapter: ChapterId,
        end: End,
    },
    Page(PageKey),
}

/// A list item: what it is, where it starts and how many rows it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Item {
    pub kind: ItemKind,
    pub top: i64,
    pub extent: u32,
}

/// A tile and the strip rows it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacedTile {
    pub key: TileKey,
    pub top: i64,
    pub rows: u32,
}

/// The whole strip: a pad, the chapters with a break before every chapter
/// but the first, and a pad. Where a chapter that cannot be read would go on,
/// a stop stands between the pad and the pages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StripLayout {
    pad_top: u32,
    pad_bottom: u32,
    header: u32,
    /// Rows of a stop.
    stop: u32,
    /// The chapter that cannot be read at each end.
    stops: [Option<ChapterId>; 2],
    ids: Vec<ChapterId>,
    chapters: Vec<ChapterLayout>,
    /// Where each chapter's stretch begins: its break, or its first page for
    /// the first chapter.
    starts: Vec<i64>,
    /// Bottom of each chapter's last page.
    ends: Vec<i64>,
    /// Index of each chapter's first list item (its break where it has one).
    item_starts: Vec<usize>,
    total: i64,
    items: usize,
}

impl StripLayout {
    /// A strip without chapters, with `view`'s paddings.
    #[must_use]
    pub fn empty(view: &ViewSpec) -> Self {
        let mut layout = Self::default();
        layout.set_view(view);
        layout.reindex();
        layout
    }

    pub fn new<'a>(
        view: &ViewSpec,
        chapters: impl IntoIterator<Item = (ChapterId, &'a [PageMeta])>,
    ) -> Self {
        let mut layout = Self::default();
        layout.set_view(view);
        for (id, pages) in chapters {
            layout.ids.push(id);
            layout.chapters.push(ChapterLayout::new(pages, view));
        }
        layout.reindex();
        layout
    }

    fn set_view(&mut self, view: &ViewSpec) {
        self.pad_top = view.device(view.pad_top);
        self.pad_bottom = view.device(view.pad_bottom);
        self.header = view.device(BREAK_HEIGHT);
        self.stop = view.device(STOP_HEIGHT);
    }

    /// Rows of the stop at `end`, none where the strip can go on.
    const fn stop_rows(&self, end: End) -> u32 {
        if self.stops[end as usize].is_some() {
            self.stop
        } else {
            0
        }
    }

    /// Says which chapters cannot be read before the first one and after the
    /// last. Answers whether that changed anything.
    pub fn set_stops(&mut self, stops: [Option<ChapterId>; 2]) -> bool {
        let changed = self.stops != stops;
        if changed {
            self.stops = stops;
            self.reindex();
        }
        changed
    }

    /// Chapter starts and item numbers, from the chapters' own heights.
    fn reindex(&mut self) {
        self.starts.clear();
        self.ends.clear();
        self.item_starts.clear();
        let (above, below) = (self.stop_rows(End::Top), self.stop_rows(End::Bottom));
        let mut y = i64::from(self.pad_top) + i64::from(above);
        let mut item = usize::from(self.pad_top > 0) + usize::from(above > 0);
        for (slot, chapter) in self.chapters.iter().enumerate() {
            self.starts.push(y);
            self.item_starts.push(item);
            if slot > 0 {
                y += i64::from(self.header);
                item += 1;
            }
            y += chapter.height();
            item += chapter.len();
            self.ends.push(y);
        }
        self.total = y + i64::from(below) + i64::from(self.pad_bottom);
        self.items = item + usize::from(below > 0) + usize::from(self.pad_bottom > 0);
    }

    /// Chains a chapter after the last one. Nothing before it moves.
    pub fn push_back(&mut self, id: ChapterId, chapter: ChapterLayout) {
        self.ids.push(id);
        self.chapters.push(chapter);
        self.reindex();
    }

    /// Chains a chapter before the first one. Everything else moves down by
    /// the chapter's height and the break the old first chapter now carries.
    pub fn push_front(&mut self, id: ChapterId, chapter: ChapterLayout) {
        self.ids.insert(0, id);
        self.chapters.insert(0, chapter);
        self.reindex();
    }

    pub fn pop_front(&mut self) -> Option<ChapterId> {
        if self.ids.is_empty() {
            return None;
        }
        self.chapters.remove(0);
        let id = self.ids.remove(0);
        self.reindex();
        Some(id)
    }

    pub fn pop_back(&mut self) -> Option<ChapterId> {
        self.chapters.pop();
        let id = self.ids.pop()?;
        self.reindex();
        Some(id)
    }

    /// Lays every chapter out again for `view`, `pages` giving each
    /// chapter's pages in strip order. Says whether any page changed size.
    pub fn relayout<'a>(
        &mut self,
        view: &ViewSpec,
        pages: impl IntoIterator<Item = &'a [PageMeta]>,
    ) -> bool {
        let mut resized = false;
        for (chapter, pages) in self.chapters.iter_mut().zip(pages) {
            let next = ChapterLayout::new(pages, view);
            resized |= next.boxes != chapter.boxes;
            *chapter = next;
        }
        self.set_view(view);
        self.reindex();
        resized
    }

    #[must_use]
    pub const fn slot_count(&self) -> usize {
        self.chapters.len()
    }

    #[must_use]
    pub fn id(&self, slot: usize) -> Option<ChapterId> {
        self.ids.get(slot).copied()
    }

    /// Position of a chapter in the strip, when it is chained in.
    #[must_use]
    pub fn slot_of(&self, id: ChapterId) -> Option<usize> {
        self.ids.iter().position(|&chained| chained == id)
    }

    #[must_use]
    pub fn chapter(&self, slot: usize) -> Option<&ChapterLayout> {
        self.chapters.get(slot)
    }

    /// Rows of the break before a chapter that follows another.
    #[must_use]
    pub const fn header(&self) -> u32 {
        self.header
    }

    /// Where a chapter's stretch of the strip begins: at its break, or at
    /// its first page for the first chapter.
    #[must_use]
    pub fn region_top(&self, slot: usize) -> i64 {
        self.starts.get(slot).copied().unwrap_or(self.total)
    }

    /// Top of a chapter's first page.
    #[must_use]
    pub fn content_top(&self, slot: usize) -> i64 {
        self.region_top(slot) + if slot > 0 { i64::from(self.header) } else { 0 }
    }

    /// Bottom of a chapter's last page.
    #[must_use]
    pub fn content_bottom(&self, slot: usize) -> i64 {
        self.ends.get(slot).copied().unwrap_or(self.total)
    }

    /// The stretch of the strip a scrollbar over one chapter spans: from the
    /// chapter's break to the next chapter's, taking in the pad at either
    /// end of the strip.
    #[must_use]
    pub fn chapter_span(&self, slot: usize) -> (i64, i64) {
        let top = if slot == 0 { 0 } else { self.region_top(slot) };
        (top, self.region_top(slot + 1))
    }

    /// Top of a page's picture.
    #[must_use]
    pub fn image_top(&self, slot: usize, page: usize) -> i64 {
        self.content_top(slot)
            + self
                .chapters
                .get(slot)
                .map_or(0, |chapter| chapter.top(page))
    }

    #[must_use]
    pub fn image_bottom(&self, slot: usize, page: usize) -> i64 {
        self.content_top(slot)
            + self
                .chapters
                .get(slot)
                .map_or(0, |chapter| chapter.bottom(page))
    }

    #[must_use]
    pub fn page_box(&self, slot: usize, page: usize) -> Option<PageBox> {
        self.chapters.get(slot)?.page(page)
    }

    /// The box of a page named by its key.
    #[must_use]
    pub fn box_of(&self, key: PageKey) -> Option<PageBox> {
        self.page_box(self.slot_of(key.chapter)?, usize::try_from(key.page).ok()?)
    }

    /// Rows of the whole strip, pads included.
    #[must_use]
    pub const fn total(&self) -> i64 {
        self.total
    }

    /// The furthest the list can scroll with a viewport `screen` rows tall.
    #[must_use]
    pub fn max_top(&self, screen: i64) -> i64 {
        (self.total - screen).max(0)
    }

    /// The chapter and page being read when row `y` is under the reading
    /// point: the first page of the strip whose picture ends at or below it.
    /// A break therefore belongs to the chapter it opens.
    #[must_use]
    pub fn page_at(&self, y: i64) -> Option<(usize, usize)> {
        let last = self.chapters.len().checked_sub(1)?;
        let slot = self.ends.partition_point(|&end| end < y).min(last);
        let page = self.chapters[slot].page_at(y - self.content_top(slot));
        Some((slot, page))
    }

    #[must_use]
    pub const fn item_count(&self) -> usize {
        self.items
    }

    /// List item `index`.
    #[must_use]
    pub fn item(&self, index: usize) -> Option<Item> {
        if index >= self.items {
            return None;
        }
        if self.pad_top > 0 && index == 0 {
            return Some(Item {
                kind: ItemKind::Pad,
                top: 0,
                extent: self.pad_top,
            });
        }
        if self.pad_bottom > 0 && index + 1 == self.items {
            return Some(Item {
                kind: ItemKind::Pad,
                top: self.total - i64::from(self.pad_bottom),
                extent: self.pad_bottom,
            });
        }
        for end in [End::Top, End::Bottom] {
            if let Some(chapter) = self.stops[end as usize]
                && index == self.stop_item(end)
            {
                return Some(Item {
                    kind: ItemKind::Stop { chapter, end },
                    top: self.stop_top(end),
                    extent: self.stop,
                });
            }
        }
        let slot = self
            .item_starts
            .partition_point(|&start| start <= index)
            .checked_sub(1)?;
        let mut local = index - self.item_starts[slot];
        if slot > 0 {
            if local == 0 {
                return Some(Item {
                    kind: ItemKind::Break {
                        finished: self.ids[slot - 1],
                        next: self.ids[slot],
                    },
                    top: self.starts[slot],
                    extent: self.header,
                });
            }
            local -= 1;
        }
        let chapter = &self.chapters[slot];
        Some(Item {
            kind: ItemKind::Page(PageKey {
                chapter: self.ids[slot],
                page: page_number(local),
            }),
            top: self.content_top(slot) + chapter.top(local),
            extent: chapter.extent(local),
        })
    }

    /// Where the stop at `end` begins, if there is one.
    fn stop_top(&self, end: End) -> i64 {
        match end {
            End::Top => i64::from(self.pad_top),
            End::Bottom => self.total - i64::from(self.pad_bottom) - i64::from(self.stop),
        }
    }

    /// The list item the stop at `end` is, if there is one.
    fn stop_item(&self, end: End) -> usize {
        match end {
            End::Top => usize::from(self.pad_top > 0),
            End::Bottom => self.items - 1 - usize::from(self.pad_bottom > 0),
        }
    }

    /// The rows of every list item, in order.
    pub fn extents(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.items).filter_map(|index| self.item(index).map(|item| item.extent))
    }

    /// Index of a page's list item.
    #[must_use]
    pub fn page_item(&self, slot: usize, page: usize) -> Option<usize> {
        let start = *self.item_starts.get(slot)?;
        (page < self.chapters[slot].len()).then_some(start + usize::from(slot > 0) + page)
    }

    /// The list item holding row `y`, clamped to the strip.
    #[must_use]
    pub fn item_at(&self, y: i64) -> Option<usize> {
        let last = self.items.checked_sub(1)?;
        if self.pad_top > 0 && y < i64::from(self.pad_top) {
            return Some(0);
        }
        if self.pad_bottom > 0 && y >= self.total - i64::from(self.pad_bottom) {
            return Some(last);
        }
        if self.stop_rows(End::Top) > 0 && y < self.region_top(0) {
            return Some(self.stop_item(End::Top));
        }
        if self.stop_rows(End::Bottom) > 0 && y >= self.stop_top(End::Bottom) {
            return Some(self.stop_item(End::Bottom));
        }
        let Some(slot) = self
            .starts
            .partition_point(|&start| start <= y)
            .checked_sub(1)
        else {
            return Some(0);
        };
        let content = self.content_top(slot);
        if y < content {
            return Some(self.item_starts[slot]);
        }
        let page = self.chapters[slot].item_at(y - content);
        Some(self.page_item(slot, page).unwrap_or(last).min(last))
    }

    /// The list items with rows inside `from..to`.
    #[must_use]
    pub fn items_in(&self, from: i64, to: i64) -> Range<usize> {
        if from >= to || to <= 0 || from >= self.total {
            return 0..0;
        }
        match (self.item_at(from.max(0)), self.item_at(to - 1)) {
            (Some(first), Some(last)) => first..last + 1,
            _ => 0..0,
        }
    }

    /// The picture rows `top..bottom` of the page drawn at row `y`, when a
    /// picture is there and not a gap, a break or a pad.
    #[must_use]
    pub fn image_span_at(&self, y: i64) -> Option<(i64, i64)> {
        let slot = self
            .starts
            .partition_point(|&start| start <= y)
            .checked_sub(1)?;
        let content = self.content_top(slot);
        let chapter = &self.chapters[slot];
        let inside = y - content;
        if inside < 0 || chapter.is_empty() {
            return None;
        }
        let page = chapter.item_at(inside);
        (inside < chapter.bottom(page))
            .then(|| (content + chapter.top(page), content + chapter.bottom(page)))
    }

    /// Calls `visit` for every tile with rows inside `from..to`, top to
    /// bottom.
    pub fn for_each_tile_in(&self, from: i64, to: i64, mut visit: impl FnMut(PlacedTile)) {
        let first = self.ends.partition_point(|&end| end <= from);
        for slot in first..self.chapters.len() {
            let content = self.content_top(slot);
            if content >= to {
                break;
            }
            let chapter = &self.chapters[slot];
            for page in chapter.pages_in(from - content, to - content) {
                let page_box = chapter.boxes[page];
                let image_top = content + chapter.tops[page];
                let key = PageKey {
                    chapter: self.ids[slot],
                    page: page_number(page),
                };
                let inside = tiles::tiles_in(
                    page_box.height,
                    page_box.contain,
                    from - image_top,
                    to - image_top,
                );
                for tile in inside.filter_map(|index| page_box.tile(index)) {
                    visit(PlacedTile {
                        key: key.tile(tile.index),
                        top: image_top + i64::from(tile.top),
                        rows: tile.rows,
                    });
                }
            }
        }
    }

    /// The strip rows a tile covers.
    #[must_use]
    pub fn place(&self, key: TileKey) -> Option<PlacedTile> {
        let slot = self.slot_of(key.chapter)?;
        let page = usize::try_from(key.page).ok()?;
        let tile = self.page_box(slot, page)?.tile(key.tile)?;
        Some(PlacedTile {
            key,
            top: self.image_top(slot, page) + i64::from(tile.top),
            rows: tile.rows,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn pages(count: usize, width: u32, height: u32) -> Vec<PageMeta> {
        vec![PageMeta::sized(width, height); count]
    }

    #[test]
    fn the_gap_stands_between_pages_and_never_after_the_last() {
        // 900x900 pages draw 1000 px square.
        let chapter = ChapterLayout::new(&pages(3, 900, 900), &VIEW);
        assert_eq!(
            [chapter.extent(0), chapter.extent(1), chapter.extent(2)],
            [1010, 1010, 1000]
        );
        assert_eq!(chapter.height(), 3020);
        assert_eq!(chapter.extent(5), 0);
        let alone = ChapterLayout::new(&pages(1, 900, 900), &VIEW);
        assert_eq!(alone.extent(0), 1000);
        assert_eq!(ChapterLayout::new(&[], &VIEW).height(), 0);
    }

    #[test]
    fn a_point_in_a_gap_reads_the_page_below_it() {
        let chapter = ChapterLayout::new(&pages(3, 900, 900), &VIEW);
        assert_eq!(chapter.page_at(-50), 0);
        assert_eq!(chapter.page_at(1000), 0);
        assert_eq!(chapter.page_at(1005), 1);
        assert_eq!(chapter.page_at(1010), 1);
        assert_eq!(chapter.page_at(99_999), 2);
        // The list item, though, runs to the next page's top.
        assert_eq!(chapter.item_at(1005), 0);
        assert_eq!(chapter.item_at(1010), 1);
        assert_eq!(chapter.item_at(-1), 0);
    }

    #[test]
    fn chapters_are_stacked_with_a_break_before_all_but_the_first() {
        let ten = pages(2, 900, 900);
        let eleven = pages(3, 900, 900);
        let layout = StripLayout::new(&VIEW, [(10, ten.as_slice()), (11, eleven.as_slice())]);

        assert_eq!(layout.slot_count(), 2);
        // pad, 2 pages, break, 3 pages, pad.
        assert_eq!(layout.item_count(), 8);
        assert_eq!(layout.content_top(0), 78);
        assert_eq!(layout.content_bottom(0), 78 + 2010);
        assert_eq!(layout.region_top(1), 2088);
        assert_eq!(layout.content_top(1), 2088 + 168);
        assert_eq!(layout.total(), 2256 + 3020 + 90);
        assert_eq!(layout.max_top(800), layout.total() - 800);

        let kinds: Vec<ItemKind> = (0..8)
            .filter_map(|i| layout.item(i))
            .map(|i| i.kind)
            .collect();
        let page = |chapter, page| ItemKind::Page(PageKey { chapter, page });
        assert_eq!(
            kinds,
            [
                ItemKind::Pad,
                page(10, 0),
                page(10, 1),
                ItemKind::Break {
                    finished: 10,
                    next: 11
                },
                page(11, 0),
                page(11, 1),
                page(11, 2),
                ItemKind::Pad,
            ]
        );
        assert_eq!(layout.item(8), None);
        assert_eq!(layout.page_item(1, 0), Some(4));
        assert_eq!(layout.page_item(1, 3), None);
        assert_eq!(layout.slot_of(11), Some(1));
        assert_eq!(layout.slot_of(12), None);
    }

    #[test]
    fn a_break_belongs_to_the_chapter_it_opens() {
        let ten = pages(2, 900, 900);
        let eleven = pages(3, 900, 900);
        let layout = StripLayout::new(&VIEW, [(10, ten.as_slice()), (11, eleven.as_slice())]);
        assert_eq!(layout.page_at(0), Some((0, 0)));
        assert_eq!(layout.page_at(layout.content_bottom(0)), Some((0, 1)));
        assert_eq!(layout.page_at(layout.content_bottom(0) + 1), Some((1, 0)));
        assert_eq!(layout.page_at(layout.total() + 500), Some((1, 2)));
        assert_eq!(StripLayout::empty(&VIEW).page_at(0), None);
    }

    #[test]
    fn appending_keeps_earlier_items_and_prepending_shifts_them() {
        let ten = pages(2, 900, 900);
        let eleven = pages(3, 900, 900);
        let nine = pages(4, 900, 900);
        let mut layout = StripLayout::new(&VIEW, [(10, ten.as_slice())]);
        let first_page = layout.item(1);

        layout.push_back(11, ChapterLayout::new(&eleven, &VIEW));
        assert_eq!(layout.item(1), first_page);
        assert_eq!(layout.slot_of(10), Some(0));

        let before = layout.image_top(0, 1);
        layout.push_front(9, ChapterLayout::new(&nine, &VIEW));
        assert_eq!(layout.slot_of(10), Some(1));
        // Four pages with three gaps, and the break chapter 10 now carries.
        assert_eq!(layout.image_top(1, 1) - before, 4030 + 168);
        assert_eq!(layout.page_item(1, 0), Some(1 + 4 + 1));

        assert_eq!(layout.pop_front(), Some(9));
        assert_eq!(layout.image_top(0, 1), before);
        assert_eq!(layout.pop_back(), Some(11));
        assert_eq!(layout.item_count(), 4);
    }

    #[test]
    fn the_span_of_a_chapter_takes_in_the_pads_at_the_ends() {
        let ten = pages(2, 900, 900);
        let eleven = pages(3, 900, 900);
        let layout = StripLayout::new(&VIEW, [(10, ten.as_slice()), (11, eleven.as_slice())]);
        assert_eq!(layout.chapter_span(0), (0, 2088));
        assert_eq!(layout.chapter_span(1), (2088, layout.total()));
    }

    #[test]
    fn a_stop_stands_between_the_pages_and_the_pad() {
        let two = pages(2, 900, 900);
        let mut layout = StripLayout::new(&VIEW, [(10, two.as_slice())]);
        let plain = layout.clone();

        assert!(layout.set_stops([None, Some(11)]));
        assert!(!layout.set_stops([None, Some(11)]));
        // Nothing before it moves, and the strip can be scrolled past it.
        assert_eq!(layout.content_bottom(0), plain.content_bottom(0));
        assert_eq!(layout.total(), plain.total() + 264);
        assert_eq!(
            layout.item(3),
            Some(Item {
                kind: ItemKind::Stop {
                    chapter: 11,
                    end: End::Bottom
                },
                top: 2088,
                extent: 264
            })
        );
        // Reading stays at the last page, and the scrollbar takes it in.
        assert_eq!(layout.page_at(2088 + 200), Some((0, 1)));
        assert_eq!(layout.chapter_span(0), (0, layout.total()));

        assert!(layout.set_stops([Some(9), Some(11)]));
        assert_eq!(layout.content_top(0), 78 + 264);
        assert_eq!(layout.page_at(100), Some((0, 0)));
        let kinds: Vec<ItemKind> = (0..layout.item_count())
            .filter_map(|index| layout.item(index))
            .map(|item| item.kind)
            .collect();
        let page = |page| ItemKind::Page(PageKey { chapter: 10, page });
        let stop = |chapter, end| ItemKind::Stop { chapter, end };
        assert_eq!(
            kinds,
            [
                ItemKind::Pad,
                stop(9, End::Top),
                page(0),
                page(1),
                stop(11, End::Bottom),
                ItemKind::Pad,
            ]
        );

        assert!(layout.set_stops([None, None]));
        assert_eq!(layout, plain);
    }

    #[test]
    fn tiles_are_found_by_the_rows_they_cover() {
        // 800x3000 at 1000 wide is 3750 rows: tiles of 1024, 1024, 1024, 678.
        let tall = pages(2, 800, 3000);
        let layout = StripLayout::new(&VIEW, [(7, tall.as_slice())]);
        let mut found = Vec::new();
        layout.for_each_tile_in(78 + 1000, 78 + 2100, |tile| {
            found.push((tile.key.tile, tile.top))
        });
        assert_eq!(found, [(0, 78), (1, 78 + 1024), (2, 78 + 2048)]);

        let placed = layout
            .place(
                PageKey {
                    chapter: 7,
                    page: 1,
                }
                .tile(3),
            )
            .expect("tile");
        assert_eq!((placed.top, placed.rows), (78 + 3750 + 10 + 3072, 678));
        assert_eq!(
            layout.place(
                PageKey {
                    chapter: 7,
                    page: 1
                }
                .tile(4)
            ),
            None
        );
        // A gap is not a picture.
        assert_eq!(layout.image_span_at(78 + 3750 + 5), None);
        assert_eq!(layout.image_span_at(78 + 3749), Some((78, 78 + 3750)));
        assert_eq!(layout.image_span_at(10), None);
    }
}
