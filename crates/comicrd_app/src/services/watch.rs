//! Changes on disk and running scans, turned into events.

use std::{sync::Arc, time::Duration};

use comicrd_core::LibraryScanStatus;
use futures::{StreamExt as _, channel::mpsc};
use gpui_kit::{App, AppContext as _, Context, Entity, Task};

use super::{
    backend::Backend,
    events::{AppEvent, EventBus},
    lanes,
};

/// How often a running scan is looked at.
const SCAN_POLL: Duration = Duration::from_millis(300);

/// Tells the bus about every change under the library folder, for as long as
/// the app runs. A folder that cannot be watched (a network share) is not an
/// error: the Refresh button covers it.
pub fn follow_library(backend: &Backend, events: &EventBus, cx: &mut App) {
    let (report, mut reports) = mpsc::unbounded();
    let core = Arc::clone(backend.core());
    // Off the UI thread: the watch walks every folder of the library before it
    // is up, 0.7 s for a thousand comics and far longer from a cold disk, and
    // the window would open only after that.
    let watched = lanes::read(cx.background_executor(), move || {
        core.watch_library(Arc::new(move |change| {
            // The receiver is gone once the app is closing.
            let _ = report.unbounded_send(change);
        }))
    });
    let events = events.clone();
    cx.spawn(async move |cx| {
        if let Err(error) = watched.await {
            log::info!("the library folder is not watched: {error}");
        }
        while let Some(change) = reports.next().await {
            cx.update(|cx| {
                events.emit(
                    AppEvent::LibraryChanged {
                        listing: change.listing_changed,
                        comics: change.comic_paths,
                    },
                    cx,
                );
            });
        }
    })
    .detach();
}

/// The library scan: started by the user, run by the core, followed here.
pub struct Scan {
    backend: Backend,
    events: EventBus,
    status: LibraryScanStatus,
    following: Option<Task<()>>,
}

impl Scan {
    pub fn new(backend: Backend, events: EventBus, cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self {
            status: backend.scan_status(),
            backend,
            events,
            following: None,
        })
    }

    pub fn status(&self) -> &LibraryScanStatus {
        &self.status
    }

    /// Starts a scan, or follows the one that is already running.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        let started = self.backend.start_scan(cx);
        self.following = Some(cx.spawn(async move |this, cx| {
            if let Err(error) = started.await {
                log::warn!("starting a scan: {error}");
            }
            loop {
                let running = this.update(cx, |this, cx| this.look(cx));
                if !running.unwrap_or(false) {
                    break;
                }
                cx.background_executor().timer(SCAN_POLL).await;
            }
        }));
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.backend.cancel_scan(cx).detach();
    }

    /// Reads the core's status once. Answers whether a scan is still running.
    fn look(&mut self, cx: &mut Context<Self>) -> bool {
        self.status = self.backend.scan_status();
        self.events.emit(AppEvent::ScanChanged, cx);
        if !self.status.running {
            // Counts, sizes and genres come from the scan.
            self.events.emit(
                AppEvent::LibraryChanged {
                    listing: true,
                    comics: Vec::new(),
                },
                cx,
            );
        }
        cx.notify();
        self.status.running
    }
}
