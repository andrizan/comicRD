//! Chapters that are folders of images.

use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::archive::is_image;
use crate::archive::natural_sort::natural_compare;

pub(crate) fn ignored_fs_entry(path: &Path) -> bool {
    path.components().any(|component| {
        let Some(name) = component.as_os_str().to_str() else {
            return false;
        };
        name.starts_with('.')
            || name.eq_ignore_ascii_case("__MACOSX")
            || name.eq_ignore_ascii_case("thumbs.db")
            || name.eq_ignore_ascii_case("desktop.ini")
    })
}

fn image_entries_in_dir_with_depth(path: &Path, max_depth: usize) -> Vec<PathBuf> {
    let mut entries = WalkDir::new(path)
        .min_depth(1)
        .max_depth(max_depth)
        .into_iter()
        .filter_map(|e| e.ok())
        .map(|e| e.into_path())
        .filter(|p| {
            let relative = p.strip_prefix(path).unwrap_or(p);
            p.is_file() && !ignored_fs_entry(relative) && is_image(p)
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| {
        let a_name = a.to_string_lossy();
        let b_name = b.to_string_lossy();
        natural_compare(&a_name, &b_name)
    });
    entries
}

/// The type of the chapter that the images lying loose in a comic's folder
/// make. The folders beside them are chapters of their own.
///
/// 2.x gave it the type "folder" and with it the pages of those chapters too.
/// A row that still says so is read that way, since its progress counts those
/// pages, until `settle_loose_pages` sorts it out.
pub(crate) const LOOSE_PAGES: &str = "images";

/// The pages of a chapter that is a folder or, with [`LOOSE_PAGES`], lies
/// loose in one.
pub(crate) fn chapter_images(path: &Path, source_type: &str) -> Vec<PathBuf> {
    if source_type == LOOSE_PAGES {
        image_entries_in_dir_shallow(path)
    } else {
        image_entries_in_dir(path)
    }
}

/// How deep a folder chapter may nest its pages.
pub(crate) const FOLDER_DEPTH: usize = 3;

pub(crate) fn image_entries_in_dir(path: &Path) -> Vec<PathBuf> {
    image_entries_in_dir_with_depth(path, FOLDER_DEPTH)
}

pub(crate) fn image_entries_in_dir_shallow(path: &Path) -> Vec<PathBuf> {
    image_entries_in_dir_with_depth(path, 1)
}

/// Words that tell a picture beside the chapters is the cover of the comic.
const COVER_NAMES: [&str; 5] = ["cover", "folder", "poster", "thumb", "thumbnail"];

/// Whether an image is named like a cover: `cover.jpg`, `Cover_2.png`,
/// `Vol. 1 cover.jpg`, but not `discover.jpg`.
pub(crate) fn is_cover(path: &Path) -> bool {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    name.split(|letter: char| !letter.is_alphabetic())
        .any(|word| COVER_NAMES.iter().any(|it| word.eq_ignore_ascii_case(it)))
}

/// Whether `image_entries_in_dir(path)` would be non-empty, without building
/// it: no sorting, no per-file `stat` (the file type comes with the
/// directory read) and it stops at the first image. Chapter discovery asks
/// this for every folder of a comic.
pub(crate) fn dir_has_images(path: &Path) -> bool {
    WalkDir::new(path)
        .min_depth(1)
        .max_depth(FOLDER_DEPTH)
        .into_iter()
        .filter_map(|e| e.ok())
        .any(|entry| {
            let candidate = entry.path();
            let relative = candidate.strip_prefix(path).unwrap_or(candidate);
            // Symlinked files keep counting, as `Path::is_file` follows them.
            (entry.file_type().is_file() || (entry.path_is_symlink() && candidate.is_file()))
                && !ignored_fs_entry(relative)
                && is_image(candidate)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_cover_is_told_by_a_word_of_its_name() {
        for name in [
            "cover.jpg",
            "Cover_2.png",
            "Vol. 1 COVER.webp",
            "folder.jpg",
            "poster-back.png",
        ] {
            assert!(is_cover(Path::new(name)), "{name}");
        }
        for name in ["001.jpg", "discover.jpg", "covers.jpg", "page.cover", ""] {
            assert!(!is_cover(Path::new(name)), "{name}");
        }
        // The folder it lies in has no say.
        assert!(!is_cover(&Path::new("cover").join("001.jpg")));
    }

    #[test]
    fn dir_has_images_matches_the_image_listing_rules() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = temp.path();

        let empty = root.join("empty");
        fs::create_dir_all(&empty).expect("empty");
        let junk = root.join("junk");
        fs::create_dir_all(junk.join("__MACOSX")).expect("macosx");
        fs::write(junk.join("notes.txt"), b"x").expect("notes");
        fs::write(junk.join("Thumbs.db"), b"x").expect("thumbs");
        fs::write(junk.join(".hidden.png"), b"x").expect("hidden");
        fs::write(junk.join("__MACOSX").join("._001.png"), b"x").expect("macosx file");
        let shallow = root.join("shallow");
        fs::create_dir_all(&shallow).expect("shallow");
        fs::write(shallow.join("001.PNG"), b"x").expect("shallow image");
        let depth3 = root.join("depth3");
        fs::create_dir_all(depth3.join("a").join("b")).expect("depth3");
        fs::write(depth3.join("a").join("b").join("001.jpg"), b"x").expect("depth3 image");
        let depth4 = root.join("depth4");
        fs::create_dir_all(depth4.join("a").join("b").join("c")).expect("depth4");
        fs::write(depth4.join("a").join("b").join("c").join("001.jpg"), b"x")
            .expect("depth4 image");

        for dir in [&empty, &junk, &shallow, &depth3, &depth4] {
            assert_eq!(
                dir_has_images(dir),
                !image_entries_in_dir(dir).is_empty(),
                "{}",
                dir.display()
            );
        }
        assert!(!dir_has_images(&junk));
        assert!(dir_has_images(&shallow));
        assert!(dir_has_images(&depth3));
        assert!(!dir_has_images(&depth4));
    }
}
