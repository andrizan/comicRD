//! Keeping the reading position while the strip changes under it.
//!
//! The scroll offset alone means nothing once the layout changes: zooming out
//! halves every height, and a chapter chained in above pushes everything
//! down. An anchor remembers the page under a point and where in the page
//! that point is; the same spot is then looked up in the new layout. One
//! mechanism covers zoom, window and screen changes, chaining in front and
//! trimming.

use crate::layout::StripLayout;
use crate::model::PageKey;

/// A spot in the strip, named by the page it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub key: PageKey,
    /// Rows from the top of the page's picture to the spot. Negative above
    /// the picture (in a break), past `height` below it (in a gap).
    pub offset: i64,
    /// The picture's height when the anchor was taken.
    pub height: u32,
}

impl Anchor {
    /// The spot at strip row `point`, tied to the page being read there.
    #[must_use]
    pub fn capture(layout: &StripLayout, point: i64) -> Option<Self> {
        let (slot, page) = layout.page_at(point)?;
        let page_box = layout.page_box(slot, page)?;
        Some(Self {
            key: PageKey {
                chapter: layout.id(slot)?,
                page: u32::try_from(page).ok()?,
            },
            offset: point - layout.image_top(slot, page),
            height: page_box.height,
        })
    }

    /// The strip row of the same spot in `layout`, or nothing when the page
    /// is no longer in the strip.
    ///
    /// While the page keeps its height the spot is the same number of rows
    /// into it, so chaining and trimming move the view by exactly what was
    /// added or removed. When the page was resized, the spot keeps its
    /// share of the picture's height instead.
    #[must_use]
    pub fn resolve(&self, layout: &StripLayout) -> Option<i64> {
        let slot = layout.slot_of(self.key.chapter)?;
        let page = usize::try_from(self.key.page).ok()?;
        let page_box = layout.page_box(slot, page)?;
        let offset = if page_box.height == self.height || self.height == 0 {
            self.offset
        } else {
            let old = i64::from(self.height);
            let inside = self.offset.clamp(0, old);
            (inside * i64::from(page_box.height) + old / 2) / old
        };
        Some(layout.image_top(slot, page) + offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::ChapterLayout;
    use crate::model::{PageMeta, ViewSpec};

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

    #[test]
    fn a_resized_page_keeps_the_spot_at_the_same_share_of_its_height() {
        let pages = vec![PageMeta::sized(900, 1300); 20];
        let before = StripLayout::new(&VIEW, [(7, pages.as_slice())]);
        // Half-way down page 10.
        let point = before.image_top(0, 10) + 722;
        let anchor = Anchor::capture(&before, point).expect("anchor");
        assert_eq!(
            anchor.key,
            PageKey {
                chapter: 7,
                page: 10
            }
        );

        let half = ViewSpec { zoom: 0.5, ..VIEW };
        let after = StripLayout::new(&half, [(7, pages.as_slice())]);
        assert_eq!(anchor.resolve(&after), Some(after.image_top(0, 10) + 361));
    }

    #[test]
    fn a_chapter_chained_in_front_moves_the_spot_by_exactly_its_height() {
        let pages = vec![PageMeta::sized(900, 1300); 3];
        let mut layout = StripLayout::new(&VIEW, [(8, pages.as_slice())]);
        // In the gap below page 0: past the picture's end.
        let point = layout.image_bottom(0, 0) + 4;
        let anchor = Anchor::capture(&layout, point).expect("anchor");
        assert_eq!(anchor.offset, -6);

        layout.push_front(7, ChapterLayout::new(&pages, &VIEW));
        let added = layout.content_top(1) - 78;
        assert_eq!(anchor.resolve(&layout), Some(point + added));

        layout.pop_front();
        assert_eq!(anchor.resolve(&layout), Some(point));
    }

    #[test]
    fn a_page_that_left_the_strip_cannot_be_resolved() {
        let pages = vec![PageMeta::sized(900, 1300); 3];
        let layout = StripLayout::new(&VIEW, [(8, pages.as_slice())]);
        let anchor = Anchor::capture(&layout, 500).expect("anchor");
        let other = StripLayout::new(&VIEW, [(9, pages.as_slice())]);
        assert_eq!(anchor.resolve(&other), None);
        assert_eq!(Anchor::capture(&StripLayout::empty(&VIEW), 0), None);
    }
}
