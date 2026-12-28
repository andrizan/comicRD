//! The one door to `comicrd_core`.
//!
//! Every method picks the right lane (see `lanes`) and answers with a task.
//! Methods that change something tell the [`EventBus`] once the change has
//! landed, so no caller can forget which data that makes stale.

use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc, time::Duration};

use comicrd_core::{
    ChapterContext, ComicMeta, ComicRdCore, Favorite, FileKind, LibraryScanStatus,
    LibrarySourceStatus, OpenChapterPayload, OptimizeDatabaseResult, PageBookmark, PageInfo,
    RawChapter, RawComic, ReadingHistoryEntry, ReadingProgress, SavePageBookmarkPayload,
    SaveProgressPayload, SortBy, SortDir,
};
use futures::channel::oneshot;
use gpui_kit::{App, Task};

use super::{
    events::{AppEvent, EventBus},
    lanes::{Reply, WriteLane, read},
};
use crate::{
    platform::trash::move_to_trash,
    prefs::{PrefKey, Prefs},
};

/// Everything the reader needs to know about a chapter before it shows it.
#[derive(Clone, Debug)]
pub struct LoadedChapter {
    pub context: ChapterContext,
    pub pages: Vec<PageInfo>,
    pub progress: Option<ReadingProgress>,
    /// Why there are no pages.
    pub problem: Option<ChapterProblem>,
}

/// Why a chapter cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChapterProblem {
    /// Nothing in it is a page. These are the kinds of files it holds.
    NoPages(Vec<FileKind>),
    /// Its pages could not be listed.
    Failed(String),
}

#[derive(Clone)]
pub struct Backend {
    core: Arc<ComicRdCore>,
    /// `None` once the app is closing.
    writes: Rc<RefCell<Option<WriteLane>>>,
    events: EventBus,
}

impl Backend {
    pub fn new(core: Arc<ComicRdCore>, events: EventBus, cx: &App) -> Self {
        Self {
            core,
            writes: Rc::new(RefCell::new(Some(WriteLane::new(cx.background_executor())))),
            events,
        }
    }

    /// The core itself, for the services that decode or watch.
    pub(super) fn core(&self) -> &Arc<ComicRdCore> {
        &self.core
    }

    // --- lanes ---------------------------------------------------------

    fn read<T: Send + 'static>(
        &self,
        cx: &App,
        work: impl FnOnce(&Arc<ComicRdCore>) -> Result<T, String> + Send + 'static,
    ) -> Reply<T> {
        let core = Arc::clone(&self.core);
        read(cx.background_executor(), move || work(&core))
    }

    /// Queues a write.
    fn write<T: Send + 'static>(
        &self,
        cx: &App,
        work: impl FnOnce(&ComicRdCore) -> Result<T, String> + Send + 'static,
    ) -> Reply<T> {
        let core = Arc::clone(&self.core);
        match &*self.writes.borrow() {
            Some(lane) => lane.write(cx.background_executor(), move || work(&core)),
            None => Task::ready(Err("the app is closing".to_string())),
        }
    }

    /// Queues a write; `events` says what it made stale. They are sent once it
    /// has landed, whether or not anyone waits for the answer.
    fn change<T: Send + 'static>(
        &self,
        cx: &mut App,
        events: Vec<AppEvent>,
        work: impl FnOnce(&ComicRdCore) -> Result<T, String> + Send + 'static,
    ) -> Reply<T> {
        let landed = self.write(cx, work);
        let bus = self.events.clone();
        let (answer, answered) = oneshot::channel();
        cx.spawn(async move |cx| {
            let result = landed.await;
            match &result {
                Ok(_) => cx.update(|cx| {
                    for event in events {
                        bus.emit(event, cx);
                    }
                }),
                Err(error) => log::warn!("a change was not saved: {error}"),
            }
            let _ = answer.send(result);
        })
        .detach();
        cx.background_executor().spawn(async move {
            answered
                .await
                .unwrap_or_else(|_| Err("the app is closing".to_string()))
        })
    }

    /// Lets queued writes land, then tells the core the app is closing.
    /// Nothing is written after this.
    pub fn close(&self, limit: Duration, cx: &App) {
        if let Some(lane) = self.writes.borrow_mut().take()
            && !lane.close(limit, cx)
        {
            log::warn!("closing before every change was saved");
        }
        self.core.shutdown();
    }

    // --- library -------------------------------------------------------

    pub fn library_status(&self, cx: &App) -> Reply<LibrarySourceStatus> {
        self.read(cx, |core| core.check_library_source())
    }

    pub fn library_comics(&self, by: SortBy, dir: SortDir, cx: &App) -> Reply<Vec<RawComic>> {
        self.read(cx, move |core| core.list_library_comics_raw(by, dir))
    }

    /// The listing of the last time, if there is one: shown until the disk has
    /// answered.
    pub fn last_library_comics(
        &self,
        by: SortBy,
        dir: SortDir,
        cx: &App,
    ) -> Reply<Option<Vec<RawComic>>> {
        self.read(cx, move |core| core.last_library_comics(by, dir))
    }

    /// Makes `folder` the library. An empty one only forgets the current.
    /// Go through `ServicesExt::set_library_folder`, which also updates the
    /// settings in use.
    pub(super) fn set_library_folder(&self, folder: String, cx: &mut App) -> Reply<()> {
        let value = PrefKey::LibraryFolder.encode(&Prefs {
            library_folder: folder.clone(),
            ..Prefs::default()
        });
        self.change(cx, library_replaced(), move |core| {
            core.set_setting(PrefKey::LibraryFolder.name(), &value)?;
            if !folder.is_empty() {
                core.add_library(&folder)?;
            }
            Ok(())
        })
    }

    pub fn start_scan(&self, cx: &App) -> Reply<bool> {
        self.read(cx, |core| core.start_scan_libraries())
    }

    pub fn cancel_scan(&self, cx: &App) -> Reply<()> {
        self.read(cx, |core| core.cancel_scan_libraries())
    }

    pub fn scan_status(&self) -> LibraryScanStatus {
        self.core.get_library_scan_status()
    }

    // --- one comic -----------------------------------------------------

    pub fn chapters(&self, comic: String, cx: &App) -> Reply<Vec<RawChapter>> {
        self.read(cx, move |core| core.list_comic_chapters_raw(&comic))
    }

    /// Forgets what was listed before, so the next listing reads the disk.
    pub fn forget_listings(&self) {
        self.core.purge_caches();
    }

    pub fn comic_info(&self, comic: String, cx: &App) -> Reply<Option<ComicMeta>> {
        self.read(cx, move |core| core.get_comic_info(&comic))
    }

    /// Reads ComicInfo.xml files that changed since last time. Answers whether
    /// anything did.
    pub fn refresh_comic_info(&self, comic: String, cx: &App) -> Reply<bool> {
        self.read(cx, move |core| core.refresh_comic_info(&comic))
    }

    pub fn set_chapters_read(
        &self,
        comic: String,
        chapters: Vec<String>,
        is_read: bool,
        cx: &mut App,
    ) -> Reply<()> {
        self.change(cx, progress_of(&comic), move |core| {
            core.set_chapters_read(&comic, &chapters, is_read)
        })
    }

    pub fn reset_progress(&self, comic: String, cx: &mut App) -> Reply<()> {
        self.change(cx, progress_of(&comic), move |core| {
            core.reset_comic_progress(&comic)
        })
    }

    /// Moves a comic to the system's trash and forgets it.
    pub fn delete_comic(&self, comic: String, cx: &mut App) -> Reply<()> {
        self.change(cx, deleted_from(&comic), move |core| {
            core.delete_comic(&comic, move_to_trash)
        })
    }

    /// Moves chapters to the system's trash and forgets them. Answers why, for
    /// each one that stayed.
    pub fn delete_chapters(
        &self,
        comic: String,
        chapters: Vec<String>,
        cx: &mut App,
    ) -> Reply<Vec<String>> {
        self.change(cx, deleted_from(&comic), move |core| {
            core.delete_chapters(&comic, &chapters, move_to_trash)
        })
    }

    pub fn chapter_bookmarks(&self, comic: String, cx: &App) -> Reply<Vec<String>> {
        self.read(cx, move |core| core.list_bookmarks(&comic))
    }

    pub fn set_chapter_bookmark(
        &self,
        comic: String,
        chapter: String,
        on: bool,
        cx: &mut App,
    ) -> Reply<()> {
        self.change(cx, marks_of(&comic), move |core| {
            if on {
                core.add_bookmark(&chapter, &comic).map(drop)
            } else {
                core.remove_bookmark(&chapter)
            }
        })
    }

    // --- favourites and history ----------------------------------------

    pub fn favorites(&self, cx: &App) -> Reply<Vec<Favorite>> {
        self.read(cx, |core| core.list_favorites())
    }

    pub fn set_favorite(&self, comic: String, on: bool, cx: &mut App) -> Reply<()> {
        self.change(cx, marks_of(&comic), move |core| {
            if on {
                core.add_favorite(&comic).map(drop)
            } else {
                core.remove_favorite(&comic)
            }
        })
    }

    pub fn history(&self, cx: &App) -> Reply<Vec<ReadingHistoryEntry>> {
        self.read(cx, |core| core.list_reading_history())
    }

    // --- reading -------------------------------------------------------

    /// The id a chapter is read by. Registers the comic's chapters the first
    /// time one of them is opened.
    pub fn open_chapter(&self, comic: String, chapter: String, cx: &App) -> Reply<i64> {
        self.read(cx, move |core| {
            core.open_chapter_for_reading(OpenChapterPayload {
                comic_source_path: comic,
                chapter_source_path: chapter,
            })
        })
    }

    pub fn load_chapter(&self, id: i64, cx: &App) -> Reply<LoadedChapter> {
        self.read(cx, move |core| {
            let context = core
                .get_chapter_context(id)?
                .ok_or_else(|| "chapter not found".to_string())?;
            let (pages, problem) = match core.get_chapter_pages(id) {
                Ok(pages) if pages.is_empty() => {
                    let kinds = core.chapter_file_kinds(id);
                    let problem =
                        kinds.map_or_else(ChapterProblem::Failed, ChapterProblem::NoPages);
                    (pages, Some(problem))
                }
                Ok(pages) => (pages, None),
                Err(error) => (Vec::new(), Some(ChapterProblem::Failed(error))),
            };
            Ok(LoadedChapter {
                context,
                pages,
                progress: core.get_progress(id)?,
                problem,
            })
        })
    }

    pub fn save_progress(
        &self,
        comic: String,
        progress: SaveProgressPayload,
        cx: &mut App,
    ) -> Reply<()> {
        self.change(cx, progress_of(&comic), move |core| {
            core.save_progress(progress)
        })
    }

    pub fn page_bookmarks(&self, chapter: i64, cx: &App) -> Reply<Vec<PageBookmark>> {
        self.read(cx, move |core| core.list_page_bookmarks(chapter))
    }

    /// Bookmarks a page and, with it, its chapter.
    pub fn add_page_bookmark(
        &self,
        comic: String,
        chapter: i64,
        page: i64,
        cx: &mut App,
    ) -> Reply<i64> {
        self.change(cx, marks_of(&comic), move |core| {
            core.add_page_bookmark(SavePageBookmarkPayload {
                chapter_id: chapter,
                page,
                note: None,
            })
        })
    }

    pub fn remove_page_bookmark(&self, comic: String, bookmark: i64, cx: &mut App) -> Reply<()> {
        self.change(cx, marks_of(&comic), move |core| {
            core.remove_page_bookmark(bookmark)
        })
    }

    // --- settings and data ---------------------------------------------

    /// Every stored setting, read once at startup and after a restore.
    pub fn stored_prefs(core: &ComicRdCore) -> Prefs {
        let mut prefs = Prefs::default();
        match core.list_settings() {
            Ok(entries) => {
                for entry in entries {
                    if let Some(key) = PrefKey::named(&entry.key) {
                        key.decode(&entry.value_json, &mut prefs);
                    }
                }
            }
            Err(error) => log::warn!("reading the settings: {error}"),
        }
        prefs
    }

    pub fn save_pref(&self, key: PrefKey, prefs: &Prefs, cx: &mut App) {
        let value = key.encode(prefs);
        drop(
            self.change(cx, vec![AppEvent::PrefsChanged(key)], move |core| {
                core.set_setting(key.name(), &value)
            }),
        );
    }

    /// Stores something that is not a setting of the user's under a key of its
    /// own.
    pub fn store(&self, key: &'static str, value_json: String, cx: &App) {
        self.write(cx, move |core| core.set_setting(key, &value_json))
            .detach();
    }

    pub fn database_size(&self, cx: &App) -> Reply<i64> {
        self.read(cx, |core| Ok(core.database_size_bytes()))
    }

    pub fn optimize(&self, cx: &mut App) -> Reply<OptimizeDatabaseResult> {
        self.change(cx, everything_changed(), |core| core.optimize_database())
    }

    pub fn export_backup(&self, file: PathBuf, cx: &App) -> Reply<()> {
        self.read(cx, move |core| core.export_database_backup(&file))
    }

    /// Replaces the database with a backup and answers with the settings it
    /// held. Go through `ServicesExt::import_backup`, which puts those to use
    /// before anyone is told that everything changed.
    pub(super) fn import_backup(&self, file: PathBuf, cx: &App) -> Reply<Prefs> {
        self.write(cx, move |core| {
            core.import_database_backup(&file)?;
            Ok(Self::stored_prefs(core))
        })
    }
}

fn progress_of(comic: &str) -> Vec<AppEvent> {
    vec![AppEvent::ProgressChanged {
        comic: Some(comic.to_string()),
    }]
}

fn marks_of(comic: &str) -> Vec<AppEvent> {
    vec![AppEvent::MarksChanged {
        comic: Some(comic.to_string()),
    }]
}

/// The comic, or some of its chapters, went with all that was known of them.
fn deleted_from(comic: &str) -> Vec<AppEvent> {
    let mut events = vec![AppEvent::LibraryChanged {
        listing: true,
        comics: vec![comic.to_string()],
    }];
    events.extend(progress_of(comic));
    events.extend(marks_of(comic));
    events
}

fn library_replaced() -> Vec<AppEvent> {
    vec![
        AppEvent::PrefsChanged(PrefKey::LibraryFolder),
        AppEvent::LibraryChanged {
            listing: true,
            comics: Vec::new(),
        },
        AppEvent::ProgressChanged { comic: None },
        AppEvent::MarksChanged { comic: None },
    ]
}

/// Another database: the library and every setting.
pub(super) fn everything_changed() -> Vec<AppEvent> {
    let mut events = library_replaced();
    events.extend(
        PrefKey::ALL
            .into_iter()
            .filter(|key| *key != PrefKey::LibraryFolder)
            .map(AppEvent::PrefsChanged),
    );
    events
}
