//! Finding ComicInfo.xml in a folder or an archive.

use std::fs;
use std::io::Read;
use std::path::Path;

use unrar::Archive;

use crate::archive::rar::rar_image_bytes;
use crate::archive::sevenz::open_sevenz;
use crate::archive::tar::{open_tar, tar_entry_name};
use crate::archive::zip::open_zip;
use crate::archive::{is_rar_archive, is_sevenz_archive, is_tar_archive, is_zip_archive};
use crate::db::normalize_slashes;

pub(crate) fn is_comic_info_name(name: &str) -> bool {
    Path::new(name)
        .file_name()
        .is_some_and(|file| file.eq_ignore_ascii_case("ComicInfo.xml"))
}

/// The entry name of an archive's ComicInfo.xml, preferring the shallowest.
fn pick_comic_info_entry(names: impl IntoIterator<Item = String>) -> Option<String> {
    names
        .into_iter()
        .filter(|name| is_comic_info_name(name))
        .min_by_key(|name| comic_info_depth(name))
}

/// Sort key of a ComicInfo.xml entry: the root one first.
fn comic_info_depth(name: &str) -> (usize, usize) {
    (name.matches('/').count(), name.len())
}

/// Raw ComicInfo.xml of a comic or chapter source: the file of that name in
/// a folder, or the archive entry. None when there is none or it cannot be
/// read (metadata never blocks reading).
pub(crate) fn comic_info_bytes(source: &Path) -> Option<Vec<u8>> {
    if source.is_dir() {
        let file = fs::read_dir(source)
            .ok()?
            .filter_map(Result::ok)
            .find(|entry| entry.file_name().eq_ignore_ascii_case("ComicInfo.xml"))?;
        return fs::read(file.path()).ok();
    }
    if is_zip_archive(source) {
        let mut archive = open_zip(source).ok()?;
        let names = archive
            .file_names()
            .filter_map(Result::ok)
            .map(|name| name.into_owned())
            .collect::<Vec<_>>();
        let name = pick_comic_info_entry(names)?;
        let mut entry = archive.by_name(&name).ok()?;
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).ok()?;
        return Some(bytes);
    }
    if is_rar_archive(source) {
        let listing = Archive::new(source).open_for_listing().ok()?;
        let names = listing
            .filter_map(Result::ok)
            .filter(|entry| entry.is_file())
            .map(|entry| normalize_slashes(entry.filename.to_string_lossy().as_ref()));
        let name = pick_comic_info_entry(names)?;
        return rar_image_bytes(source, &name).ok();
    }
    if is_sevenz_archive(source) {
        let mut reader = open_sevenz(source).ok()?;
        let names = reader
            .archive()
            .files
            .iter()
            .filter(|entry| !entry.is_directory())
            .map(|entry| entry.name().to_string())
            .collect::<Vec<_>>();
        let name = pick_comic_info_entry(names)?;
        return reader.read_file(&name).ok();
    }
    if is_tar_archive(source) {
        // Tar reads front to back: keep the shallowest one met so far.
        let mut archive = open_tar(source).ok()?;
        let mut best: Option<((usize, usize), Vec<u8>)> = None;
        for entry in archive.entries_with_seek().ok()?.filter_map(Result::ok) {
            let mut entry = entry;
            let Some(name) = tar_entry_name(&entry).filter(|name| is_comic_info_name(name)) else {
                continue;
            };
            let depth = comic_info_depth(&name);
            if best.as_ref().is_some_and(|(known, _)| *known <= depth) {
                continue;
            }
            let mut bytes = Vec::new();
            if entry.read_to_end(&mut bytes).is_ok() {
                best = Some((depth, bytes));
            }
        }
        return best.map(|(_, bytes)| bytes);
    }
    None
}
