//! 7Z and CB7.

use std::fs;
use std::path::Path;

use crate::archive::is_page_entry;
use crate::archive::natural_sort::natural_compare;
use crate::db::normalize_slashes;

pub(crate) fn open_sevenz(path: &Path) -> Result<sevenz_rust2::ArchiveReader<fs::File>, String> {
    sevenz_rust2::ArchiveReader::open(path, sevenz_rust2::Password::empty())
        .map_err(|e| format!("invalid 7z/cb7: {e}"))
}

pub(crate) fn sevenz_image_entries(path: &Path) -> Result<Vec<String>, String> {
    let reader = open_sevenz(path)?;
    let mut names = reader
        .archive()
        .files
        .iter()
        .filter(|entry| !entry.is_directory() && entry.has_stream())
        .map(|entry| normalize_slashes(entry.name()))
        .filter(|name| is_page_entry(name))
        .collect::<Vec<_>>();
    names.sort_by(|a, b| natural_compare(a, b));
    Ok(names)
}

/// One entry of a 7z archive. Solid blocks are decoded up to the entry, so
/// the reader only does this for a single page (thumbnails); it reads whole
/// chapters through `extract_images_in_one_pass`.
pub(crate) fn sevenz_image_bytes(path: &Path, name: &str) -> Result<Vec<u8>, String> {
    let mut reader = open_sevenz(path)?;
    let original = reader
        .archive()
        .files
        .iter()
        .find(|entry| normalize_slashes(entry.name()) == name)
        .map(|entry| entry.name().to_string())
        .ok_or_else(|| format!("7z/cb7 image entry not found: {name}"))?;
    reader
        .read_file(&original)
        .map_err(|e| format!("failed extracting 7z/cb7 image: {e}"))
}
