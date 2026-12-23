//! How a page is cut into tiles.
//!
//! A tile is the unit of texture: rows of the page as it is drawn, in device
//! pixels. Cutting on whole rows of the picture already resized for the
//! screen means two tiles of a page meet without a seam.

use std::ops::Range;

/// The most rows a tile has, unless it took a short remainder in.
pub const TILE_ROWS: u32 = 1024;
/// A remainder shorter than this joins the tile before it instead of
/// becoming a sliver of its own.
pub const MIN_TAIL_ROWS: u32 = 256;

/// One tile of a page: which rows of the page it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileSpan {
    pub index: u32,
    /// First row, counted from the page's top.
    pub top: u32,
    pub rows: u32,
}

/// How many tiles a page `height` rows tall is cut into. A `single` page is
/// one tile however tall it is.
#[must_use]
pub const fn tile_count(height: u32, single: bool) -> u32 {
    if single || height <= TILE_ROWS {
        return 1;
    }
    let full = height / TILE_ROWS;
    if height % TILE_ROWS < MIN_TAIL_ROWS {
        full
    } else {
        full + 1
    }
}

/// Tile `index` of a page `height` rows tall.
#[must_use]
pub const fn tile_span(height: u32, single: bool, index: u32) -> Option<TileSpan> {
    let count = tile_count(height, single);
    if index >= count {
        return None;
    }
    let top = index * TILE_ROWS;
    let rows = if index + 1 == count {
        height - top
    } else {
        TILE_ROWS
    };
    Some(TileSpan { index, top, rows })
}

/// The height of every tile, top to bottom. They add up to `height`.
#[must_use]
pub fn tile_heights(height: u32, single: bool) -> Vec<u32> {
    (0..tile_count(height, single))
        .filter_map(|index| tile_span(height, single, index))
        .map(|tile| tile.rows)
        .collect()
}

/// The tiles with rows inside `from..to`, counted from the page's top.
#[must_use]
pub fn tiles_in(height: u32, single: bool, from: i64, to: i64) -> Range<u32> {
    let end = to.min(i64::from(height));
    let start = from.max(0);
    if start >= end {
        return 0..0;
    }
    let last = tile_count(height, single) - 1;
    // The last tile may be longer than `TILE_ROWS`, hence the `min`.
    let tile_of =
        |row: i64| u32::try_from(row / i64::from(TILE_ROWS)).map_or(last, |tile| tile.min(last));
    tile_of(start)..tile_of(end - 1) + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_page_is_one_tile() {
        assert_eq!(tile_heights(1, false), [1]);
        assert_eq!(tile_heights(1024, false), [1024]);
    }

    #[test]
    fn a_tall_page_is_cut_every_1024_rows() {
        assert_eq!(tile_heights(2048, false), [1024, 1024]);
        assert_eq!(tile_heights(3281, false), [1024, 1024, 1233]);
        assert_eq!(tile_heights(1300, false), [1024, 276]);
        assert_eq!(tile_heights(1280, false), [1024, 256]);
    }

    #[test]
    fn a_short_remainder_joins_the_tile_before_it() {
        assert_eq!(tile_heights(1100, false), [1100]);
        assert_eq!(tile_heights(1279, false), [1279]);
        assert_eq!(tile_heights(2100, false), [1024, 1076]);
    }

    #[test]
    fn a_single_picture_is_never_cut() {
        assert_eq!(tile_heights(5000, true), [5000]);
        assert_eq!(tile_span(5000, true, 1), None);
    }

    #[test]
    fn tiles_cover_the_page_without_gaps_or_overlap() {
        for height in (1..9000).step_by(37) {
            let mut next = 0;
            for index in 0..tile_count(height, false) {
                let tile = tile_span(height, false, index).expect("tile inside the count");
                assert_eq!(tile.top, next, "height {height}");
                assert!(tile.rows > 0 && tile.rows < TILE_ROWS + MIN_TAIL_ROWS);
                next += tile.rows;
            }
            assert_eq!(next, height);
            assert_eq!(tile_span(height, false, tile_count(height, false)), None);
        }
    }

    #[test]
    fn tiles_in_a_row_range_match_a_scan() {
        for height in [1, 500, 1024, 1100, 1300, 2048, 3281, 7000] {
            for from in (-300..i64::from(height) + 300).step_by(211) {
                for len in [0, 1, 300, 1024, 2500] {
                    let to = from + len;
                    let expected: Vec<u32> = (0..tile_count(height, false))
                        .filter(|&index| {
                            let tile = tile_span(height, false, index).expect("tile");
                            from < to
                                && i64::from(tile.top) < to
                                && i64::from(tile.top + tile.rows) > from
                        })
                        .collect();
                    let found: Vec<u32> = tiles_in(height, false, from, to).collect();
                    assert_eq!(found, expected, "height {height}, rows {from}..{to}");
                }
            }
        }
        assert_eq!(tiles_in(5000, true, 4000, 4001), 0..1);
        assert_eq!(tiles_in(5000, true, 5000, 6000), 0..0);
    }
}
