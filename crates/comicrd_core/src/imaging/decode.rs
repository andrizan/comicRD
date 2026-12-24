//! Decoding pages into tiles of pixels.

use crate::imaging::page::{outgoing_size, outgoing_tiles};
use crate::model::{PagePixels, PagePixelsRequest, TilePixels};

/// The most bytes the image crate decodes a page into (its default limit).
const MAX_DECODED_BYTES: u64 = 512 * 1024 * 1024;

/// A colour JPEG that goes out at its own size, decoded as BGRA straight into
/// its tiles. The pixels are those of the general path (the same decoder with
/// the same options), without its RGB copy of the whole page and the pass
/// that turns it into BGRA, about a quarter of the work.
///
/// `None` for everything else: another format, a page to scale down, a
/// grayscale or CMYK JPEG (zune-jpeg does not turn those into BGRA), a
/// progressive one, a damaged file. The general path then does the work, or
/// says what is wrong.
pub(crate) fn jpeg_page_into_tiles(
    bytes: &[u8],
    request: &PagePixelsRequest,
) -> Option<PagePixels> {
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
    let own = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    let decoded_bytes = u64::from(own.0) * u64::from(own.1) * 3;
    if decoded_bytes == 0 || decoded_bytes > MAX_DECODED_BYTES || outgoing_size(request, own) != own
    {
        return None;
    }

    let stride = width * 4;
    let tile_heights = outgoing_tiles(request, own.1).ok()?;
    let mut tiles = Vec::with_capacity(tile_heights.len());
    let mut rows = decoder.scanline_output();
    for height in tile_heights {
        let mut bgra = vec![0_u8; stride * height as usize];
        let mut filled = 0;
        while filled < bgra.len() {
            // A file that ends early asks for more input here.
            match rows.read_scanlines(&mut bgra[filled..], stride).ok()? {
                ScanlineReadStatus::RowsProcessed { rows } if rows > 0 => filled += rows * stride,
                _ => return None,
            }
        }
        tiles.push(TilePixels {
            width: own.0,
            height,
            bgra,
        });
    }
    matches!(rows.finish(), Ok(ScanlineStatus::Complete)).then_some(PagePixels {
        width: own.0,
        height: own.1,
        tiles,
    })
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
            let mut bgra = vec![0_u8; tile.len() / channels * 4];
            let (pixels, _) = bgra.as_chunks_mut::<4>();
            match channels {
                1 => {
                    for (pixel, &l) in pixels.iter_mut().zip(tile) {
                        *pixel = [l, l, l, 255];
                    }
                }
                2 => {
                    for (pixel, &[l, a]) in pixels.iter_mut().zip(tile.as_chunks::<2>().0) {
                        *pixel = [l, l, l, a];
                    }
                }
                3 => {
                    for (pixel, &[r, g, b]) in pixels.iter_mut().zip(tile.as_chunks::<3>().0) {
                        *pixel = [b, g, r, 255];
                    }
                }
                _ => {
                    for (pixel, &[r, g, b, a]) in pixels.iter_mut().zip(tile.as_chunks::<4>().0) {
                        *pixel = [b, g, r, a];
                    }
                }
            }
            TilePixels {
                width,
                height,
                bgra,
            }
        })
        .collect()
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

    #[test]
    fn a_jpeg_decoded_into_its_tiles_has_the_pixels_of_the_general_path() {
        let mut page_444 = Vec::new();
        JpegEncoder::new_with_quality(&mut page_444, 85)
            .encode_image(&image::ImageBuffer::from_fn(61, 83, |x, y| {
                image::Rgb([(x * 4) as u8, (y * 3) as u8, (x * y % 256) as u8])
            }))
            .expect("encode 4:4:4");
        for bytes in [PAGE_420, &page_444] {
            // Cuts on and off the 16 rows a decoder works in, one-row tiles.
            for heights in [&[83][..], &[16, 67], &[1, 20, 1, 61], &[1; 83]] {
                let page = jpeg_page_into_tiles(bytes, &pixels_request(61, 83, heights))
                    .expect("decoded into its tiles");
                assert_eq!((page.width, page.height), (61, 83));
                assert!(
                    Some(page.tiles) == general_tiles(bytes, heights),
                    "{heights:?}"
                );
            }
            // Shown larger: the page's own rows, in the same proportions.
            let page = jpeg_page_into_tiles(bytes, &pixels_request(122, 166, &[40, 126]))
                .expect("decoded into its tiles");
            assert!(Some(page.tiles) == general_tiles(bytes, &[20, 63]));
            // Contained in a larger box: one tile.
            let contained = PagePixelsRequest {
                contain: true,
                ..pixels_request(200, 100, &[100])
            };
            let page = jpeg_page_into_tiles(bytes, &contained).expect("decoded into its tile");
            assert!(Some(page.tiles) == general_tiles(bytes, &[83]));
        }
    }

    #[test]
    fn other_pages_are_left_to_the_general_path() {
        let own_size = pixels_request(61, 83, &[83]);
        let mut gray = Vec::new();
        JpegEncoder::new(&mut gray)
            .encode(&[90; 61 * 83], 61, 83, image::ExtendedColorType::L8)
            .expect("encode gray");
        let cut_short = &PAGE_420[..PAGE_420.len() / 2];
        for (what, bytes) in [
            ("gray", &gray[..]),
            ("cmyk", PAGE_CMYK),
            ("progressive", PAGE_PROGRESSIVE),
            ("png", &png_bytes(61, 83)),
            ("cut short", cut_short),
            ("only a header", &PAGE_420[..20]),
            ("empty", &[]),
        ] {
            assert!(jpeg_page_into_tiles(bytes, &own_size).is_none(), "{what}");
        }
        // To be scaled down, both ways of asking for it.
        assert!(jpeg_page_into_tiles(PAGE_420, &pixels_request(30, 40, &[40])).is_none());
        let contained = PagePixelsRequest {
            contain: true,
            ..pixels_request(61, 40, &[40])
        };
        assert!(jpeg_page_into_tiles(PAGE_420, &contained).is_none());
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
            if let Some(page) = jpeg_page_into_tiles(&bytes, &request) {
                decoded += 1;
                assert!(
                    Some(page.tiles) == general_tiles(&bytes, &[height]),
                    "byte {at}"
                );
            }
        }
        assert!(decoded > 100, "only {decoded} damaged files were decoded");
    }
}
