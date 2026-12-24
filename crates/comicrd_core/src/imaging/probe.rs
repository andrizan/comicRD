//! The size of a picture, from its header.

use std::io::Cursor;
use std::path::Path;

/// Width and height of a picture, when its header says so.
pub(crate) type PictureSize = Option<(u32, u32)>;

pub(crate) fn image_dimensions_from_path(path: &Path) -> PictureSize {
    image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

pub(crate) fn image_dimensions_from_bytes(bytes: &[u8]) -> PictureSize {
    image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}
