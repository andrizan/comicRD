//! TAR and CBT.

use std::fs;
use std::io::Read;
use std::path::Path;

use crate::archive::is_page_entry;
use crate::archive::natural_sort::natural_compare;
use crate::db::normalize_slashes;

pub(crate) fn open_tar(path: &Path) -> Result<tar::Archive<fs::File>, String> {
    let file = fs::File::open(path).map_err(|e| format!("failed opening archive: {e}"))?;
    Ok(tar::Archive::new(file))
}

pub(crate) fn tar_entry_name(entry: &tar::Entry<'_, fs::File>) -> Option<String> {
    if !entry.header().entry_type().is_file() {
        return None;
    }
    let path = entry.path().ok()?;
    Some(normalize_slashes(path.to_string_lossy().as_ref()))
}

pub(crate) fn tar_image_entries(path: &Path) -> Result<Vec<String>, String> {
    let mut archive = open_tar(path)?;
    let mut names = Vec::new();
    // Seeks past each entry's data: listing reads only the headers.
    for entry in archive
        .entries_with_seek()
        .map_err(|e| format!("invalid tar/cbt: {e}"))?
    {
        let entry = entry.map_err(|e| format!("failed reading tar/cbt entry: {e}"))?;
        if let Some(name) = tar_entry_name(&entry).filter(|name| is_page_entry(name)) {
            names.push(name);
        }
    }
    names.sort_by(|a, b| natural_compare(a, b));
    Ok(names)
}

pub(crate) fn tar_image_bytes(path: &Path, name: &str) -> Result<Vec<u8>, String> {
    let mut archive = open_tar(path)?;
    for entry in archive
        .entries_with_seek()
        .map_err(|e| format!("invalid tar/cbt: {e}"))?
    {
        let mut entry = entry.map_err(|e| format!("failed reading tar/cbt entry: {e}"))?;
        if tar_entry_name(&entry).as_deref() == Some(name) {
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .map_err(|e| format!("failed extracting tar/cbt image: {e}"))?;
            return Ok(bytes);
        }
    }
    Err(format!("tar/cbt image entry not found: {name}"))
}
