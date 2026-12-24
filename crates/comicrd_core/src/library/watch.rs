//! Watches the library folder and reports which comics changed on disk, so
//! the library listing and chapter lists follow new, removed or renamed
//! comics and chapters without a manual refresh.
//!
//! Network shares and some FUSE mounts send no change events; the chapter
//! list's Refresh button stays for them.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::ComicRdCore;
use crate::library::library_entries;
use crate::settings::get_library_source_setting;

/// What changed under the library folder since the last report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryChange {
    /// Top-level entries (the comics themselves) appeared, vanished or were
    /// renamed.
    pub listing_changed: bool,
    /// Comics with any change inside or to them, as `<library>/<entry>`
    /// paths (the form the listing uses), sorted.
    pub comic_paths: Vec<String>,
}

/// Receives every [`LibraryChange`] on the watcher's own thread.
pub type LibraryChangeCallback = Arc<dyn Fn(LibraryChange) + Send + Sync>;

/// A burst of events (a download, a copy) is reported once it has been
/// quiet this long...
const SETTLE: Duration = Duration::from_millis(800);

/// ...or after this long, so a long copy still shows up as it goes.
const MAX_BATCH: Duration = Duration::from_secs(3);

/// A running watch; dropping it stops the watch and its thread.
pub(crate) struct LibraryWatch {
    _watcher: RecommendedWatcher,
}

/// Who hears about library changes, and the watch reporting them; the watch
/// is started again whenever the library folder changes.
#[derive(Default)]
pub(crate) struct WatchState {
    on_change: Option<LibraryChangeCallback>,
    watch: Option<LibraryWatch>,
    /// How many watches were asked for. One that took long to start must not
    /// replace a later one.
    asked: u64,
}

/// A watch that is still to be started, which takes as long as walking the
/// whole library on Linux.
struct WatchStart {
    number: u64,
    root: PathBuf,
    /// What the folder held when the watch was asked for.
    entries: Vec<PathBuf>,
    on_change: LibraryChangeCallback,
    state: Arc<Mutex<WatchState>>,
}

impl ComicRdCore {
    /// Reports changes under the library folder to `on_change` (on a
    /// background thread) until the core is dropped, following the folder
    /// when the setting changes. Caches the changes affect are cleared
    /// before `on_change` runs.
    ///
    /// Returns once the watch is up; see [`WatchStart`] for how long that
    /// takes.
    pub fn watch_library(&self, on_change: LibraryChangeCallback) -> Result<(), String> {
        self.library_watch
            .lock()
            .map_err(|_| "watch lock poisoned".to_string())?
            .on_change = Some(on_change);
        self.next_watch()?.map_or(Ok(()), WatchStart::run)
    }

    /// Moves the watch to the library folder now in the settings, without
    /// waiting for it: whoever changed the folder has a list to show and
    /// progress to save meanwhile.
    pub(crate) fn restart_library_watch(&self) -> Result<(), String> {
        let Some(start) = self.next_watch()? else {
            return Ok(());
        };
        thread::Builder::new()
            .name("library-watch-start".to_string())
            // A folder that cannot be watched is not an error: Refresh works.
            .spawn(move || start.run().ok())
            .map(drop)
            .map_err(|e| format!("failed starting library watcher thread: {e}"))
    }

    /// Stops the watch there is and prepares the next one, if anyone listens
    /// and there is a folder.
    fn next_watch(&self) -> Result<Option<WatchStart>, String> {
        // Held while the folder is read, so that the last one to ask is also
        // the one with the latest folder.
        let mut state = self
            .library_watch
            .lock()
            .map_err(|_| "watch lock poisoned".to_string())?;
        state.watch = None;
        state.asked += 1;
        let Some(report) = state.on_change.clone() else {
            return Ok(None);
        };
        let root = {
            let conn = self.db()?;
            get_library_source_setting(&conn).unwrap_or_default()
        };
        if root.is_empty() || !Path::new(&root).is_dir() {
            return Ok(None);
        }
        let root = PathBuf::from(root);
        let library_list_cache = Arc::clone(&self.library_list_cache);
        let chapter_discovery_cache = Arc::clone(&self.chapter_discovery_cache);
        Ok(Some(WatchStart {
            number: state.asked,
            entries: library_entries(&root),
            root,
            on_change: Arc::new(move |change| {
                if let Ok(mut cache) = library_list_cache.lock() {
                    *cache = None;
                }
                if let Ok(mut cache) = chapter_discovery_cache.lock() {
                    for comic in &change.comic_paths {
                        cache.remove(comic);
                    }
                }
                report(change);
            }),
            state: Arc::clone(&self.library_watch),
        }))
    }
}

impl WatchStart {
    fn run(self) -> Result<(), String> {
        let on_change = Arc::clone(&self.on_change);
        let watch = start_library_watch(&self.root, move |change| on_change(change))?;
        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "watch lock poisoned".to_string())?;
            if state.asked != self.number {
                // The folder changed again while this one was starting.
                return Ok(());
            }
            state.watch = Some(watch);
        }
        // What came or went before the watch was up sent no event.
        let now = library_entries(&self.root);
        let missed = summarize_changes(
            std::slice::from_ref(&self.root),
            only_in(&self.entries, &now).chain(only_in(&now, &self.entries)),
        );
        if missed.listing_changed {
            (self.on_change)(missed);
        }
        Ok(())
    }
}

/// What is in `these` and not in `those`, both sorted.
fn only_in(these: &[PathBuf], those: &[PathBuf]) -> impl Iterator<Item = PathBuf> {
    these
        .iter()
        .filter(|path| those.binary_search(path).is_err())
        .cloned()
}

/// Starts watching `root` recursively. `on_change` runs on a background
/// thread for every settled batch of changes.
pub(crate) fn start_library_watch(
    root: &Path,
    on_change: impl Fn(LibraryChange) + Send + 'static,
) -> Result<LibraryWatch, String> {
    let (sender, events) = channel::<notify::Result<notify::Event>>();
    let mut watcher = notify::recommended_watcher(sender)
        .map_err(|e| format!("failed creating library watcher: {e}"))?;
    watcher
        .watch(root, RecursiveMode::Recursive)
        .map_err(|e| format!("failed watching library: {e}"))?;
    // Events may name the folder through its real path (macOS resolves
    // symlinks); reported comics always use the configured `root`.
    let roots = {
        let mut roots = vec![root.to_path_buf()];
        if let Ok(real) = root.canonicalize()
            && real != root
        {
            roots.push(real);
        }
        roots
    };
    thread::Builder::new()
        .name("library-watch".to_string())
        .spawn(move || {
            // Ends when the watcher, and with it the sender, is dropped.
            while let Ok(first) = events.recv() {
                let mut paths = Vec::new();
                collect_paths(&mut paths, first);
                let started = Instant::now();
                loop {
                    let left = MAX_BATCH.saturating_sub(started.elapsed());
                    if left.is_zero() {
                        break;
                    }
                    match events.recv_timeout(SETTLE.min(left)) {
                        Ok(event) => collect_paths(&mut paths, event),
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                let change = summarize_changes(&roots, paths);
                if change.listing_changed || !change.comic_paths.is_empty() {
                    on_change(change);
                }
            }
        })
        .map_err(|e| format!("failed starting library watcher thread: {e}"))?;
    Ok(LibraryWatch { _watcher: watcher })
}

fn collect_paths(paths: &mut Vec<PathBuf>, event: notify::Result<notify::Event>) {
    let Ok(event) = event else {
        return;
    };
    // Reading a page is not a change.
    if matches!(event.kind, EventKind::Access(_)) {
        return;
    }
    paths.extend(event.paths);
}

/// Groups changed paths by comic: the first component under the library
/// folder. A change one level down (an entry of the library itself) also
/// changes the listing. Hidden entries (dotfiles) are ignored, as the
/// listing ignores them.
pub(crate) fn summarize_changes(
    roots: &[PathBuf],
    paths: impl IntoIterator<Item = PathBuf>,
) -> LibraryChange {
    let Some(root) = roots.first() else {
        return LibraryChange::default();
    };
    let mut listing_changed = false;
    let mut comics = BTreeSet::new();
    for path in paths {
        let Some(relative) = roots.iter().find_map(|root| path.strip_prefix(root).ok()) else {
            continue;
        };
        let mut names = relative
            .components()
            .filter_map(|component| match component {
                Component::Normal(name) => Some(name),
                _ => None,
            });
        let Some(entry) = names.next() else {
            continue; // the library folder itself
        };
        if entry.to_string_lossy().starts_with('.') {
            continue;
        }
        if names.next().is_none() {
            listing_changed = true;
        }
        comics.insert(root.join(entry).to_string_lossy().to_string());
    }
    LibraryChange {
        listing_changed,
        comic_paths: comics.into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc::Receiver;

    use super::*;

    /// A core whose library is `folder`, and what its watch reports. The watch
    /// itself is left to the test.
    fn core_of(data: &Path, folder: &Path) -> (ComicRdCore, Receiver<LibraryChange>) {
        let core = ComicRdCore::open(data).expect("open core");
        point_at(&core, folder);
        let (sender, changes) = channel();
        core.library_watch.lock().unwrap().on_change = Some(Arc::new(move |change| {
            let _ = sender.send(change);
        }));
        (core, changes)
    }

    fn point_at(core: &ComicRdCore, folder: &Path) {
        let folder = serde_json::to_string(folder).expect("a path");
        core.set_setting("library_source_input", &folder)
            .expect("set library source");
    }

    #[test]
    fn what_changed_while_the_watch_was_starting_is_reported() {
        let temp = tempfile::tempdir().expect("tempdir");
        let library = temp.path().join("library");
        fs::create_dir_all(library.join("Gone")).expect("a comic");
        let (core, changes) = core_of(&temp.path().join("data"), &library);

        let start = core.next_watch().expect("a watch").expect("a folder");
        fs::remove_dir(library.join("Gone")).expect("remove");
        fs::create_dir(library.join("New")).expect("a comic");
        start.run().expect("the watch starts");
        let path = |name: &str| library.join(name).to_string_lossy().to_string();
        assert_eq!(
            changes.try_recv(),
            Ok(LibraryChange {
                listing_changed: true,
                comic_paths: vec![path("Gone"), path("New")],
            })
        );

        // Nothing changed: nothing to say.
        let start = core.next_watch().expect("a watch").expect("a folder");
        start.run().expect("the watch starts");
        assert!(changes.try_recv().is_err());
    }

    #[test]
    fn a_watch_that_started_late_does_not_replace_the_one_after_it() {
        let temp = tempfile::tempdir().expect("tempdir");
        let (first, second) = (temp.path().join("first"), temp.path().join("second"));
        fs::create_dir_all(&first).expect("first library");
        fs::create_dir_all(&second).expect("second library");
        let (core, changes) = core_of(&temp.path().join("data"), &first);

        let late = core.next_watch().expect("a watch").expect("a folder");
        point_at(&core, &second);
        fs::create_dir(first.join("Unseen")).expect("a comic");
        late.run().expect("the watch starts");
        fs::create_dir(second.join("Seen")).expect("a comic");
        let change = changes
            .recv_timeout(Duration::from_secs(10))
            .expect("a change");
        assert_eq!(
            change.comic_paths,
            vec![second.join("Seen").to_string_lossy().to_string()]
        );
    }

    #[test]
    fn summarize_groups_paths_by_comic_and_flags_listing_changes() {
        let root = PathBuf::from("/library");
        let change = summarize_changes(
            std::slice::from_ref(&root),
            [
                root.join("Comic B").join("Chapter 2").join("001.png"),
                root.join("Comic A").join("Chapter 9"),
                root.join("Comic B").join("Chapter 3.cbz"),
                PathBuf::from("/elsewhere/Comic C"),
                root.join(".hidden"),
                root.clone(),
            ],
        );
        assert!(!change.listing_changed);
        assert_eq!(
            change.comic_paths,
            vec![
                root.join("Comic A").to_string_lossy().to_string(),
                root.join("Comic B").to_string_lossy().to_string(),
            ]
        );

        let added = summarize_changes(std::slice::from_ref(&root), [root.join("Comic New.cbz")]);
        assert!(added.listing_changed);
        assert_eq!(
            added.comic_paths,
            vec![root.join("Comic New.cbz").to_string_lossy().to_string()]
        );
    }

    #[test]
    fn summarize_maps_the_real_path_back_to_the_configured_one() {
        let configured = PathBuf::from("/home/me/Comics");
        let real = PathBuf::from("/mnt/disk/Comics");
        let change = summarize_changes(
            &[configured.clone(), real.clone()],
            [real.join("Comic A").join("Chapter 1")],
        );
        assert_eq!(
            change.comic_paths,
            vec![configured.join("Comic A").to_string_lossy().to_string()]
        );
    }
}
