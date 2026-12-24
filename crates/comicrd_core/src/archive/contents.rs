//! What kinds of files a chapter holds. Asked for when it has no page, so
//! that the reader can say what is in there instead.

use std::collections::BTreeMap;
use std::path::Path;

use unrar::Archive;
use walkdir::WalkDir;

use crate::archive::comic_info::is_comic_info_name;
use crate::archive::folder::{FOLDER_DEPTH, LOOSE_PAGES, ignored_fs_entry};
use crate::archive::sevenz::open_sevenz;
use crate::archive::tar::{open_tar, tar_entry_name};
use crate::archive::zip::open_zip;
use crate::archive::{is_rar_archive, is_sevenz_archive, is_tar_archive};
use crate::db::normalize_slashes;
use crate::model::FileKind;

/// The files of a chapter by kind, the most frequent first. Leaves out what
/// is never meant to be a page: hidden and system files, and ComicInfo.xml.
pub(crate) fn file_kinds(path: &Path, source_type: &str) -> Result<Vec<FileKind>, String> {
    let names = match source_type {
        "folder" => folder_file_names(path, FOLDER_DEPTH),
        LOOSE_PAGES => folder_file_names(path, 1),
        _ => archive_file_names(path)?,
    };
    let mut kinds = BTreeMap::<String, usize>::new();
    for name in names {
        let file = Path::new(&name);
        if ignored_fs_entry(file) || is_comic_info_name(&name) {
            continue;
        }
        let extension = file.extension().unwrap_or_default().to_string_lossy();
        *kinds.entry(extension.to_ascii_lowercase()).or_default() += 1;
    }
    let mut kinds: Vec<FileKind> = kinds
        .into_iter()
        .map(|(extension, files)| FileKind { extension, files })
        .collect();
    kinds.sort_by_key(|kind| std::cmp::Reverse(kind.files));
    Ok(kinds)
}

fn folder_file_names(path: &Path, depth: usize) -> Vec<String> {
    WalkDir::new(path)
        .min_depth(1)
        .max_depth(depth)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .map(|entry| {
            let inside = entry.path().strip_prefix(path).unwrap_or(entry.path());
            inside.to_string_lossy().into_owned()
        })
        .collect()
}

/// The names of all files in an archive, in its own order.
fn archive_file_names(path: &Path) -> Result<Vec<String>, String> {
    if is_rar_archive(path) {
        let listing = Archive::new(path)
            .open_for_listing()
            .map_err(|e| format!("invalid rar/cbr: {e}"))?;
        return Ok(listing
            .filter_map(Result::ok)
            .filter(|entry| entry.is_file())
            .map(|entry| normalize_slashes(entry.filename.to_string_lossy().as_ref()))
            .collect());
    }
    if is_sevenz_archive(path) {
        let reader = open_sevenz(path)?;
        let files = reader.archive().files.iter();
        return Ok(files
            .filter(|entry| !entry.is_directory())
            .map(|entry| normalize_slashes(entry.name()))
            .collect());
    }
    if is_tar_archive(path) {
        let mut archive = open_tar(path)?;
        let entries = archive
            .entries_with_seek()
            .map_err(|e| format!("invalid tar/cbt: {e}"))?;
        return Ok(entries
            .filter_map(Result::ok)
            .filter_map(|entry| tar_entry_name(&entry))
            .collect());
    }
    let archive = open_zip(path)?;
    let names = archive.file_names().filter_map(Result::ok);
    Ok(names
        .filter(|name| !name.ends_with('/'))
        .map(|name| name.into_owned())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write as _;

    const FILES: [&str; 8] = [
        "01.bin",
        "02.BIN",
        "sub/03.bin",
        "notes.txt",
        "04",
        "ComicInfo.xml",
        ".hidden.bin",
        "__MACOSX/._01.bin",
    ];

    fn expected() -> Vec<FileKind> {
        [("bin", 3), ("", 1), ("txt", 1)]
            .map(|(extension, files)| FileKind {
                extension: extension.to_string(),
                files,
            })
            .to_vec()
    }

    #[test]
    fn the_files_of_a_folder_are_counted_by_kind() {
        let temp = tempfile::tempdir().expect("tempdir");
        for name in FILES {
            let file = temp.path().join(name);
            fs::create_dir_all(file.parent().expect("parent")).expect("folder");
            fs::write(file, b"x").expect("file");
        }
        assert_eq!(file_kinds(temp.path(), "folder"), Ok(expected()));
        // What lies loose in a comic's folder has nothing to do with the
        // folders beside it.
        let loose = file_kinds(temp.path(), LOOSE_PAGES).expect("kinds");
        assert_eq!((loose[0].extension.as_str(), loose[0].files), ("bin", 2));
    }

    #[test]
    fn the_files_of_every_archive_are_counted_by_kind() {
        let temp = tempfile::tempdir().expect("tempdir");

        let cbz = temp.path().join("chapter.cbz");
        let mut zip = zip::ZipWriter::new(fs::File::create(&cbz).expect("create zip"));
        let options = zip::write::SimpleFileOptions::default();
        zip.add_directory("sub/", options).expect("folder entry");
        for name in FILES {
            zip.start_file(name, options).expect("zip entry");
            zip.write_all(b"x").expect("zip data");
        }
        zip.finish().expect("finish zip");

        let cb7 = temp.path().join("chapter.cb7");
        let mut sevenz = sevenz_rust2::ArchiveWriter::create(&cb7).expect("create 7z");
        for name in FILES {
            let entry = sevenz_rust2::ArchiveEntry::new_file(name);
            sevenz
                .push_archive_entry(entry, Some(std::io::Cursor::new(b"x".to_vec())))
                .expect("7z entry");
        }
        sevenz.finish().expect("finish 7z");

        let cbt = temp.path().join("chapter.cbt");
        let mut tar = tar::Builder::new(fs::File::create(&cbt).expect("create tar"));
        for name in FILES {
            let mut header = tar::Header::new_gnu();
            header.set_size(1);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, name, b"x".as_slice())
                .expect("tar entry");
        }
        tar.finish().expect("finish tar");

        for (path, source_type) in [(cbz, "cbz"), (cb7, "cb7"), (cbt, "cbt")] {
            assert_eq!(
                file_kinds(&path, source_type),
                Ok(expected()),
                "{source_type}"
            );
        }
    }

    #[test]
    fn an_archive_that_cannot_be_opened_is_an_error() {
        let temp = tempfile::tempdir().expect("tempdir");
        let broken = temp.path().join("broken.cbz");
        fs::write(&broken, b"not a zip").expect("file");
        assert!(file_kinds(&broken, "cbz").is_err());
    }
}
