//! Decoding pages into tiles of pixels.

use crate::imaging::page::{outgoing_size, outgoing_tiles};
use crate::imaging::resize::{REACH, shrink_rows};
use crate::imaging::webp;
use crate::model::{PagePixelsRequest, TilePixels};

/// The most bytes the image crate decodes a page into (its default limit).
const MAX_DECODED_BYTES: u64 = 512 * 1024 * 1024;

/// Takes the tiles of a page, top to bottom, each as soon as it is done.
/// Answers whether to go on.
pub(crate) type TileSink<'a> = dyn FnMut(TilePixels) -> bool + 'a;

/// A page as `image` reads it. A WebP comes from libwebp, with the same pixels.
pub(crate) fn decode_page(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    if let Some(page) = webp::decode(bytes) {
        return Ok(page);
    }
    image::load_from_memory(bytes).map_err(|e| format!("failed decoding page: {e}"))
}

/// How a decoder hands out the rows of a page: packed 8-bit samples.
struct RowLayout {
    /// The page's own size.
    size: (u32, u32),
    channels: usize,
    /// Whether the last channel is alpha, and not the same everywhere.
    alpha: bool,
    /// Whether they are BGRA already.
    bgra: bool,
}

/// Cuts a page into its tiles while it is being decoded, so that its first
/// tiles are there long before its last. `next_rows` fills what it is given
/// with the next rows of the page. Answers the size the page goes out at.
///
/// Each tile of a page to scale down is scaled by itself, from its own rows and
/// those around it that the filter reaches: the same rows, with the same
/// weights, as when the page is scaled as a whole, so the tiles meet without a
/// seam.
///
/// `None` when the rows ran out, and when `tile_ready` said to stop.
fn into_tiles(
    layout: &RowLayout,
    request: &PagePixelsRequest,
    next_rows: &mut dyn FnMut(&mut [u8]) -> Option<()>,
    tile_ready: &mut TileSink,
) -> Option<(u32, u32)> {
    let (own_width, own_height) = layout.size;
    let row = own_width as usize * layout.channels;
    if own_height == 0 || row as u64 * u64::from(own_height) > MAX_DECODED_BYTES {
        return None;
    }
    let (width, height) = outgoing_size(request, layout.size);
    let shrink = (width, height) != layout.size;
    let scale = f64::from(own_height) / f64::from(height);
    // The rows in hand, and which row of the page the first of them is.
    let (mut rows, mut first) = (Vec::new(), 0_usize);
    let mut top = 0;
    for tile_height in outgoing_tiles(request, height).ok()? {
        let samples = if shrink {
            let span = f64::from(tile_height) * scale;
            let start = f64::from(top) * scale;
            let reach = REACH * scale + 1.;
            let from = (start - reach).floor().max(0.) as usize;
            let to = (start + span + reach).ceil().min(f64::from(own_height)) as usize;
            rows.drain(..(from - first) * row);
            first = from;
            let have = rows.len();
            rows.resize((to - from) * row, 0);
            next_rows(&mut rows[have..])?;
            shrink_rows(
                &rows,
                (own_width, layout.channels, layout.alpha),
                (start - from as f64, span),
                (width, tile_height),
            )?
        } else {
            let mut tile = vec![0_u8; row * tile_height as usize];
            next_rows(&mut tile)?;
            tile
        };
        let tile = TilePixels {
            width,
            height: tile_height,
            bgra: if layout.bgra {
                samples
            } else {
                bgra_of(&samples, layout.channels)
            },
        };
        if !tile_ready(tile) {
            return None;
        }
        top += tile_height;
    }
    Some((width, height))
}

/// A still WebP, decoded as BGRA into its tiles.
///
/// `None` for another format and an animation, for a damaged file, and when
/// `tile_ready` said to stop. The tiles handed out until then are good.
pub(crate) fn webp_page_into_tiles(
    bytes: &[u8],
    request: &PagePixelsRequest,
    tile_ready: &mut TileSink,
) -> Option<(u32, u32)> {
    let (width, height, alpha) = webp::features(bytes)?;
    let layout = RowLayout {
        size: (width, height),
        channels: 4,
        alpha,
        bgra: true,
    };
    let mut rows = webp::Rows::new(bytes)?;
    let mut taken = 0;
    let mut next_rows = |out: &mut [u8]| {
        let end = taken + out.len();
        while rows.pixels().len() < end {
            if !rows.advance() {
                return None;
            }
        }
        out.copy_from_slice(&rows.pixels()[taken..end]);
        taken = end;
        Some(())
    };
    into_tiles(&layout, request, &mut next_rows, tile_ready)
}

/// A PNG, decoded row by row into its tiles, by the decoder and with the
/// options of the general path.
///
/// `None` for another format, an animated, interlaced or 16-bit PNG, for a
/// damaged file, and when `tile_ready` said to stop. The tiles handed out until
/// then are good.
pub(crate) fn png_page_into_tiles(
    bytes: &[u8],
    request: &PagePixelsRequest,
    tile_ready: &mut TileSink,
) -> Option<(u32, u32)> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut rows = decoder.read_info().ok()?;
    let info = rows.info();
    let (color, depth) = rows.output_color_type();
    if info.interlaced || info.is_animated() || depth != png::BitDepth::Eight {
        return None;
    }
    let layout = RowLayout {
        size: (info.width, info.height),
        channels: color.samples(),
        alpha: color.samples() % 2 == 0,
        bgra: false,
    };
    let row = info.width as usize * layout.channels;
    let mut next_rows = |out: &mut [u8]| {
        for line in out.chunks_exact_mut(row) {
            rows.read_row(line).ok()??;
        }
        Some(())
    };
    into_tiles(&layout, request, &mut next_rows, tile_ready)
}

/// A colour JPEG, decoded as BGRA straight into its tiles. The pixels are those
/// of the general path (the same decoder with the same options), without its
/// RGB copy of the whole page and the pass that turns it into BGRA, about a
/// quarter of the work.
///
/// `None` for everything else: another format, a grayscale or CMYK JPEG
/// (zune-jpeg does not turn those into BGRA), a progressive one, a damaged
/// file. The general path then does the work, or says what is wrong. Also
/// `None` when `tile_ready` said to stop. The tiles handed out until then are
/// good.
pub(crate) fn jpeg_page_into_tiles(
    bytes: &[u8],
    request: &PagePixelsRequest,
    tile_ready: &mut TileSink,
) -> Option<(u32, u32)> {
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    use zune_jpeg::{JpegDecoder, ScanlineReadStatus, ScanlineStatus};

    if !bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return None;
    }
    let options = DecoderOptions::default()
        .set_strict_mode(false)
        .set_max_width(usize::MAX)
        .set_max_height(usize::MAX)
        .jpeg_set_out_colorspace(ColorSpace::BGRA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().ok()?;
    // Row by row a progressive file takes longer than in one go (measured, up
    // to 13%).
    if decoder.input_colorspace() != Some(ColorSpace::YCbCr) || decoder.info()?.sof.is_progressive()
    {
        return None;
    }
    let (width, height) = decoder.dimensions()?;
    let layout = RowLayout {
        size: (u32::try_from(width).ok()?, u32::try_from(height).ok()?),
        channels: 4,
        alpha: false,
        bgra: true,
    };
    let stride = width * 4;
    let mut rows = decoder.scanline_output();
    let mut next_rows = |out: &mut [u8]| {
        let mut filled = 0;
        while filled < out.len() {
            // A file that ends early asks for more input here.
            match rows.read_scanlines(&mut out[filled..], stride).ok()? {
                ScanlineReadStatus::RowsProcessed { rows } if rows > 0 => filled += rows * stride,
                _ => return None,
            }
        }
        Some(())
    };
    let size = into_tiles(&layout, request, &mut next_rows, tile_ready)?;
    matches!(rows.finish(), Ok(ScanlineStatus::Complete)).then_some(size)
}

/// Cuts a page into tiles of the given heights (they add up to its height)
/// as BGRA with straight alpha: one pass from the page's own pixel layout,
/// with no RGBA copy of the whole page in between.
pub(crate) fn cut_bgra_tiles(page: &image::DynamicImage, tile_heights: &[u32]) -> Vec<TilePixels> {
    use image::DynamicImage::{ImageLuma8, ImageLumaA8, ImageRgb8, ImageRgba8};

    let width = page.width();
    // 8-bit pages are read as they are; 16-bit and float ones go through RGBA.
    let converted;
    let (samples, channels): (&[u8], usize) = match page {
        ImageLuma8(image) => (image.as_raw(), 1),
        ImageLumaA8(image) => (image.as_raw(), 2),
        ImageRgb8(image) => (image.as_raw(), 3),
        ImageRgba8(image) => (image.as_raw(), 4),
        other => {
            converted = other.to_rgba8();
            (converted.as_raw(), 4)
        }
    };
    let row = width as usize * channels;
    let mut rest = samples;
    tile_heights
        .iter()
        .map(|&height| {
            // Rows are packed, so a tile is one run of samples.
            let (tile, below) = rest.split_at(row * height as usize);
            rest = below;
            TilePixels {
                width,
                height,
                bgra: bgra_of(tile, channels),
            }
        })
        .collect()
}

/// Packed 8-bit samples as BGRA: grey, grey with alpha, RGB or RGBA, by the
/// number of channels.
fn bgra_of(samples: &[u8], channels: usize) -> Vec<u8> {
    let mut bgra = vec![0_u8; samples.len() / channels * 4];
    let (pixels, _) = bgra.as_chunks_mut::<4>();
    match channels {
        1 => {
            for (pixel, &l) in pixels.iter_mut().zip(samples) {
                *pixel = [l, l, l, 255];
            }
        }
        2 => {
            for (pixel, &[l, a]) in pixels.iter_mut().zip(samples.as_chunks::<2>().0) {
                *pixel = [l, l, l, a];
            }
        }
        3 => {
            for (pixel, &[r, g, b]) in pixels.iter_mut().zip(samples.as_chunks::<3>().0) {
                *pixel = [b, g, r, 255];
            }
        }
        _ => {
            for (pixel, &[r, g, b, a]) in pixels.iter_mut().zip(samples.as_chunks::<4>().0) {
                *pixel = [b, g, r, a];
            }
        }
    }
    bgra
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imaging::probe::image_dimensions_from_bytes;
    use image::codecs::jpeg::JpegEncoder;

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let image = image::ImageBuffer::from_pixel(width, height, image::Rgba([10u8, 20, 30, 255]));
        let mut cursor = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, image::ImageFormat::Png)
            .expect("encode png");
        cursor.into_inner()
    }

    #[test]
    fn cut_bgra_tiles_reads_every_pixel_layout() {
        use image::{DynamicImage, ImageBuffer, Luma, LumaA, Rgb, Rgba};

        // 2 pixels wide, 3 rows, cut as 1 + 2 rows: every sample is distinct.
        let sample = |x: u32, y: u32, channel: u8| (y * 2 + x) as u8 * 10 + channel;
        let pixel = |tiles: &[TilePixels], x: usize, y: usize| {
            let (tile, y) = if y == 0 {
                (&tiles[0], 0)
            } else {
                (&tiles[1], y - 1)
            };
            tile.bgra[(y * 2 + x) * 4..][..4].to_vec()
        };
        let check = |page: DynamicImage, expected: &dyn Fn(u32, u32) -> [u8; 4]| {
            let tiles = cut_bgra_tiles(&page, &[1, 2]);
            assert_eq!(
                tiles
                    .iter()
                    .map(|tile| (tile.width, tile.height))
                    .collect::<Vec<_>>(),
                [(2, 1), (2, 2)]
            );
            assert_eq!(tiles[0].bgra.len(), 2 * 4);
            assert_eq!(tiles[1].bgra.len(), 2 * 2 * 4);
            for y in 0..3 {
                for x in 0..2 {
                    assert_eq!(
                        pixel(&tiles, x as usize, y as usize),
                        expected(x, y),
                        "{x},{y}"
                    );
                }
            }
        };

        check(
            DynamicImage::ImageRgb8(ImageBuffer::from_fn(2, 3, |x, y| {
                Rgb([sample(x, y, 1), sample(x, y, 2), sample(x, y, 3)])
            })),
            &|x, y| [sample(x, y, 3), sample(x, y, 2), sample(x, y, 1), 255],
        );
        check(
            DynamicImage::ImageRgba8(ImageBuffer::from_fn(2, 3, |x, y| {
                Rgba([
                    sample(x, y, 1),
                    sample(x, y, 2),
                    sample(x, y, 3),
                    sample(x, y, 4),
                ])
            })),
            &|x, y| {
                [
                    sample(x, y, 3),
                    sample(x, y, 2),
                    sample(x, y, 1),
                    sample(x, y, 4),
                ]
            },
        );
        check(
            DynamicImage::ImageLuma8(ImageBuffer::from_fn(2, 3, |x, y| Luma([sample(x, y, 1)]))),
            &|x, y| [sample(x, y, 1), sample(x, y, 1), sample(x, y, 1), 255],
        );
        check(
            DynamicImage::ImageLumaA8(ImageBuffer::from_fn(2, 3, |x, y| {
                LumaA([sample(x, y, 1), sample(x, y, 2)])
            })),
            &|x, y| {
                [
                    sample(x, y, 1),
                    sample(x, y, 1),
                    sample(x, y, 1),
                    sample(x, y, 2),
                ]
            },
        );
        // 16 bit goes through RGBA: the high byte of every sample.
        check(
            DynamicImage::ImageRgb16(ImageBuffer::from_fn(2, 3, |x, y| {
                Rgb([
                    u16::from(sample(x, y, 1)) * 257,
                    u16::from(sample(x, y, 2)) * 257,
                    u16::from(sample(x, y, 3)) * 257,
                ])
            })),
            &|x, y| [sample(x, y, 3), sample(x, y, 2), sample(x, y, 1), 255],
        );
    }

    const PAGE_420: &[u8] = include_bytes!("../../tests/fixtures/page_420_restart.jpg");

    const PAGE_PROGRESSIVE: &[u8] = include_bytes!("../../tests/fixtures/page_progressive.jpg");

    const PAGE_CMYK: &[u8] = include_bytes!("../../tests/fixtures/page_cmyk.jpg");

    fn pixels_request(width: u32, height: u32, tile_heights: &[u32]) -> PagePixelsRequest {
        PagePixelsRequest {
            chapter_id: 1,
            page_index: 0,
            width,
            height,
            tile_heights: tile_heights.to_vec(),
            contain: false,
        }
    }

    /// What the general path makes of a page that is not scaled.
    fn general_tiles(bytes: &[u8], tile_heights: &[u32]) -> Option<Vec<TilePixels>> {
        let page = image::load_from_memory(bytes).ok()?;
        Some(cut_bgra_tiles(&page, tile_heights))
    }

    type IntoTiles = fn(&[u8], &PagePixelsRequest, &mut TileSink) -> Option<(u32, u32)>;

    /// The size and the tiles of a page one of the direct ways decodes.
    fn tiles_of(
        into_tiles: IntoTiles,
        bytes: &[u8],
        request: &PagePixelsRequest,
    ) -> Option<((u32, u32), Vec<TilePixels>)> {
        let mut tiles = Vec::new();
        let size = into_tiles(bytes, request, &mut |tile| {
            tiles.push(tile);
            true
        })?;
        Some((size, tiles))
    }

    /// A page of 61 x 83 with something in every pixel.
    fn picture(alpha: bool) -> image::DynamicImage {
        let page = image::ImageBuffer::from_fn(61, 83, |x, y| {
            let alpha = if alpha { (y * 3) as u8 } else { 255 };
            image::Rgba([(x * 4) as u8, (y * 3) as u8, (x * y % 256) as u8, alpha])
        });
        let page = image::DynamicImage::ImageRgba8(page);
        if alpha { page } else { page.into_rgb8().into() }
    }

    fn encoded(page: &image::DynamicImage, format: image::ImageFormat) -> Vec<u8> {
        let mut file = std::io::Cursor::new(Vec::new());
        page.write_to(&mut file, format).expect("encode");
        file.into_inner()
    }

    /// `image` writes lossless WebP only.
    fn lossy_webp(page: &image::DynamicImage) -> Vec<u8> {
        let rgba = page.to_rgba8();
        let (width, height) = (rgba.width() as i32, rgba.height() as i32);
        let mut file = std::ptr::null_mut();
        // SAFETY: the pixels are `height` packed rows. What libwebp allocates
        // is copied before it is freed.
        unsafe {
            let pixels = rgba.as_raw().as_ptr();
            let length =
                libwebp_sys::WebPEncodeRGBA(pixels, width, height, width * 4, 80., &raw mut file);
            assert!(length > 0, "encode lossy");
            let bytes = std::slice::from_raw_parts(file, length).to_vec();
            libwebp_sys::WebPFree(file.cast());
            bytes
        }
    }

    /// Pages that are decoded into their tiles, and by what.
    fn direct_pages() -> Vec<(&'static str, IntoTiles, Vec<u8>)> {
        use image::ImageFormat::{Png, WebP};
        let (rgb, rgba) = (picture(false), picture(true));
        let gray = image::DynamicImage::ImageLuma8(rgb.to_luma8());
        let gray_alpha = image::DynamicImage::ImageLumaA8(rgba.to_luma_alpha8());
        let mut page_444 = Vec::new();
        JpegEncoder::new_with_quality(&mut page_444, 85)
            .encode_image(&rgb)
            .expect("encode 4:4:4");
        vec![
            ("jpeg 4:2:0", jpeg_page_into_tiles, PAGE_420.to_vec()),
            ("jpeg 4:4:4", jpeg_page_into_tiles, page_444),
            ("webp", webp_page_into_tiles, lossy_webp(&rgb)),
            ("webp, alpha", webp_page_into_tiles, lossy_webp(&rgba)),
            ("lossless", webp_page_into_tiles, encoded(&rgb, WebP)),
            (
                "lossless, alpha",
                webp_page_into_tiles,
                encoded(&rgba, WebP),
            ),
            ("png", png_page_into_tiles, encoded(&rgb, Png)),
            ("png, alpha", png_page_into_tiles, encoded(&rgba, Png)),
            ("gray png", png_page_into_tiles, encoded(&gray, Png)),
            (
                "gray png, alpha",
                png_page_into_tiles,
                encoded(&gray_alpha, Png),
            ),
        ]
    }

    #[test]
    fn a_page_decoded_into_its_tiles_has_the_pixels_of_the_general_path() {
        for (what, into_tiles, bytes) in direct_pages() {
            // Cuts on and off the 16 rows a decoder works in, one-row tiles.
            for heights in [&[83][..], &[16, 67], &[1, 20, 1, 61], &[1; 83]] {
                let (size, tiles) = tiles_of(into_tiles, &bytes, &pixels_request(61, 83, heights))
                    .unwrap_or_else(|| panic!("{what} is decoded into its tiles"));
                assert_eq!(size, (61, 83), "{what}");
                assert!(
                    Some(tiles) == general_tiles(&bytes, heights),
                    "{what}: {heights:?}"
                );
            }
            // Shown larger: the page's own rows, in the same proportions.
            let larger = tiles_of(into_tiles, &bytes, &pixels_request(122, 166, &[40, 126]));
            let (_, tiles) = larger.expect("decoded into its tiles");
            assert!(Some(tiles) == general_tiles(&bytes, &[20, 63]), "{what}");
            // Contained in a larger box: one tile.
            let contained = PagePixelsRequest {
                contain: true,
                ..pixels_request(200, 100, &[100])
            };
            let (_, tiles) = tiles_of(into_tiles, &bytes, &contained).expect("one tile");
            assert!(Some(tiles) == general_tiles(&bytes, &[83]), "{what}");
        }
    }

    /// Scaled tile by tile, a page is the one scaled as a whole: nothing shows
    /// where the tiles meet.
    #[test]
    fn a_page_shrunk_tile_by_tile_has_the_pixels_of_the_general_path() {
        for (what, into_tiles, bytes) in direct_pages() {
            let page = image::load_from_memory(&bytes).expect("read by image");
            for (width, heights) in [
                (60, &[82][..]),
                (45, &[20, 1, 40]),
                (30, &[13, 28]),
                (7, &[1; 9]),
            ] {
                let height = heights.iter().sum();
                let whole = crate::imaging::resize::scaled(&page, width, height);
                let whole = cut_bgra_tiles(&whole, &[height]).remove(0).bgra;
                for contain in [false, heights.len() == 1] {
                    let request = PagePixelsRequest {
                        contain,
                        ..pixels_request(width, height, heights)
                    };
                    let (size, tiles) = tiles_of(into_tiles, &bytes, &request)
                        .unwrap_or_else(|| panic!("{what} is shrunk into its tiles"));
                    assert_eq!(size, (width, height), "{what}");
                    let rows = tiles.iter().map(|tile| tile.height);
                    assert!(rows.eq(heights.iter().copied()), "{what}");
                    let joined = tiles.iter().flat_map(|tile| &tile.bgra);
                    // Weights are rounded; where a tile starts moves that by
                    // less than one step.
                    let off = joined.zip(&whole).map(|(a, b)| a.abs_diff(*b)).max();
                    assert!(off <= Some(1), "{what} at {width}: off by {off:?}");
                }
            }
        }
    }

    /// What it is for: the beginning of a page does not wait for its end. Of a
    /// file that breaks off, the tiles before the break are there.
    #[test]
    fn tiles_are_handed_out_before_the_page_is_done() {
        let page = image::DynamicImage::ImageRgb8(image::ImageBuffer::from_fn(64, 4000, |x, y| {
            image::Rgb([(x * y % 251) as u8, (y % 256) as u8, (x * 3) as u8])
        }));
        let heights = [1000; 4];
        let request = pixels_request(64, 4000, &heights);
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 85)
            .encode_image(&page)
            .expect("encode jpeg");
        for (what, into_tiles, bytes) in [
            ("jpeg", jpeg_page_into_tiles as IntoTiles, jpeg),
            ("webp", webp_page_into_tiles, lossy_webp(&page)),
            (
                "png",
                png_page_into_tiles,
                encoded(&page, image::ImageFormat::Png),
            ),
        ] {
            let whole = general_tiles(&bytes, &heights).expect("a whole page");
            let mut tiles = Vec::new();
            let half = &bytes[..bytes.len() * 6 / 10];
            let size = into_tiles(half, &request, &mut |tile| {
                tiles.push(tile);
                true
            });
            assert_eq!(size, None, "{what}");
            assert!((1..4).contains(&tiles.len()), "{what}: {}", tiles.len());
            assert!(tiles[..] == whole[..tiles.len()], "{what}");

            // Shrunk, too.
            let mut shrunk = 0;
            into_tiles(half, &pixels_request(48, 3000, &[750; 4]), &mut |_| {
                shrunk += 1;
                true
            });
            assert!((1..4).contains(&shrunk), "{what}: {shrunk}");

            // Told to stop, it does.
            let mut taken = 0;
            let size = into_tiles(&bytes, &request, &mut |_| {
                taken += 1;
                taken < 2
            });
            assert_eq!((size, taken), (None, 2), "{what}");
        }
    }

    #[test]
    fn a_whole_webp_has_the_pixels_image_reads() {
        for alpha in [false, true] {
            let page = picture(alpha);
            for bytes in [lossy_webp(&page), encoded(&page, image::ImageFormat::WebP)] {
                let read = image::load_from_memory(&bytes).expect("read by image");
                assert!(webp::decode(&bytes) == Some(read), "alpha: {alpha}");
                assert_eq!(webp::decode(&bytes[..bytes.len() / 2]), None);
            }
        }
        // An animation is left to `image`, which shows its first picture.
        let mut animated = b"RIFF\x16\0\0\0WEBPVP8X\x0a\0\0\0\x02\0\0\0".to_vec();
        animated.extend([60, 0, 0, 82, 0, 0]);
        assert_eq!(webp::features(&animated), None);
        assert_eq!(webp::features(PAGE_420), None);
        assert_eq!(webp::features(&[]), None);
    }

    #[test]
    fn other_pages_are_left_to_the_general_path() {
        let own_size = pixels_request(61, 83, &[83]);
        let mut gray = Vec::new();
        JpegEncoder::new(&mut gray)
            .encode(&[90; 61 * 83], 61, 83, image::ExtendedColorType::L8)
            .expect("encode gray");
        let deep = image::DynamicImage::ImageRgb16(picture(false).to_rgb16());
        let deep = encoded(&deep, image::ImageFormat::Png);
        let png = png_bytes(61, 83);
        for (what, bytes) in [
            ("gray", &gray[..]),
            ("cmyk", PAGE_CMYK),
            ("progressive", PAGE_PROGRESSIVE),
            ("16 bits", &deep),
            ("cut short", &PAGE_420[..PAGE_420.len() / 2]),
            ("png cut short", &png[..png.len() / 2]),
            ("only a header", &PAGE_420[..20]),
            ("empty", &[]),
        ] {
            for into_tiles in [
                jpeg_page_into_tiles as IntoTiles,
                webp_page_into_tiles,
                png_page_into_tiles,
            ] {
                assert!(tiles_of(into_tiles, bytes, &own_size).is_none(), "{what}");
            }
        }
    }

    /// The decoder forgives a lot. Whatever is wrong with a file, decoding it
    /// into tiles gives the general path's pixels or leaves the page to it.
    #[test]
    fn a_damaged_jpeg_never_gives_other_pixels_than_the_general_path() {
        let mut decoded = 0;
        for at in 2..PAGE_420.len() {
            let mut bytes = PAGE_420.to_vec();
            bytes[at] ^= 0x55;
            // The damage may have hit the size.
            let Some((width, height)) = image_dimensions_from_bytes(&bytes) else {
                continue;
            };
            let request = pixels_request(width, height, &[height]);
            if let Some((_, tiles)) = tiles_of(jpeg_page_into_tiles, &bytes, &request) {
                decoded += 1;
                assert!(Some(tiles) == general_tiles(&bytes, &[height]), "byte {at}");
            }
        }
        assert!(decoded > 100, "only {decoded} damaged files were decoded");
    }
}
