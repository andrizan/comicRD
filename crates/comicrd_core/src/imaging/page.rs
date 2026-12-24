//! One page of a chapter: its file, or its pixels for the screen.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::ComicRdCore;
use crate::archive::page_source::{PageCache, get_or_load_page_source, read_page_bytes};
use crate::imaging::decode::{
    cut_bgra_tiles, decode_page, jpeg_page_into_tiles, png_page_into_tiles, webp_page_into_tiles,
};
use crate::imaging::resize::{contained_size, scaled};
use crate::model::{PagePixelsRequest, TilePixels};
use crate::reading::pages::chapter_source;

impl ComicRdCore {
    /// The file of one page as it is in the chapter, for a UI that plays
    /// animations itself. Nothing is cached here.
    pub fn read_page(&self, chapter_id: i64, page_index: usize) -> Result<Vec<u8>, String> {
        let (source_path, source_type) = {
            let conn = self.db()?;
            chapter_source(&conn, chapter_id)?
        };
        read_page_conn(
            &self.page_cache,
            &source_path,
            &source_type,
            chapter_id,
            page_index,
        )
    }

    /// One page as pixels for its size on screen, cut into the tiles asked
    /// for: read once, decoded once and scaled down at most once, then cut,
    /// so the tiles meet without a seam. A picture that is not larger than
    /// asked for is returned as it is (see [`PagePixelsRequest`]). The caller
    /// keeps the pictures: nothing is cached here.
    ///
    /// `tile_ready` is given the tiles, top to bottom, each as soon as it is
    /// done: a page can be many screens tall, and its beginning is there long
    /// before its end. The answer is the size of the page's pixels, which the
    /// tiles add up to. `cancel` is checked between the steps; `Ok(None)` when
    /// it was set.
    pub fn render_page_pixels(
        &self,
        request: PagePixelsRequest,
        cancel: &AtomicBool,
        tile_ready: &mut dyn FnMut(TilePixels),
    ) -> Result<Option<(u32, u32)>, String> {
        // Short scoped lock for the DB row; IO, decode and resize run lock-free.
        let (source_path, source_type) = {
            let conn = self.db()?;
            chapter_source(&conn, request.chapter_id)?
        };
        render_page_pixels_conn(
            &self.page_cache,
            &source_path,
            &source_type,
            &request,
            cancel,
            tile_ready,
        )
    }

    /// Lets go of a chapter the reader no longer has open: its page source
    /// and the pages extracted for it.
    pub fn release_chapter(&self, chapter_id: i64) {
        self.page_cache.release_chapter(chapter_id);
    }
}

/// The file of one page, unchanged.
pub(crate) fn read_page_conn(
    cache: &PageCache,
    source_path: &str,
    source_type: &str,
    chapter_id: i64,
    page_index: usize,
) -> Result<Vec<u8>, String> {
    let source = get_or_load_page_source(cache, chapter_id, source_path, source_type)?;
    read_page_bytes(&source, page_index)
}

/// Most pixels one page may be asked for (1 GiB as BGRA): a request far off
/// fails here, not in the allocator.
const MAX_PAGE_PIXELS: u64 = 1 << 28;

/// One page as pixels for its size on screen, cut into tiles: read once,
/// decoded once, resized at most once.
///
/// A picture larger than asked for (on both sides) is scaled down to exactly
/// that size, before it is cut: tiles cut from one resized page meet without
/// a seam, while tiles resized one by one each end at their own edge. A
/// picture that is not larger goes out as it is and the GPU scales it:
/// scaling up here costs about as much as the decode and gains nothing.
/// Nothing is cached, the caller keeps what it shows. `Ok(None)` when
/// `cancel` was set before the work was done. An animated GIF yields its
/// first frame.
pub(crate) fn render_page_pixels_conn(
    cache: &PageCache,
    source_path: &str,
    source_type: &str,
    request: &PagePixelsRequest,
    cancel: &AtomicBool,
    tile_ready: &mut dyn FnMut(TilePixels),
) -> Result<Option<(u32, u32)>, String> {
    check_page_pixels_request(request)?;
    let cancelled = || cancel.load(Ordering::Relaxed);
    if cancelled() {
        return Ok(None);
    }
    let source = get_or_load_page_source(cache, request.chapter_id, source_path, source_type)?;
    let bytes = read_page_bytes(&source, request.page_index)?;
    if cancelled() {
        return Ok(None);
    }
    let mut handed_out = 0;
    let mut hand_out = |tile| {
        handed_out += 1;
        tile_ready(tile);
        !cancelled()
    };
    let size = jpeg_page_into_tiles(&bytes, request, &mut hand_out)
        .or_else(|| webp_page_into_tiles(&bytes, request, &mut hand_out))
        .or_else(|| png_page_into_tiles(&bytes, request, &mut hand_out));
    if cancelled() {
        return Ok(None);
    }
    if size.is_some() {
        return Ok(size);
    }
    let page = {
        let decoded = decode_page(&bytes)?;
        drop(bytes);
        let own = (decoded.width(), decoded.height());
        if own.0 == 0 || own.1 == 0 {
            return Err("page has no pixels".to_string());
        }
        if cancelled() {
            return Ok(None);
        }
        let (width, height) = outgoing_size(request, own);
        // The decoded page is freed with this block.
        if (width, height) == own {
            decoded
        } else {
            scaled(&decoded, width, height)
        }
    };
    if cancelled() {
        return Ok(None);
    }
    let (width, height) = (page.width(), page.height());
    let tile_heights = outgoing_tiles(request, height)?;
    // A damaged file can have given its first tiles already.
    cut_bgra_tiles(&page, &tile_heights)
        .into_iter()
        .skip(handed_out)
        .for_each(tile_ready);
    Ok(Some((width, height)))
}

/// The size a picture of `own` size goes out at: scaled down to what was
/// asked for when it is larger on both sides, else as it is.
pub(crate) fn outgoing_size(request: &PagePixelsRequest, own: (u32, u32)) -> (u32, u32) {
    if request.contain {
        contained_size(own.0, own.1, request.width, request.height)
    } else if request.width < own.0 && request.height < own.1 {
        (request.width, request.height)
    } else {
        own
    }
}

/// The tiles asked for are rows on screen; what is cut are rows of the page
/// as it goes out, `height` in all.
pub(crate) fn outgoing_tiles(request: &PagePixelsRequest, height: u32) -> Result<Vec<u32>, String> {
    if request.contain {
        Ok(vec![height])
    } else {
        rows_for_tiles(&request.tile_heights, height)
    }
}

/// Spreads `rows` over tiles in the proportions of `tile_heights`: each cut
/// lands on the nearest row, every tile keeps at least one row and together
/// they are exactly `rows`. Heights that already add up to `rows` come back
/// as they are.
fn rows_for_tiles(tile_heights: &[u32], rows: u32) -> Result<Vec<u32>, String> {
    let asked: u64 = tile_heights.iter().copied().map(u64::from).sum();
    if asked == u64::from(rows) {
        return Ok(tile_heights.to_vec());
    }
    let tiles = tile_heights.len() as u64;
    if u64::from(rows) < tiles {
        return Err("page has fewer rows than tiles".to_string());
    }
    let mut cut = 0_u64;
    let mut below = 0_u64;
    let mut out = Vec::with_capacity(tile_heights.len());
    for (index, &height) in tile_heights.iter().enumerate() {
        below += u64::from(height);
        let left = tiles - 1 - index as u64;
        // Nearest row, after the previous cut and with a row left for every
        // tile still to come; the last cut is the page's last row.
        let nearest = (below * u64::from(rows) + asked / 2) / asked;
        let next = nearest.clamp(cut + 1, u64::from(rows) - left);
        out.push((next - cut) as u32);
        cut = next;
    }
    Ok(out)
}

fn check_page_pixels_request(request: &PagePixelsRequest) -> Result<(), String> {
    if request.width == 0 || request.height == 0 {
        return Err("page size must not be empty".to_string());
    }
    if u64::from(request.width) * u64::from(request.height) > MAX_PAGE_PIXELS {
        return Err("page is too large to render at this size".to_string());
    }
    let total: u64 = request.tile_heights.iter().copied().map(u64::from).sum();
    if request.tile_heights.contains(&0) || total != u64::from(request.height) {
        return Err("tile heights do not add up to the page height".to_string());
    }
    if request.contain && request.tile_heights.len() != 1 {
        return Err("a contained page is a single tile".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_for_tiles_keeps_the_proportions_and_every_row() {
        // Already in the page's own rows.
        assert_eq!(rows_for_tiles(&[1024, 1976], 3000), Ok(vec![1024, 1976]));
        // 3750 rows on screen, 3000 in the picture: cuts at the nearest row.
        assert_eq!(
            rows_for_tiles(&[1024, 1024, 1024, 678], 3000),
            Ok(vec![819, 819, 820, 542])
        );
        // More rows in the picture than on screen.
        assert_eq!(rows_for_tiles(&[100, 100], 301), Ok(vec![151, 150]));
        // A sliver of a tile still gets a row, and nothing runs past the end.
        assert_eq!(rows_for_tiles(&[1, 1000, 1], 4), Ok(vec![1, 2, 1]));
        assert_eq!(rows_for_tiles(&[1, 1000, 1], 3), Ok(vec![1, 1, 1]));
        assert_eq!(rows_for_tiles(&[1000, 1, 1], 3), Ok(vec![1, 1, 1]));
        assert!(rows_for_tiles(&[1, 1000, 1], 2).is_err());
    }

    #[test]
    fn page_pixel_requests_must_describe_their_tiles() {
        let request = |width, height, tile_heights: &[u32], contain| PagePixelsRequest {
            chapter_id: 1,
            page_index: 0,
            width,
            height,
            tile_heights: tile_heights.to_vec(),
            contain,
        };
        assert!(check_page_pixels_request(&request(700, 2625, &[1024, 1024, 577], false)).is_ok());
        assert!(check_page_pixels_request(&request(900, 1300, &[1300], true)).is_ok());

        let refused = [
            request(700, 2625, &[1024, 1024], false),
            request(700, 2625, &[1024, 1024, 577, 1], false),
            request(700, 2625, &[2625, 0], false),
            request(700, 2625, &[], false),
            request(0, 2625, &[2625], false),
            request(700, 0, &[], false),
            request(900, 1300, &[650, 650], true),
            request(1 << 15, 1 << 14, &[1 << 14], false),
        ];
        for request in refused {
            assert!(check_page_pixels_request(&request).is_err(), "{request:?}");
        }
    }
}
