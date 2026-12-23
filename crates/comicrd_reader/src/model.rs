//! The plain data the engine works on.

/// A chapter's id in the database.
pub type ChapterId = i64;

/// What the engine needs to know about one page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageMeta {
    /// Pixel size of the source picture, when it could be read up front.
    pub size: Option<(u32, u32)>,
    /// An animated picture, such as a GIF: drawn as one picture, never cut
    /// into tiles.
    pub animated: bool,
}

impl PageMeta {
    /// A still page of a known size.
    #[must_use]
    pub const fn sized(width: u32, height: u32) -> Self {
        Self {
            size: Some((width, height)),
            animated: false,
        }
    }

    /// A page whose size could not be read up front.
    #[must_use]
    pub const fn unknown() -> Self {
        Self {
            size: None,
            animated: false,
        }
    }

    /// The size, when both sides are known and not zero.
    #[must_use]
    pub const fn known_size(&self) -> Option<(u32, u32)> {
        match self.size {
            Some((width, height)) if width > 0 && height > 0 => Some((width, height)),
            _ => None,
        }
    }

    /// Whether the page is one picture fitted into its box instead of tiles
    /// cut to exact rows: animated pages, and pages of unknown size (their
    /// box is a guess, so the picture keeps its own shape inside it).
    #[must_use]
    pub const fn is_single(&self) -> bool {
        self.animated || self.known_size().is_none()
    }
}

/// A chapter's progress as it was stored when the chapter was loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StoredProgress {
    pub last_page: i64,
    pub is_read: bool,
}

/// One chapter as the reader chains it: its pages, its neighbours and where
/// reading was left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterMeta {
    pub id: ChapterId,
    pub prev: Option<ChapterId>,
    pub next: Option<ChapterId>,
    pub pages: Vec<PageMeta>,
    pub progress: Option<StoredProgress>,
}

/// Everything the layout depends on besides the chapters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewSpec {
    /// Width of the list's viewport in device pixels.
    pub width: u32,
    /// Height of the list's viewport in device pixels: one "screen".
    pub height: u32,
    /// Device pixels per logical pixel.
    pub scale: f32,
    pub zoom: f32,
    /// Logical pixels between two pages of a chapter.
    pub page_gap: f32,
    /// Draw every page at the portrait width.
    pub force_portrait: bool,
    /// Logical pixels left free above the first page, for a bar that floats
    /// over the pages. The Flutter reader used 78.
    pub pad_top: f32,
    /// Logical pixels left free below the last page. The Flutter reader used
    /// 80 plus the page gap.
    pub pad_bottom: f32,
}

impl ViewSpec {
    /// A logical length in whole device pixels, never negative.
    #[must_use]
    pub fn device(&self, logical: f32) -> u32 {
        // A float-to-integer `as` saturates and maps NaN to 0.
        (f64::from(logical) * f64::from(self.scale))
            .round()
            .max(0.0) as u32
    }

    /// Whether `other` lays the chapters out exactly as this view does. The
    /// viewport's height plays no part in where pages sit.
    #[must_use]
    pub fn same_layout(&self, other: &Self) -> bool {
        Self {
            height: other.height,
            ..*self
        } == *other
    }
}

/// One page of one chapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PageKey {
    pub chapter: ChapterId,
    pub page: u32,
}

/// One tile of one page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TileKey {
    pub chapter: ChapterId,
    pub page: u32,
    pub tile: u32,
}

impl TileKey {
    /// The page this tile is a part of.
    #[must_use]
    pub const fn page_key(self) -> PageKey {
        PageKey {
            chapter: self.chapter,
            page: self.page,
        }
    }
}

impl PageKey {
    /// Tile `tile` of this page.
    #[must_use]
    pub const fn tile(self, tile: u32) -> TileKey {
        TileKey {
            chapter: self.chapter,
            page: self.page,
            tile,
        }
    }
}

/// An end of the strip of chained chapters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    /// Before the first chapter.
    Top,
    /// After the last chapter.
    Bottom,
}

/// Which way the strip is being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    Up,
    Down,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_without_a_usable_size_is_a_single_picture() {
        assert!(!PageMeta::sized(800, 1200).is_single());
        assert!(PageMeta::unknown().is_single());
        assert!(PageMeta::sized(0, 1200).is_single());
        let animated = PageMeta {
            animated: true,
            ..PageMeta::sized(800, 1200)
        };
        assert!(animated.is_single());
        assert_eq!(PageMeta::sized(800, 0).known_size(), None);
    }

    #[test]
    fn logical_lengths_round_to_device_pixels() {
        let view = ViewSpec {
            width: 1600,
            height: 900,
            scale: 1.25,
            zoom: 1.0,
            page_gap: 10.0,
            force_portrait: false,
            pad_top: 78.0,
            pad_bottom: 90.0,
        };
        assert_eq!(view.device(168.0), 210);
        assert_eq!(view.device(10.0), 13);
        assert_eq!(view.device(-5.0), 0);
        assert_eq!(view.device(f32::NAN), 0);
        assert!(view.same_layout(&ViewSpec {
            height: 400,
            ..view
        }));
        assert!(!view.same_layout(&ViewSpec { zoom: 0.7, ..view }));
    }
}
