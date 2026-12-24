//! Scaling pictures down.

use image::imageops::FilterType;

/// SIMD downscale via fast_image_resize (CatmullRom, same kernel family as
/// before; `use_alpha` keeps straight-alpha correctness for RGBA PNGs).
/// Shared by the reader's pages and the covers.
/// Returns None for non-8-bit pixel types (caller falls back) or on any
/// internal error (dimensions are pre-validated, so errors are unreachable
/// in practice but must never panic the reader).
pub(crate) fn fir_resize(
    img: &image::DynamicImage,
    new_width: u32,
    new_height: u32,
) -> Option<image::DynamicImage> {
    use fast_image_resize::images::Image as FirImage;
    use fast_image_resize::{
        FilterType as FirFilter, PixelType, ResizeAlg, ResizeOptions, Resizer,
    };
    // 8-bit only; 16-bit sources keep the image-crate fallback below.
    // (`img` serves as the source view directly: zero-copy, no alignment
    // pitfalls from borrowed slices.)
    let pixel_type = match img.color() {
        image::ColorType::L8 => PixelType::U8,
        image::ColorType::La8 => PixelType::U8x2,
        image::ColorType::Rgb8 => PixelType::U8x3,
        image::ColorType::Rgba8 => PixelType::U8x4,
        _ => return None,
    };
    let mut dst = FirImage::new(new_width, new_height, pixel_type);
    let mut resizer = Resizer::new();
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FirFilter::CatmullRom))
        .use_alpha(true);
    resizer.resize(img, &mut dst, &options).ok()?;
    let buffer = dst.buffer().to_vec();
    match pixel_type {
        PixelType::U8 => image::ImageBuffer::from_raw(new_width, new_height, buffer)
            .map(image::DynamicImage::ImageLuma8),
        PixelType::U8x2 => image::ImageBuffer::from_raw(new_width, new_height, buffer)
            .map(image::DynamicImage::ImageLumaA8),
        PixelType::U8x3 => image::ImageBuffer::from_raw(new_width, new_height, buffer)
            .map(image::DynamicImage::ImageRgb8),
        _ => image::ImageBuffer::from_raw(new_width, new_height, buffer)
            .map(image::DynamicImage::ImageRgba8),
    }
}

/// How many rows of the result the filter reaches past each side of a pixel.
pub(crate) const REACH: f64 = 2.;

/// Scales some rows of a page down, as [`fir_resize`] would as part of the
/// whole page.
///
/// `rows` are packed 8-bit samples: of the page's `width`, with so many
/// channels, the last of them alpha or not. What is scaled starts `top` rows
/// into them and is `span` rows tall; the rows around it, as far as the filter
/// reaches, count as well.
pub(crate) fn shrink_rows(
    rows: &[u8],
    (width, channels, alpha): (u32, usize, bool),
    (top, span): (f64, f64),
    (new_width, new_height): (u32, u32),
) -> Option<Vec<u8>> {
    use fast_image_resize::images::{Image, ImageRef};
    use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

    let pixel_type = match channels {
        1 => PixelType::U8,
        2 => PixelType::U8x2,
        3 => PixelType::U8x3,
        _ => PixelType::U8x4,
    };
    let height = u32::try_from(rows.len() / (width as usize * channels)).ok()?;
    // At the end of a page the sum can come out a hair past the last row, and
    // that is refused.
    let span = if top + span > f64::from(height) {
        (f64::from(height) - top).next_down()
    } else {
        span
    };
    let from = ImageRef::new(width, height, rows, pixel_type).ok()?;
    let mut to = Image::new(new_width, new_height, pixel_type);
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom))
        .use_alpha(alpha)
        .crop(0., top, f64::from(width), span);
    Resizer::new().resize(&from, &mut to, &options).ok()?;
    Some(to.into_vec())
}

/// A page at exactly the given size: with SIMD (AVX2 or SSE4.1, picked at run
/// time) for 8-bit pages, with the image crate for the rest.
pub(crate) fn scaled(page: &image::DynamicImage, width: u32, height: u32) -> image::DynamicImage {
    fir_resize(page, width, height)
        .unwrap_or_else(|| page.resize_exact(width, height, FilterType::CatmullRom))
}

/// The size of a `width` x `height` picture inside a box: its own shape, and
/// never larger than it is. The side that binds is exact, the other rounded.
pub(crate) fn contained_size(
    width: u32,
    height: u32,
    max_width: u32,
    max_height: u32,
) -> (u32, u32) {
    if width <= max_width && height <= max_height {
        return (width, height);
    }
    let (w, h) = (u64::from(width), u64::from(height));
    let (max_w, max_h) = (u64::from(max_width), u64::from(max_height));
    if w * max_h >= h * max_w {
        (max_width, ((h * max_w + w / 2) / w).max(1) as u32)
    } else {
        (((w * max_h + h / 2) / h).max(1) as u32, max_height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The last rows end where the page does, whatever the numbers round to.
    #[test]
    fn the_end_of_a_page_shrinks_at_any_height() {
        for own in (900..1500_u32).step_by(7) {
            for new in (300..900_u32).step_by(11) {
                let scale = f64::from(own) / f64::from(new);
                let start = f64::from(new - 100) * scale;
                let from = (start - REACH * scale - 1.).floor().max(0.);
                let rows = vec![9_u8; own as usize - from as usize];
                let shrunk =
                    shrink_rows(&rows, (1, 1, false), (start - from, 100. * scale), (1, 100));
                assert_eq!(shrunk, Some(vec![9; 100]), "{own} to {new}");
            }
        }
    }

    #[test]
    fn fir_resize_matches_image_crate_within_tolerance() {
        // Small-but-wide patterned fixtures: FIR CatmullRom must agree with
        // the image crate's CatmullRom reference (encoders differ, so no
        // exact-bytes assert — only perceptual closeness + exact dims).
        // 2600x100 RGB -> 2048x79.
        let rgb = image::ImageBuffer::from_fn(2600, 100, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x * y) % 256) as u8])
        });
        let src = image::DynamicImage::ImageRgb8(rgb);
        let fir = fir_resize(&src, 2048, 79).expect("fir resize");
        assert_eq!((fir.width(), fir.height()), (2048, 79));
        let reference = src.resize(2048, 79, FilterType::CatmullRom);
        let (mean, max) = mean_max_abs_diff(fir.to_rgb8().as_raw(), reference.to_rgb8().as_raw());
        assert!(mean < 2.0, "mean abs diff too large: {mean}");
        assert!(max < 30, "max abs diff too large: {max}");

        // Fully-opaque RGBA (the common comic case) must match tightly:
        // with alpha == 255 everywhere, premultiplied and straight-alpha
        // convolution are the same math up to float rounding.
        let rgba = image::ImageBuffer::from_fn(2600, 100, |x, y| {
            image::Rgba([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8, 255])
        });
        let src = image::DynamicImage::ImageRgba8(rgba);
        let fir = fir_resize(&src, 2048, 79).expect("fir resize rgba");
        assert_eq!((fir.width(), fir.height()), (2048, 79));
        let reference = src.resize(2048, 79, FilterType::CatmullRom);
        let (mean, max) = mean_max_abs_diff(fir.to_rgba8().as_raw(), reference.to_rgba8().as_raw());
        assert!(mean < 2.0, "rgba mean abs diff too large: {mean}");
        assert!(max < 30, "rgba max abs diff too large: {max}");

        // Varying alpha exercises the use_alpha path. FIR premultiplies
        // before convolution (the compositing-correct choice; the image
        // crate convolves straight alpha), so color channels may differ
        // where the alpha gradient is steep while alpha itself stays
        // close. This pins "sane", not "identical".
        let rgba = image::ImageBuffer::from_fn(2600, 100, |x, y| {
            image::Rgba([
                (x % 256) as u8,
                (y % 256) as u8,
                ((x + y) % 256) as u8,
                (x % 200 + 55) as u8,
            ])
        });
        let src = image::DynamicImage::ImageRgba8(rgba);
        let fir = fir_resize(&src, 2048, 79).expect("fir varying alpha");
        assert_eq!((fir.width(), fir.height()), (2048, 79));
        let reference = src.resize(2048, 79, FilterType::CatmullRom);
        let (color_mean, color_max, alpha_mean, alpha_max) =
            rgba_channel_diffs(&fir.to_rgba8(), &reference.to_rgba8());
        assert!(alpha_mean < 5.0, "alpha mean diff too large: {alpha_mean}");
        assert!(alpha_max < 16, "alpha max diff too large: {alpha_max}");
        assert!(color_mean < 10.0, "color mean diff too large: {color_mean}");
        assert!(color_max < 90, "color max diff too large: {color_max}");
    }

    #[test]
    fn fir_resize_falls_back_for_non_8bit_pixels() {
        let rgb16 = image::ImageBuffer::from_pixel(2600, 100, image::Rgb([1000u16, 2000, 3000]));
        let src = image::DynamicImage::ImageRgb16(rgb16);
        assert!(fir_resize(&src, 2048, 79).is_none());
        let page = scaled(&src, 2048, 79);
        assert_eq!((page.width(), page.height()), (2048, 79));
        assert_eq!(page.color(), image::ColorType::Rgb16);
    }

    fn mean_max_abs_diff(a: &[u8], b: &[u8]) -> (f64, u8) {
        assert_eq!(a.len(), b.len());
        let mut sum: u64 = 0;
        let mut max: u8 = 0;
        for (&x, &y) in a.iter().zip(b.iter()) {
            let d = x.abs_diff(y);
            sum += d as u64;
            max = max.max(d);
        }
        (sum as f64 / a.len() as f64, max)
    }

    fn rgba_channel_diffs(a: &image::RgbaImage, b: &image::RgbaImage) -> (f64, u8, f64, u8) {
        assert_eq!(a.dimensions(), b.dimensions());
        let (mut color_sum, mut alpha_sum): (u64, u64) = (0, 0);
        let (mut color_max, mut alpha_max): (u8, u8) = (0, 0);
        for (x, y) in a.pixels().zip(b.pixels()) {
            for c in 0..3 {
                let d = x[c].abs_diff(y[c]);
                color_sum += d as u64;
                color_max = color_max.max(d);
            }
            let d = x[3].abs_diff(y[3]);
            alpha_sum += d as u64;
            alpha_max = alpha_max.max(d);
        }
        let n = a.pixels().len() as f64;
        (
            color_sum as f64 / (3.0 * n),
            color_max,
            alpha_sum as f64 / n,
            alpha_max,
        )
    }

    #[test]
    fn contained_size_keeps_the_shape_and_never_grows() {
        // Fits already: as it is, not scaled up to the box.
        assert_eq!(contained_size(200, 100, 900, 1300), (200, 100));
        assert_eq!(contained_size(900, 1300, 900, 1300), (900, 1300));
        // The width binds, then the height.
        assert_eq!(contained_size(2000, 1000, 900, 1300), (900, 450));
        assert_eq!(contained_size(1000, 2600, 900, 1300), (500, 1300));
        // Rounded to the nearest pixel, and never to nothing.
        assert_eq!(contained_size(1001, 2000, 900, 1300), (651, 1300));
        assert_eq!(contained_size(30000, 10, 900, 1300), (900, 1));
    }
}
