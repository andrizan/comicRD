//! What the features share: the core behind [`Backend`], settings, events.
//!
//! [`Services`] is a GPUI global; [`ServicesExt`] reaches it from any `App`.

pub mod animation;
pub mod backend;
pub mod covers;
pub mod events;
pub mod lanes;
pub mod query;
pub mod session;
pub mod tiles;
pub mod update;
pub mod watch;

use std::{path::PathBuf, sync::Arc, time::Duration};

use comicrd_core::ComicRdCore;
use gpui_kit::{App, AppContext as _, Entity, Global, PathPromptOptions, Task};

use crate::{
    i18n::Strings,
    nav::Navigator,
    prefs::{Prefs, PrefsStore},
};
use backend::Backend;
use covers::Covers;
use events::EventBus;
use lanes::Reply;
use session::Session;
use update::Updates;
use watch::Scan;

/// The core's data types, for the features. Only this module names the crate
/// they come from.
#[allow(unused_imports)] // the screens that use the last ones are on their way
pub mod model {
    pub use comicrd_core::{
        ChapterContext, ComicMeta, Favorite, FileKind, LibraryScanStatus, LibrarySourceStatus,
        OptimizeDatabaseResult, PAGE_FORMATS, PageBookmark, PageInfo, RawChapter, RawComic,
        ReadingHistoryEntry, ReadingProgress, SaveProgressPayload, SortBy, SortDir, resume_chapter,
    };

    pub use super::backend::{ChapterProblem, LoadedChapter};
}

/// How long closing the app may wait for queued writes.
const CLOSE_LIMIT: Duration = Duration::from_secs(2);

pub struct Services {
    pub backend: Backend,
    pub events: EventBus,
    pub prefs: Entity<PrefsStore>,
    pub session: Entity<Session>,
    pub scan: Entity<Scan>,
    pub covers: Entity<Covers>,
    pub updates: Entity<Updates>,
    pub nav: Entity<Navigator>,
}

impl Global for Services {}

impl Services {
    /// Sets the services up around an opened core.
    pub fn init(core: Arc<ComicRdCore>, cx: &mut App) {
        let events = EventBus::new(cx);
        let prefs = Backend::stored_prefs(&core);
        let covers = Covers::new(Arc::clone(&core), &events, cx);
        let backend = Backend::new(core, events.clone(), cx);
        let services = Self {
            prefs: cx.new(|_| PrefsStore::new(prefs, backend.clone())),
            session: cx.new(|_| Session::default()),
            scan: Scan::new(backend.clone(), events.clone(), cx),
            covers,
            updates: Updates::new(events.clone(), cx),
            nav: cx.new(|_| Navigator::default()),
            backend,
            events,
        };
        cx.set_global(services);
    }

    /// Watches the library folder from now on.
    pub fn follow_library(cx: &mut App) {
        let services = cx.global::<Self>();
        let (backend, events) = (services.backend.clone(), services.events.clone());
        watch::follow_library(&backend, &events, cx);
    }

    /// Lets queued writes land. Called when the window closes; harmless twice.
    pub fn close(cx: &App) {
        if let Some(services) = cx.try_global::<Self>() {
            services.backend.close(CLOSE_LIMIT, cx);
        }
    }
}

/// Shortcuts to the services.
pub trait ServicesExt {
    fn services(&self) -> &Services;

    fn backend(&self) -> Backend {
        self.services().backend.clone()
    }

    fn prefs(&self) -> &Prefs;

    /// The texts in the language the user chose.
    fn strings(&self) -> &'static Strings {
        self.prefs().locale.strings()
    }

    /// Changes settings; what changed is stored and announced.
    fn update_prefs(&mut self, change: impl FnOnce(&mut Prefs));

    /// Makes `folder` the library (empty: no library).
    fn set_library_folder(&mut self, folder: String) -> Reply<()>;

    /// Replaces the database with the backup in `file`.
    fn import_backup(&mut self, file: PathBuf) -> Task<Result<(), String>>;
}

impl ServicesExt for App {
    fn services(&self) -> &Services {
        self.global::<Services>()
    }

    fn prefs(&self) -> &Prefs {
        self.services().prefs.read(self).get()
    }

    fn update_prefs(&mut self, change: impl FnOnce(&mut Prefs)) {
        let prefs = self.services().prefs.clone();
        prefs.update(self, |store, cx| store.update(change, cx));
    }

    fn set_library_folder(&mut self, folder: String) -> Reply<()> {
        let folder = folder.trim().to_string();
        let (prefs, backend) = (self.services().prefs.clone(), self.backend());
        prefs.update(self, |store, cx| {
            let prefs = Prefs {
                library_folder: folder.clone(),
                ..store.get().clone()
            };
            store.replace(prefs, cx);
        });
        backend.set_library_folder(folder, self)
    }

    fn import_backup(&mut self, file: PathBuf) -> Task<Result<(), String>> {
        let services = self.services();
        let (prefs, events) = (services.prefs.clone(), services.events.clone());
        let restored = self.backend().import_backup(file, self);
        self.spawn(async move |cx| {
            let restored = restored.await?;
            cx.update(|cx| {
                prefs.update(cx, |store, cx| store.replace(restored, cx));
                for event in backend::everything_changed() {
                    events.emit(event, cx);
                }
            });
            Ok(())
        })
    }
}

/// Lets the user choose a folder and makes it the library. The listing is
/// there at once; the scan that follows fills in counts, sizes and genres.
pub fn pick_library_folder(cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(cx.strings().pick_comic_folder.into()),
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = chosen.await else {
            return;
        };
        let Some(folder) = paths.first() else { return };
        let folder = folder.to_string_lossy().into_owned();
        let stored = cx.update(|cx| cx.set_library_folder(folder));
        if stored.await.is_ok() {
            cx.update(|cx| {
                let scan = cx.services().scan.clone();
                scan.update(cx, |scan, cx| scan.start(cx));
            });
        }
    })
    .detach();
}
