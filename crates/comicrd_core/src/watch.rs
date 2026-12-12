//! Watches the library folder and reports which comics changed on disk, so
//! the library listing and chapter lists follow new, removed or renamed
//! comics and chapters without a manual refresh.
//!
//! Network shares and some FUSE mounts send no change events; the chapter
//! list's Refresh button stays for them.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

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
        if let Ok(real) = root.canonicalize() {
            if real != root {
                roots.push(real);
            }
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
    use super::*;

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
