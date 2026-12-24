//! What the settings page has under way: backups, optimising, and what they
//! said last.

use std::path::PathBuf;

use gpui_kit::{App, AppContext as _, Context, Entity, PathPromptOptions, Subscription};

use crate::{
    format,
    i18n::Strings,
    services::{
        ServicesExt as _,
        events::AppEvent,
        model::{LibraryScanStatus, LibrarySourceStatus, OptimizeDatabaseResult, SortBy, SortDir},
        query::Query,
    },
};

/// The result of an action, shown under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Failed(String),
}

#[derive(Default)]
pub struct SettingsStore {
    status: Query<LibrarySourceStatus>,
    database_size: Query<i64>,
    /// Comics in the library folder, also those the database has not met yet.
    titles: Query<usize>,
    pub exported: Option<Outcome>,
    pub imported: Option<Outcome>,
    pub optimizing: bool,
    /// What the last optimising removed, a line each.
    pub optimized: Option<Result<Vec<String>, String>>,
    subscriptions: Vec<Subscription>,
}

impl SettingsStore {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let services = cx.services();
            let (events, scan) = (services.events.clone(), services.scan.clone());
            let mut this = Self::default();
            this.subscriptions = vec![
                events.subscribe(cx, |this: &mut Self, event, cx| {
                    if let AppEvent::LibraryChanged { listing: true, .. } = event {
                        this.reload(cx);
                    }
                }),
                cx.observe(&scan, |_, _, cx| cx.notify()),
            ];
            this
        })
    }

    pub fn status(&self) -> &Query<LibrarySourceStatus> {
        &self.status
    }

    pub fn database_size(&self) -> Option<i64> {
        self.database_size.value().copied()
    }

    pub fn titles(&self) -> Option<usize> {
        self.titles.value().copied()
    }

    /// Looks at the library folder and the database again.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let backend = cx.backend();
        let status = backend.library_status(cx);
        Query::load(self, |this| &mut this.status, status, cx, |_, _| {});
        let size = backend.database_size(cx);
        Query::load(self, |this| &mut this.database_size, size, cx, |_, _| {});
        let comics = backend.library_comics(SortBy::Name, SortDir::Asc, cx);
        let titles = cx
            .background_executor()
            .spawn(async move { Ok(comics.await?.len()) });
        Query::load(self, |this| &mut this.titles, titles, cx, |_, _| {});
    }

    /// Asks where to, then writes a backup there.
    pub fn export(&mut self, cx: &mut Context<Self>) {
        let folder = home_folder();
        let name = format!(
            "comicrd-backup-{}.zip",
            jiff::ZonedDateTime::now().strftime("%Y-%m-%dT%H-%M-%S")
        );
        let chosen = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(file))) = chosen.await else {
                return;
            };
            let Ok(written) = this.update(cx, |_, cx| cx.backend().export_backup(file, cx)) else {
                return;
            };
            let outcome = outcome(written.await);
            this.update(cx, |this, cx| {
                this.exported = Some(outcome);
                this.imported = None;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks for a backup, then replaces the database with it.
    pub fn import(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(cx.strings().import_action.into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(files))) = chosen.await else {
                return;
            };
            let Some(file) = files.into_iter().next() else {
                return;
            };
            let restored = cx.update(|cx| cx.import_backup(file));
            let outcome = outcome(restored.await);
            this.update(cx, |this, cx| {
                this.imported = Some(outcome);
                this.exported = None;
                this.reload(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Removes what is stored about comics that are gone and packs the
    /// database.
    pub fn optimize(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.optimizing, true) {
            return;
        }
        self.optimized = None;
        let done = cx.backend().optimize(cx);
        cx.spawn(async move |this, cx| {
            let result = done.await;
            this.update(cx, |this, cx| {
                this.optimizing = false;
                this.optimized = Some(result.map(|result| report(&result, cx.strings())));
                this.reload(cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

fn outcome(result: Result<(), String>) -> Outcome {
    match result {
        Ok(()) => Outcome::Done,
        Err(error) => Outcome::Failed(error),
    }
}

fn home_folder() -> PathBuf {
    std::env::home_dir().unwrap_or_else(std::env::temp_dir)
}

fn count(number: i64) -> usize {
    usize::try_from(number).unwrap_or_default()
}

fn report(result: &OptimizeDatabaseResult, text: &Strings) -> Vec<String> {
    let freed = (result.database_size_before - result.database_size_after).max(0)
        + result.removed_thumbnail_bytes;
    let mut lines = vec![
        (text.optimize_removed_comics)(count(result.removed_comics)),
        (text.optimize_removed_chapters)(count(result.removed_chapters)),
        (text.optimize_removed_bookmarks)(count(
            result.removed_chapter_bookmarks + result.removed_page_bookmarks,
        )),
        (text.optimize_removed_favorites)(count(result.removed_favorites)),
        (text.optimize_removed_thumbnails)(count(result.removed_thumbnails)),
        (text.optimize_freed_space)(&format::bytes(freed)),
    ];
    if result.skipped_library_count > 0 {
        lines.push((text.optimize_skipped_libraries)(count(
            result.skipped_library_count,
        )));
    }
    lines
}

/// What a scan has to say when it is not running: what it found, or why it
/// ended.
pub fn scan_outcome(status: &LibraryScanStatus, text: &Strings) -> Option<ScanLine> {
    if status.running {
        return None;
    }
    if let Some(error) = &status.error {
        return Some(ScanLine {
            line: error.clone(),
            failed: true,
        });
    }
    let line = match &status.last_summary {
        Some(summary) => (text.scan_completed)(summary.comics, summary.chapters),
        None if status.finished_at.is_some() => text.scan_no_change.to_string(),
        None => return None,
    };
    Some(ScanLine {
        line,
        failed: false,
    })
}

/// A line under the scan button.
pub struct ScanLine {
    pub line: String,
    pub failed: bool,
}

#[cfg(test)]
mod tests {
    use super::{LibraryScanStatus, OptimizeDatabaseResult, report, scan_outcome};
    use crate::i18n::EN;

    fn result() -> OptimizeDatabaseResult {
        OptimizeDatabaseResult {
            database_size_before: 4096,
            database_size_after: 2048,
            removed_comics: 1,
            removed_chapters: 12,
            removed_reading_progress: 3,
            removed_page_bookmarks: 2,
            removed_chapter_bookmarks: 1,
            removed_favorites: 0,
            removed_thumbnails: 4,
            removed_thumbnail_bytes: 1024,
            skipped_library_count: 0,
        }
    }

    #[test]
    fn optimising_reports_what_it_removed_and_freed() {
        let lines = report(&result(), &EN);
        assert_eq!(lines.len(), 6);
        assert!(lines[2].contains('3'), "{}", lines[2]);
        assert!(lines[5].contains("3.0 KB"), "{}", lines[5]);
        let skipped = OptimizeDatabaseResult {
            skipped_library_count: 2,
            // A database can grow a little; that is not negative space.
            database_size_after: 9000,
            ..result()
        };
        let lines = report(&skipped, &EN);
        assert_eq!(lines.len(), 7);
        assert!(lines[5].contains("1.0 KB"), "{}", lines[5]);
    }

    #[test]
    fn a_scan_says_nothing_before_the_first_one_and_while_it_runs() {
        let mut status = LibraryScanStatus {
            running: false,
            started_at: None,
            finished_at: None,
            last_summary: None,
            progress: None,
            error: None,
        };
        assert!(scan_outcome(&status, &EN).is_none());
        status.running = true;
        assert!(scan_outcome(&status, &EN).is_none());
        status.running = false;
        status.error = Some("disk gone".to_string());
        assert!(scan_outcome(&status, &EN).is_some_and(|it| it.failed));
    }
}
