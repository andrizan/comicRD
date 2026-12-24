//! WebP pages, decoded by libwebp.
//!
//! The decoder of the `image` crate gives the same pixels but takes three times
//! as long, and hands a page out only when all of it is done. Chapters come as
//! pages up to 15,000 rows tall, which took a third of a second each; libwebp
//! has the first rows of one after about 10 ms.

use std::{ffi::c_int, ptr::NonNull};

use image::DynamicImage;
use libwebp_sys::{
    VP8StatusCode, WEBP_CSP_MODE, WebPBitstreamFeatures, WebPDecodeRGBAInto, WebPDecodeRGBInto,
    WebPGetFeatures, WebPIDecGetRGB, WebPIDecoder, WebPIDelete, WebPINewRGB, WebPIUpdate,
};

/// How much of the file the decoder is given at a time. Less than the smallest
/// tile takes, so that a tile is noticed soon after its last row is done.
const STEP: usize = 8 * 1024;

/// Width, height and whether there is an alpha channel. `None` when it is no
/// WebP, a broken one, or an animation.
pub(crate) fn features(bytes: &[u8]) -> Option<(u32, u32, bool)> {
    let mut found = WebPBitstreamFeatures {
        width: 0,
        height: 0,
        has_alpha: 0,
        has_animation: 0,
        format: 0,
        pad: [0; 5],
    };
    // SAFETY: the pointer and the length are those of one slice, and `found`
    // outlives the call.
    let status = unsafe { WebPGetFeatures(bytes.as_ptr(), bytes.len(), &raw mut found) };
    let still = status == VP8StatusCode::VP8_STATUS_OK && found.has_animation == 0;
    still.then_some((
        u32::try_from(found.width).ok()?,
        u32::try_from(found.height).ok()?,
        found.has_alpha != 0,
    ))
}

/// A whole still WebP; `None` for anything else and for a damaged one.
pub(crate) fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let (width, height, alpha) = features(bytes)?;
    let stride = width as usize * if alpha { 4 } else { 3 };
    let mut pixels = vec![0_u8; stride * height as usize];
    let into = if alpha {
        WebPDecodeRGBAInto
    } else {
        WebPDecodeRGBInto
    };
    // SAFETY: both pointers go with the length of their own slice. Rows are
    // `stride` apart, and libwebp refuses a buffer that is too small for them.
    let decoded = unsafe {
        into(
            bytes.as_ptr(),
            bytes.len(),
            pixels.as_mut_ptr(),
            pixels.len(),
            c_int::try_from(stride).ok()?,
        )
    };
    if decoded.is_null() {
        return None;
    }
    if alpha {
        image::RgbaImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgba8)
    } else {
        image::RgbImage::from_raw(width, height, pixels).map(DynamicImage::ImageRgb8)
    }
}

/// A still WebP being decoded top to bottom, as BGRA with straight alpha.
pub(crate) struct Rows<'a> {
    decoder: NonNull<WebPIDecoder>,
    bytes: &'a [u8],
    /// How much of `bytes` the decoder has been given.
    given: usize,
    complete: bool,
}

impl<'a> Rows<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Option<Self> {
        // SAFETY: without a buffer of ours libwebp makes one itself.
        let decoder = unsafe { WebPINewRGB(WEBP_CSP_MODE::MODE_BGRA, std::ptr::null_mut(), 0, 0) };
        Some(Self {
            decoder: NonNull::new(decoder)?,
            bytes,
            given: 0,
            complete: false,
        })
    }

    /// Decodes a little further. `false` when there is nothing left to do: the
    /// picture is complete, or damaged.
    pub(crate) fn advance(&mut self) -> bool {
        if self.complete || self.given == self.bytes.len() {
            return false;
        }
        self.given = (self.given + STEP).min(self.bytes.len());
        // SAFETY: `given` bytes of the slice are there, and it stays where it
        // is for as long as the decoder, which `'a` sees to.
        let status = unsafe { WebPIUpdate(self.decoder.as_ptr(), self.bytes.as_ptr(), self.given) };
        self.complete = status == VP8StatusCode::VP8_STATUS_OK;
        self.complete || status == VP8StatusCode::VP8_STATUS_SUSPENDED
    }

    /// The rows decoded so far, packed; empty before the first one.
    pub(crate) fn pixels(&self) -> &[u8] {
        let (mut last, mut width, mut stride) = (0, 0, 0);
        // SAFETY: the decoder is alive and the three numbers outlive the call.
        let start = unsafe {
            WebPIDecGetRGB(
                self.decoder.as_ptr(),
                &raw mut last,
                &raw mut width,
                std::ptr::null_mut(),
                &raw mut stride,
            )
        };
        if start.is_null() || last <= 0 || stride != width * 4 {
            return &[];
        }
        // SAFETY: libwebp has written `last` rows of `stride` bytes from
        // `start` on. The buffer lives as long as the decoder and is written to
        // by `advance` only, which cannot run while this borrow lasts.
        unsafe { std::slice::from_raw_parts(start, last as usize * stride as usize) }
    }
}

impl Drop for Rows<'_> {
    fn drop(&mut self) {
        // SAFETY: made by `new` and deleted only here.
        unsafe { WebPIDelete(self.decoder.as_ptr()) };
    }
}
