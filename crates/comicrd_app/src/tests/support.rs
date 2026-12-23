//! A library in a temporary folder and the services on top of it.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use comicrd_core::{ComicRdCore, OpenChapterPayload, RawChapter};
use gpui_kit::TestAppContext;
use image::{Rgb, RgbImage};
use tempfile::TempDir;

use crate::services::Services;

/// A comic library on disk, gone when dropped.
pub struct Library {
    temp: TempDir,
}

impl Library {
    pub fn new() -> Self {
        let library = Self {
            temp: tempfile::tempdir().expect("a temporary folder"),
        };
        fs::create_dir_all(library.folder()).expect("the library folder");
        library
    }

    pub fn folder(&self) -> PathBuf {
        self.temp.path().join("library")
    }

    /// Adds a comic whose chapters are folders of small pages:
    /// `[("Chapter 1", 3), ...]`. Returns its path as the app names it.
    pub fn comic(&self, title: &str, chapters: &[(&str, u32)]) -> String {
        self.comic_of(title, chapters, (8, 12))
    }

    /// The same with pages of a given pixel size.
    pub fn comic_of(&self, title: &str, chapters: &[(&str, u32)], size: (u32, u32)) -> String {
        let comic = self.folder().join(title);
        for (chapter, pages) in chapters {
            let folder = comic.join(chapter);
            fs::create_dir_all(&folder).expect("a chapter folder");
            for page in 1..=*pages {
                RgbImage::from_pixel(size.0, size.1, Rgb([page as u8, 80, 160]))
                    .save(folder.join(format!("{page:03}.png")))
                    .expect("a page");
            }
        }
        text(&comic)
    }

    /// Opens the core on a database of its own, with this library selected.
    pub fn core(&self) -> Arc<ComicRdCore> {
        let core = ComicRdCore::open(self.temp.path().join("data")).expect("the core");
        let folder = serde_json::json!(text(&self.folder())).to_string();
        core.set_setting("library_source_input", &folder)
            .expect("the library setting");
        Arc::new(core)
    }

    /// The core with the services set up around it.
    pub fn open(&self, cx: &mut TestAppContext) -> Arc<ComicRdCore> {
        let core = self.core();
        start(&core, cx);
        core
    }
}

/// Sets the services up around `core`.
pub fn start(core: &Arc<ComicRdCore>, cx: &mut TestAppContext) {
    cx.update(|cx| Services::init(Arc::clone(core), cx));
    cx.run_until_parked();
}

pub fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Lets `ms` pass and everything that hangs on it happen.
pub fn wait(ms: u64, cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

/// The id the reader opens a chapter by.
pub fn chapter_id(core: &ComicRdCore, comic: &str, chapter: &str) -> i64 {
    core.open_chapter_for_reading(OpenChapterPayload {
        comic_source_path: comic.to_string(),
        chapter_source_path: text(&Path::new(comic).join(chapter)),
    })
    .expect("a chapter id")
}

/// What is stored about a chapter.
pub fn stored(core: &ComicRdCore, comic: &str, title: &str) -> RawChapter {
    core.list_comic_chapters_raw(comic)
        .expect("the chapters")
        .into_iter()
        .find(|chapter| chapter.title == title)
        .expect("the chapter")
}
