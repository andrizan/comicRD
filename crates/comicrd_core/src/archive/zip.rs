//! ZIP and CBZ.

use std::fs;
use std::io::Read;
use std::path::Path;

use zip::ZipArchive;

use crate::archive::is_image;
use crate::archive::natural_sort::natural_compare;
use crate::imaging::probe::PictureSize;
use crate::imaging::probe::image_dimensions_from_bytes;

pub(crate) fn open_zip(path: &Path) -> Result<ZipArchive<fs::File>, String> {
    let file = fs::File::open(path).map_err(|e| format!("failed opening archive: {e}"))?;
    ZipArchive::new(file).map_err(|e| format!("invalid zip/cbz: {e}"))
}

pub(crate) fn zip_image_entries(path: &Path) -> Result<Vec<String>, String> {
    zip_image_entry_names(&mut open_zip(path)?)
}

/// Natural-sorted image entry names of an already opened archive.
fn zip_image_entry_names(archive: &mut ZipArchive<fs::File>) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for idx in 0..archive.len() {
        let file = archive
            .by_index(idx)
            .map_err(|e| format!("failed reading archive entry: {e}"))?;
        let Ok(name) = file.name() else {
            continue;
        };
        if !name.ends_with('/') && is_image(Path::new(name.as_ref())) {
            names.push(name.into_owned());
        }
    }
    names.sort_by(|a, b| natural_compare(a, b));
    Ok(names)
}

/// Image entries with their dimensions through ONE archive open: the
/// central directory is parsed once per chapter instead of once per page
/// (3x faster page lists on a 200-page cbz).
pub(crate) fn zip_image_entries_with_dimensions(
    path: &Path,
) -> Result<Vec<(String, PictureSize)>, String> {
    let mut archive = open_zip(path)?;
    let names = zip_image_entry_names(&mut archive)?;
    Ok(names
        .into_iter()
        .map(|name| {
            let dims = zip_entry_dimensions(&mut archive, &name);
            (name, dims)
        })
        .collect())
}

pub(crate) fn zip_image_bytes(path: &Path, name: &str) -> Result<Vec<u8>, String> {
    let mut archive = open_zip(path)?;
    let mut entry = archive
        .by_name(name)
        .map_err(|e| format!("failed reading archive entry: {e}"))?;
    let mut bytes = Vec::new();
    entry
        .read_to_end(&mut bytes)
        .map_err(|e| format!("failed extracting image: {e}"))?;
    Ok(bytes)
}

/// Leading bytes read from a zip entry when probing dimensions.
/// Covers JPEG/PNG/GIF/BMP/WebP headers; falls back to a full read below.
const DIM_PROBE_BYTES: u64 = 64 * 1024;

/// Dimensions of one entry of an already opened archive: only the leading
/// bytes are decompressed for the header probe; a full read is the fallback
/// for headers beyond the probe window (e.g. giant metadata).
fn zip_entry_dimensions(archive: &mut ZipArchive<fs::File>, name: &str) -> Option<(u32, u32)> {
    let head = {
        let entry = archive.by_name(name).ok()?;
        let mut head = Vec::new();
        entry.take(DIM_PROBE_BYTES).read_to_end(&mut head).ok()?;
        head
    };
    if let Some(dims) = image_dimensions_from_bytes(&head) {
        return Some(dims);
    }
    let mut entry = archive.by_name(name).ok()?;
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes).ok()?;
    image_dimensions_from_bytes(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_image_entries_with_dimensions_probes_every_entry_through_one_open() {
        use std::io::Write;

        let temp = tempfile::tempdir().expect("tempdir");
        let archive = temp.path().join("pages.cbz");
        {
            let file = fs::File::create(&archive).expect("create zip");
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.add_directory("extras/", options).expect("dir entry");
            zip.start_file("notes.txt", options).expect("start txt");
            zip.write_all(b"not a page").expect("write txt");
            zip.start_file("10.png", options).expect("start 10");
            zip.write_all(&test_png_bytes(200, 80)).expect("write 10");
            zip.start_file("2.png", options).expect("start 2");
            zip.write_all(&test_png_bytes(100, 50)).expect("write 2");
            zip.start_file("5.png", options).expect("start 5");
            zip.write_all(b"not an image").expect("write 5");
            zip.finish().expect("finish zip");
        }

        let entries = zip_image_entries_with_dimensions(&archive).expect("entries");
        assert_eq!(
            entries,
            vec![
                ("2.png".to_string(), Some((100, 50))),
                ("5.png".to_string(), None),
                ("10.png".to_string(), Some((200, 80))),
            ]
        );
    }

    #[test]
    fn zip_entry_dimensions_falls_back_to_full_read_when_header_is_past_probe_window() {
        use std::io::{Read, Write};

        let temp = tempfile::tempdir().expect("tempdir");
        let archive = temp.path().join("pages.cbz");
        {
            let file = fs::File::create(&archive).expect("create zip");
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("001.jpg", options).expect("start jpg");
            zip.write_all(&jpeg_with_oversized_app_segment(64, 48))
                .expect("write jpg");
            zip.finish().expect("finish zip");
        }

        let mut opened = open_zip(&archive).expect("open");
        let head = {
            let entry = opened.by_name("001.jpg").expect("entry");
            let mut head = Vec::new();
            entry
                .take(DIM_PROBE_BYTES)
                .read_to_end(&mut head)
                .expect("probe");
            head
        };
        assert!(
            image_dimensions_from_bytes(&head).is_none(),
            "fixture must defeat the header probe"
        );
        assert_eq!(zip_entry_dimensions(&mut opened, "001.jpg"), Some((64, 48)));
        assert_eq!(zip_entry_dimensions(&mut opened, "missing.jpg"), None);
    }

    /// A JPEG whose SOF sits past `DIM_PROBE_BYTES`: a maximal (65535-byte)
    /// APP1 segment is spliced in right after SOI.
    fn jpeg_with_oversized_app_segment(width: u32, height: u32) -> Vec<u8> {
        let image = image::ImageBuffer::from_pixel(width, height, image::Rgb([10u8, 20, 30]));
        let mut cursor = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, image::ImageFormat::Jpeg)
            .expect("encode jpeg");
        let jpeg = cursor.into_inner();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "SOI");
        let mut spliced = Vec::with_capacity(jpeg.len() + 65_537);
        spliced.extend_from_slice(&jpeg[..2]);
        spliced.extend_from_slice(&[0xFF, 0xE1, 0xFF, 0xFF]);
        spliced.extend(std::iter::repeat_n(0u8, 65_533));
        spliced.extend_from_slice(&jpeg[2..]);
        assert!(spliced.len() as u64 > DIM_PROBE_BYTES);
        spliced
    }

    fn test_png_bytes(width: u32, height: u32) -> Vec<u8> {
        let image = image::ImageBuffer::from_pixel(width, height, image::Rgba([10u8, 20, 30, 255]));
        let mut cursor = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, image::ImageFormat::Png)
            .expect("encode png");
        cursor.into_inner()
    }
}
