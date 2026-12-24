//! What changed, told to whoever shows it.
//!
//! A store reloads its data when an event says it is stale; views never listen
//! here. Which event concerns which store is the table in
//! `docs/technical.md`, under `comicrd_app`.

use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Subscription};

use crate::prefs::PrefKey;

/// Something other parts of the app may have to react to. Comics are named by
/// their path.
#[derive(Clone, Debug, PartialEq)]
pub enum AppEvent {
    /// The library folder, or what is known about it, changed: a scan, another
    /// folder, a restored backup, files that came or went. `listing` says
    /// whether the list of comics is affected, `comics` whose chapters are.
    LibraryChanged { listing: bool, comics: Vec<String> },
    /// Reading progress of a comic changed (`None`: of any comic).
    ProgressChanged { comic: Option<String> },
    /// Bookmarks or the favourite mark of a comic changed (`None`: of any).
    MarksChanged { comic: Option<String> },
    /// A setting changed, here or by restoring a backup.
    PrefsChanged(PrefKey),
    /// A scan started, moved on or ended.
    ScanChanged,
    /// The app has to close, the way its window's close button does it.
    CloseRequested,
}

/// Carries [`AppEvent`]s. There is one, held by the services.
#[derive(Clone)]
pub struct EventBus(Entity<Hub>);

struct Hub;

impl EventEmitter<AppEvent> for Hub {}

impl EventBus {
    pub fn new(cx: &mut App) -> Self {
        Self(cx.new(|_| Hub))
    }

    pub fn emit(&self, event: AppEvent, cx: &mut App) {
        self.0.update(cx, |_, cx| cx.emit(event));
    }

    /// Calls `on_event` for every event while `T` lives and the subscription
    /// is kept.
    pub fn subscribe<T: 'static>(
        &self,
        cx: &mut Context<T>,
        mut on_event: impl FnMut(&mut T, &AppEvent, &mut Context<T>) + 'static,
    ) -> Subscription {
        cx.subscribe(&self.0, move |this, _, event, cx| {
            on_event(this, event, cx);
        })
    }
}
