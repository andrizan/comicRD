//! The strip of chained chapters and its layout: no UI, no IO.
//!
//! Page sizing follows the Flutter reader (`_ReaderPageLayout` in
//! `reader_page.dart`), so both draw a chapter at the same size.

use std::ops::Range;

use comicrd_core::PageInfo;

const PORTRAIT_WIDTH: f32 = 1000.;
const LANDSCAPE_WIDTH: f32 = 1500.;
const MIN_WIDTH: f32 = 240.;
/// Room kept beside the page.
const SIDE_PADDING: f32 = 24.;
/// A page is a spread (drawn wider) only past this aspect ratio and only when
/// it is this much wider than the previous page's longer side.
const SPREAD_ASPECT: f32 = 1.5;
const SPREAD_GROWTH: f32 = 1.5;
/// Widest page the core hands out; wider ones are scaled down to it.
const FITTED_WIDTH: u32 = 2048;
/// Height of the "finished / next chapter" header between two chapters.
pub const HEADER: f32 = 168.;

/// One stacked piece of a page. The grid comes from Rust
/// (`PageInfo::tile_heights`) and never depends on the zoom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub page: usize,
    pub index: usize,
    /// Height in fitted page pixels, 0 when unknown.
    pub pixels: u32,
}

#[derive(Clone, Debug)]
pub struct Chapter {
    pub id: i64,
    pub title: String,
    pub comic_title: String,
    pub position: i64,
    pub total: i64,
    pub prev: Option<i64>,
    pub next: Option<i64>,
    pub pages: Vec<PageInfo>,
    pub tiles: Vec<Tile>,
}

pub fn tiles_of(pages: &[PageInfo]) -> Vec<Tile> {
    pages
        .iter()
        .enumerate()
        .flat_map(|(page, info)| {
            let whole = [info.height.unwrap_or(0)];
            let heights = if info.tile_heights.is_empty() {
                whole.to_vec()
            } else {
                info.tile_heights.clone()
            };
            heights
                .into_iter()
                .enumerate()
                .map(move |(index, pixels)| Tile {
                    page,
                    index,
                    pixels,
                })
        })
        .collect()
}

/// What the layout depends on besides the chapters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub width: f32,
    pub zoom: f32,
    pub scale: f32,
}

/// One list item: a tile, below the chapter header when it starts a chapter
/// that follows another. All sizes are whole device pixels, so a tile decoded
/// at exactly this size is drawn without any resampling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub chapter: usize,
    pub tile: Tile,
    pub header: f32,
    pub width: f32,
    pub height: f32,
    /// Distance from the top of the strip.
    pub top: f32,
}

impl Item {
    pub fn extent(&self) -> f32 {
        self.header + self.height
    }

    pub fn bottom(&self) -> f32 {
        self.top + self.extent()
    }

    /// Where the picture itself starts, below the chapter header.
    pub fn picture_top(&self) -> f32 {
        self.top + self.header
    }
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub items: Vec<Item>,
    /// Item range of every chapter.
    pub chapters: Vec<Range<usize>>,
}

impl Layout {
    pub fn new(chapters: &[Chapter], view: View) -> Self {
        let mut layout = Self::default();
        let mut top = 0.;
        for (slot, chapter) in chapters.iter().enumerate() {
            let first = layout.items.len();
            for (at, tile) in chapter.tiles.iter().enumerate() {
                let page = &chapter.pages[tile.page];
                let prev = tile.page.checked_sub(1).map(|p| &chapter.pages[p]);
                let width = snap(page_width(page, prev, view), view.scale);
                let height = if tile.pixels == 0 {
                    width / aspect(page)
                } else {
                    tile.pixels as f32 * width / fitted_width(page) as f32
                };
                let item = Item {
                    chapter: slot,
                    tile: *tile,
                    header: if slot > 0 && at == 0 {
                        snap(HEADER, view.scale)
                    } else {
                        0.
                    },
                    width,
                    height: snap(height, view.scale).max(1. / view.scale),
                    top,
                };
                top = item.bottom();
                layout.items.push(item);
            }
            layout.chapters.push(first..layout.items.len());
        }
        layout
    }

    pub fn height(&self) -> f32 {
        self.items.last().map_or(0., Item::bottom)
    }

    /// Top and bottom of a chapter, its header included.
    pub fn chapter_span(&self, slot: usize) -> (f32, f32) {
        let range = self.chapters.get(slot).cloned().unwrap_or_default();
        match (self.items.get(range.start), range.end.checked_sub(1)) {
            (Some(first), Some(last)) if !range.is_empty() => {
                (first.top, self.items[last].bottom())
            }
            _ => (0., 0.),
        }
    }

    /// The item under `y`, clamped to the strip.
    pub fn item_at(&self, y: f32) -> Option<usize> {
        let after = self.items.partition_point(|item| item.bottom() <= y);
        (!self.items.is_empty()).then(|| after.min(self.items.len() - 1))
    }

    /// Items that intersect `top..bottom`.
    pub fn visible(&self, top: f32, bottom: f32) -> Range<usize> {
        let first = self.items.partition_point(|item| item.bottom() <= top);
        let end = self.items.partition_point(|item| item.top < bottom);
        first..end.max(first)
    }

    /// The first item of `page` in chapter `slot`.
    pub fn page_item(&self, slot: usize, page: usize) -> Option<usize> {
        let range = self.chapters.get(slot)?.clone();
        range
            .into_iter()
            .find(|&index| self.items[index].tile.page == page)
    }
}

fn snap(value: f32, scale: f32) -> f32 {
    (value * scale).round() / scale
}

fn fitted_width(page: &PageInfo) -> u32 {
    match page.width {
        Some(width) if width > 0 => width.min(FITTED_WIDTH),
        _ => 900,
    }
}

fn aspect(page: &PageInfo) -> f32 {
    match (page.width.unwrap_or(900), page.height.unwrap_or(1300)) {
        (0, _) | (_, 0) => 900. / 1300.,
        (width, height) => width as f32 / height as f32,
    }
}

fn target_width(page: &PageInfo) -> f32 {
    let (width, height) = (page.width.unwrap_or(0), page.height.unwrap_or(0));
    if width > 0 && height > 0 && width > height {
        LANDSCAPE_WIDTH
    } else {
        PORTRAIT_WIDTH
    }
}

fn page_width(page: &PageInfo, prev: Option<&PageInfo>, view: View) -> f32 {
    let target = if target_width(page) == PORTRAIT_WIDTH {
        PORTRAIT_WIDTH
    } else if aspect(page) <= SPREAD_ASPECT {
        prev.map_or(PORTRAIT_WIDTH, target_width)
    } else {
        match prev {
            None => LANDSCAPE_WIDTH,
            Some(prev) => {
                let longer = prev.width.unwrap_or(0).max(prev.height.unwrap_or(0)) as f32;
                let width = page.width.unwrap_or(0) as f32;
                if longer > 0. && width > longer * SPREAD_GROWTH {
                    LANDSCAPE_WIDTH
                } else {
                    target_width(prev)
                }
            }
        }
    };
    let widest = (view.width - SIDE_PADDING).max(MIN_WIDTH);
    (target * view.zoom).clamp(MIN_WIDTH, widest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: View = View {
        width: 1280.,
        zoom: 0.7,
        scale: 1.,
    };

    fn page(width: u32, height: u32, tile_heights: &[u32]) -> PageInfo {
        PageInfo {
            index: 0,
            name: String::new(),
            width: Some(width),
            height: Some(height),
            tile_heights: tile_heights.to_vec(),
        }
    }

    fn chapter(id: i64, pages: Vec<PageInfo>) -> Chapter {
        Chapter {
            id,
            title: String::new(),
            comic_title: String::new(),
            position: 0,
            total: 0,
            prev: None,
            next: None,
            tiles: tiles_of(&pages),
            pages,
        }
    }

    #[test]
    fn tiles_stack_without_gaps_and_the_header_opens_later_chapters() {
        let strip = [
            chapter(
                1,
                vec![page(800, 3000, &[2048, 952]), page(800, 1000, &[1000])],
            ),
            chapter(2, vec![page(800, 1000, &[1000])]),
        ];
        let layout = Layout::new(&strip, VIEW);
        // 800 px pages drawn 700 px wide: scale 0.875.
        let tops: Vec<f32> = layout.items.iter().map(|item| item.top).collect();
        assert_eq!(tops, [0., 1792., 2625., 3500.]);
        assert_eq!(layout.items[3].picture_top(), 3500. + HEADER);
        assert_eq!(layout.height(), 3500. + HEADER + 875.);
        assert_eq!(layout.chapter_span(0), (0., 3500.));
        assert_eq!(layout.chapter_span(1), (3500., 3500. + HEADER + 875.));
        assert_eq!(layout.page_item(0, 1), Some(2));
        assert_eq!(layout.page_item(1, 0), Some(3));
    }

    #[test]
    fn visible_and_item_at_agree_at_the_edges() {
        let strip = [chapter(
            1,
            vec![page(800, 1000, &[1000]), page(800, 1000, &[1000])],
        )];
        let layout = Layout::new(&strip, VIEW);
        assert_eq!(layout.visible(0., 875.), 0..1);
        assert_eq!(layout.visible(874., 876.), 0..2);
        assert_eq!(layout.visible(875., 1000.), 1..2);
        assert_eq!(layout.item_at(875.), Some(1));
        assert_eq!(layout.item_at(1e9), Some(1));
        assert_eq!(Layout::default().item_at(0.), None);
    }

    #[test]
    fn every_size_is_a_whole_device_pixel() {
        let strip = [chapter(
            1,
            vec![page(801, 1237, &[1237]), page(1115, 1600, &[1600])],
        )];
        let view = View {
            scale: 1.25,
            ..VIEW
        };
        for item in Layout::new(&strip, view).items {
            for value in [item.width, item.height] {
                let device = value * view.scale;
                assert!((device - device.round()).abs() < 1e-3, "{device}");
            }
        }
    }

    #[test]
    fn only_a_real_spread_is_drawn_wide() {
        let portrait = page(800, 1200, &[1200]);
        let spread = page(2000, 1200, &[1200]);
        let slightly_wide = page(1300, 1200, &[1200]);
        let wide = View {
            width: 4000.,
            zoom: 1.,
            scale: 1.,
        };
        assert_eq!(page_width(&spread, Some(&portrait), wide), LANDSCAPE_WIDTH);
        assert_eq!(
            page_width(&slightly_wide, Some(&portrait), wide),
            PORTRAIT_WIDTH
        );
        // Never wider than the window.
        assert_eq!(page_width(&spread, None, VIEW), 1050.);
        let narrow = View {
            width: 500.,
            ..VIEW
        };
        assert_eq!(page_width(&portrait, None, narrow), 476.);
    }
}
