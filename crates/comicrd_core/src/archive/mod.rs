//! The sources chapters are read from: folders and archives.

pub(crate) mod comic_info;
pub(crate) mod contents;
pub(crate) mod folder;
pub(crate) mod natural_sort;
pub(crate) mod page_source;
pub(crate) mod rar;
pub(crate) mod session;
pub(crate) mod sevenz;
pub(crate) mod tar;
pub(crate) mod zip;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::archive::folder::{LOOSE_PAGES, chapter_images, ignored_fs_entry};
use crate::archive::rar::{rar_image_bytes, rar_image_entries};
use crate::archive::sevenz::{open_sevenz, sevenz_image_bytes, sevenz_image_entries};
use crate::archive::tar::{open_tar, tar_entry_name, tar_image_bytes, tar_image_entries};
use crate::archive::zip::{zip_image_bytes, zip_image_entries};
use crate::db::normalize_slashes;

pub(crate) fn ext_eq(path: &Path, target: &str) -> bool {
    path.extension()
        .and_then(|v| v.to_str())
        .map(|e| e.eq_ignore_ascii_case(target))
        .unwrap_or(false)
}

pub(crate) fn is_archive(path: &Path) -> bool {
    is_zip_archive(path) || is_rar_archive(path) || is_sevenz_archive(path) || is_tar_archive(path)
}

pub(crate) fn is_zip_archive(path: &Path) -> bool {
    ext_eq(path, "zip") || ext_eq(path, "cbz")
}

pub(crate) fn is_rar_archive(path: &Path) -> bool {
    ext_eq(path, "cbr") || ext_eq(path, "rar")
}

pub(crate) fn is_sevenz_archive(path: &Path) -> bool {
    ext_eq(path, "cb7") || ext_eq(path, "7z")
}

pub(crate) fn is_tar_archive(path: &Path) -> bool {
    ext_eq(path, "cbt") || ext_eq(path, "tar")
}

/// Archive types whose pages are served from a session dir extracted on
/// first access (see `ensure_session`): unrar, solid 7z blocks and tar
/// can only be read front to back, so one entry at a time would be slow.
pub(crate) fn uses_extract_session(source_type: &str) -> bool {
    matches!(source_type, "cbr" | "rar" | "cb7" | "7z" | "cbt" | "tar")
}

pub(crate) fn source_type_for_path(path: &Path) -> String {
    if path.is_dir() {
        return "folder".to_string();
    }
    path.extension()
        .and_then(|v| v.to_str())
        .map(|v| v.to_ascii_lowercase())
        .unwrap_or_else(|| "zip".to_string())
}

/// The extensions a page is told by, in lower case.
pub const PAGE_FORMATS: [&str; 7] = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "avif"];

pub(crate) fn is_image(path: &Path) -> bool {
    PAGE_FORMATS.iter().any(|format| ext_eq(path, format))
}

pub(crate) fn chapter_size_bytes(path: &Path, source_type: &str) -> i64 {
    if matches!(source_type, "folder" | LOOSE_PAGES) {
        let mut total: i64 = 0;
        for entry in chapter_images(path, source_type) {
            if let Ok(meta) = fs::metadata(&entry) {
                total = total.saturating_add(meta.len() as i64);
            }
        }
        total
    } else {
        fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0)
    }
}

pub(crate) fn archive_image_entries(path: &Path) -> Result<Vec<String>, String> {
    if is_rar_archive(path) {
        return rar_image_entries(path);
    }
    if is_sevenz_archive(path) {
        return sevenz_image_entries(path);
    }
    if is_tar_archive(path) {
        return tar_image_entries(path);
    }
    zip_image_entries(path)
}

pub(crate) fn archive_image_bytes(path: &Path, name: &str) -> Result<Vec<u8>, String> {
    if is_rar_archive(path) {
        return rar_image_bytes(path, name);
    }
    if is_sevenz_archive(path) {
        return sevenz_image_bytes(path, name);
    }
    if is_tar_archive(path) {
        return tar_image_bytes(path, name);
    }
    zip_image_bytes(path, name)
}

/// A page entry of a 7z or tar archive: an image that is not hidden or
/// system metadata (`__MACOSX`, dotfiles).
pub(crate) fn is_page_entry(name: &str) -> bool {
    let path = Path::new(name);
    is_image(path) && !ignored_fs_entry(path)
}

/// Streams every page entry of a 7z/cb7 or tar/cbt archive into `dir` in a
/// single pass, returning `(entry name, written file)` in archive order. The
/// files are named `entry-<n>`; the caller renames them into page order.
pub(crate) fn extract_images_in_one_pass(
    path: &Path,
    dir: &Path,
) -> Result<Vec<(String, PathBuf)>, String> {
    let mut written = Vec::new();
    let mut write_entry = |name: String, reader: &mut dyn Read| -> Result<(), String> {
        let target = dir.join(format!("entry-{}", written.len()));
        let mut file =
            fs::File::create(&target).map_err(|e| format!("failed writing session file: {e}"))?;
        std::io::copy(reader, &mut file)
            .map_err(|e| format!("failed extracting archive entry: {e}"))?;
        written.push((name, target));
        Ok(())
    };
    if is_sevenz_archive(path) {
        let mut reader = open_sevenz(path)?;
        let mut failure = None;
        reader
            .for_each_entries(|entry, data| {
                let name = normalize_slashes(entry.name());
                if entry.is_directory() || !entry.has_stream() || !is_page_entry(&name) {
                    return Ok(true);
                }
                match write_entry(name, data) {
                    Ok(()) => Ok(true),
                    Err(error) => {
                        failure = Some(error);
                        Ok(false)
                    }
                }
            })
            .map_err(|e| format!("failed extracting 7z/cb7: {e}"))?;
        if let Some(error) = failure {
            return Err(error);
        }
    } else if is_tar_archive(path) {
        let mut archive = open_tar(path)?;
        for entry in archive
            .entries()
            .map_err(|e| format!("invalid tar/cbt: {e}"))?
        {
            let mut entry = entry.map_err(|e| format!("failed reading tar/cbt entry: {e}"))?;
            if let Some(name) = tar_entry_name(&entry).filter(|name| is_page_entry(name)) {
                write_entry(name, &mut entry)?;
            }
        }
    } else {
        return Err(format!("not a 7z or tar archive: {}", path.display()));
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ext_eq_matches_case_insensitive() {
        assert!(ext_eq(Path::new("image.JPG"), "jpg"));
        assert!(ext_eq(Path::new("image.Jpeg"), "jpeg"));
        assert!(ext_eq(Path::new("image.png"), "png"));
        assert!(!ext_eq(Path::new("image.png"), "jpg"));
        assert!(!ext_eq(Path::new("noext"), "jpg"));
    }

    #[test]
    fn is_archive_recognizes_extensions() {
        assert!(is_archive(Path::new("comic.cbz")));
        assert!(is_archive(Path::new("comic.cbr")));
        assert!(is_archive(Path::new("comic.zip")));
        assert!(is_archive(Path::new("comic.rar")));
        assert!(!is_archive(Path::new("comic.cb")));
        assert!(!is_archive(Path::new("image.png")));
        assert!(!is_archive(Path::new("folder")));
    }

    #[test]
    fn source_type_for_path_returns_extension() {
        assert_eq!(source_type_for_path(Path::new("comic.cbz")), "cbz");
        assert_eq!(source_type_for_path(Path::new("comic.cbr")), "cbr");
        assert_eq!(source_type_for_path(Path::new("comic.zip")), "zip");
        assert_eq!(source_type_for_path(Path::new("comic.rar")), "rar");
        assert_eq!(source_type_for_path(Path::new("noext")), "zip");
        assert_eq!(source_type_for_path(Path::new("noext")), "zip");
    }

    #[test]
    fn is_image_recognizes_extensions() {
        assert!(is_image(Path::new("page.jpg")));
        assert!(is_image(Path::new("page.jpeg")));
        assert!(is_image(Path::new("page.png")));
        assert!(is_image(Path::new("page.webp")));
        assert!(is_image(Path::new("page.gif")));
        assert!(is_image(Path::new("page.bmp")));
        assert!(is_image(Path::new("page.avif")));
        assert!(!is_image(Path::new("page.txt")));
        assert!(!is_image(Path::new("page.cbz")));
    }

    #[test]
    fn chapter_size_bytes_sums_image_files_in_folder() {
        let temp = tempfile::tempdir().expect("tempdir");
        let chapter_dir = temp.path().join("Chapter 1");
        fs::create_dir_all(&chapter_dir).expect("chapter");
        fs::write(chapter_dir.join("001.png"), vec![0u8; 1024]).expect("p1");
        fs::write(chapter_dir.join("002.png"), vec![0u8; 2048]).expect("p2");
        fs::write(chapter_dir.join("Thumbs.db"), b"junk").expect("thumbs");
        fs::write(chapter_dir.join("notes.txt"), b"junk").expect("notes");
        fs::create_dir_all(chapter_dir.join("__MACOSX")).expect("macosx");
        fs::write(chapter_dir.join("__MACOSX").join("._001.png"), b"junk").expect("macosx file");

        let total = chapter_size_bytes(&chapter_dir, "folder");
        assert_eq!(total, 1024 + 2048);
    }

    #[test]
    fn chapter_size_bytes_uses_archive_file_size() {
        let temp = tempfile::tempdir().expect("tempdir");
        let archive = temp.path().join("comic.cbz");
        fs::write(&archive, vec![0u8; 4096]).expect("cbz");
        let total = chapter_size_bytes(&archive, "cbz");
        assert_eq!(total, 4096);
    }
}
