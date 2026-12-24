//! Updates from the project's GitHub releases.
//!
//! A copy installed by the Windows installer downloads the next one, checks it
//! against the SHA-256 GitHub publishes for it, runs it and is opened again by
//! it. Every other copy only learns that there is a new release and has the
//! browser download the file for this system.

mod installer;
mod notice;
mod release;

use std::{path::PathBuf, sync::Arc, time::Duration};

use futures::{StreamExt as _, channel::mpsc};
use gpui_kit::{App, AppContext as _, Context, Entity, Priority, Task};

pub use installer::Installer;
pub use release::Release;

use super::{
    ServicesExt as _,
    events::{AppEvent, EventBus},
    lanes::read,
};

/// Asks for the newest release; `None` when this copy is it.
pub type Check = Arc<dyn Fn() -> Result<Option<Release>, String> + Send + Sync>;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    UpToDate,
    CheckFailed,
    Available(Release),
    /// The installer is being downloaded; 0 to 1.
    Downloading(Release, f32),
    /// Downloaded and verified. Installing closes the app.
    Ready(Release, PathBuf),
    DownloadFailed(Release),
}

impl Status {
    pub fn release(&self) -> Option<&Release> {
        match self {
            Self::Available(release)
            | Self::Downloading(release, _)
            | Self::Ready(release, _)
            | Self::DownloadFailed(release) => Some(release),
            _ => None,
        }
    }
}

pub struct Updates {
    status: Status,
    check: Check,
    installer: Arc<dyn Installer>,
    events: EventBus,
    running: Option<Task<()>>,
    /// The user wants to see the update; the settings have yet to show it.
    wanted: bool,
}

impl Updates {
    pub fn new(events: EventBus, cx: &mut App) -> Entity<Self> {
        Self::with(
            check_as(env!("CARGO_PKG_VERSION").to_string()),
            Arc::new(installer::WindowsInstaller::for_this_copy()),
            events,
            cx,
        )
    }

    /// With the network and the installer given, so that tests can replace
    /// them.
    pub fn with(
        check: Check,
        installer: Arc<dyn Installer>,
        events: EventBus,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|_| Self {
            status: Status::Idle,
            check,
            installer,
            events,
            running: None,
            wanted: false,
        })
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// Whether this copy can install `release` by itself. Never without a
    /// published checksum to hold the download against.
    pub fn can_install(&self, release: &Release) -> bool {
        self.installer.is_supported() && release.sha256.is_some()
    }

    pub fn check(&mut self, cx: &mut Context<Self>) {
        let check = Arc::clone(&self.check);
        let answer = read(cx.background_executor(), move || check());
        self.status = Status::Checking;
        self.running = Some(cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                this.status = match answer {
                    Ok(Some(release)) => Status::Available(release),
                    Ok(None) => Status::UpToDate,
                    Err(error) => {
                        log::warn!("checking for updates: {error}");
                        Status::CheckFailed
                    }
                };
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Looks for releases newer than `version` instead of this one's.
    pub fn pose_as(&mut self, version: String) {
        self.check = check_as(version);
    }

    /// Asks the settings to show the update, which is far down on their page.
    fn want(&mut self, cx: &mut Context<Self>) {
        self.wanted = true;
        cx.notify();
    }

    /// Whether the update was asked for. Says so once.
    pub fn take_wanted(&mut self) -> bool {
        std::mem::take(&mut self.wanted)
    }

    /// The user does not want the release on offer: it is not announced
    /// again. Looking for updates by hand still finds it.
    pub fn ignore(&mut self, cx: &mut Context<Self>) {
        let Some(release) = self.status.release() else {
            return;
        };
        let version = release.version.clone();
        cx.update_prefs(|prefs| prefs.ignored_release = version);
        notice::hide(cx);
        self.running = None;
        self.status = Status::Idle;
        cx.notify();
    }

    /// Looks for a new release when the app starts and announces it with a
    /// system notification, unless the user ignored it. Quiet otherwise:
    /// without a network there is nothing to say, and nothing to show in the
    /// settings.
    pub fn announce_new_release(cx: &mut App) {
        cx.on_system_notification_response(|response, cx| notice::answer(&response, cx));
        let updates = cx.services().updates.clone();
        updates.update(cx, |this, cx| {
            let check = Arc::clone(&this.check);
            // Last in line: nobody waits for it, and without a network it
            // holds its thread until the limit.
            let answer = cx
                .background_executor()
                .spawn_with_priority(Priority::Low, async move { check() });
            this.running = Some(cx.spawn(async move |this, cx| {
                let release = match answer.await {
                    Ok(Some(release)) => release,
                    Ok(None) => return,
                    Err(error) => {
                        log::info!("no word on new releases: {error}");
                        return;
                    }
                };
                this.update(cx, |this, cx| {
                    if cx.prefs().ignored_release == release.version {
                        return;
                    }
                    notice::show(&release, this.can_install(&release), cx);
                    this.status = Status::Available(release);
                    cx.notify();
                })
                .ok();
            }));
        });
    }

    /// Downloads and verifies the installer of the release on offer.
    pub fn download(&mut self, cx: &mut Context<Self>) {
        if matches!(self.status, Status::Downloading(..)) {
            return;
        }
        let Some(release) = self.status.release().cloned() else {
            return;
        };
        let (progress, mut reported) = mpsc::unbounded();
        let (installer, wanted) = (Arc::clone(&self.installer), release.clone());
        let done = read(cx.background_executor(), move || {
            installer.download(&wanted, &|share| {
                let _ = progress.unbounded_send(share);
            })
        });
        self.status = Status::Downloading(release.clone(), 0.);
        self.running = Some(cx.spawn(async move |this, cx| {
            // Ends when the download does and lets go of its sender.
            while let Some(share) = reported.next().await {
                this.update(cx, |this, cx| {
                    this.status = Status::Downloading(release.clone(), share);
                    cx.notify();
                })
                .ok();
            }
            let done = done.await;
            this.update(cx, |this, cx| {
                this.status = match done {
                    Ok(file) => Status::Ready(release, file),
                    Err(error) => {
                        log::warn!("downloading an update: {error}");
                        Status::DownloadFailed(release)
                    }
                };
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Starts the installer, then asks for the window to be closed the way its
    /// close button does, so that everything is stored first.
    pub fn install(&mut self, cx: &mut Context<Self>) {
        let Status::Ready(release, file) = &self.status else {
            return;
        };
        match self.installer.launch(file) {
            Ok(()) => self.events.emit(AppEvent::CloseRequested, cx),
            Err(error) => {
                log::warn!("starting the installer: {error}");
                self.status = Status::DownloadFailed(release.clone());
            }
        }
        cx.notify();
    }
}

fn check_as(version: String) -> Check {
    Arc::new(move || release::check(&version))
}

/// How long looking for a release may take in all: finding GitHub, connecting
/// and its answer. Without a network the system can take minutes to say so.
const CHECK_LIMIT: Duration = Duration::from_secs(10);
/// How long a download may go without a byte arriving. It has no limit as a
/// whole: a slow line is not a dead one.
const SILENCE_LIMIT: Duration = Duration::from_secs(30);

/// An HTTPS client that never waits longer than `limit` for any one step.
fn client(limit: Duration) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    let limit = Some(limit);
    ureq::Agent::config_builder()
        .user_agent(concat!("ComicRD/", env!("CARGO_PKG_VERSION")))
        .timeout_resolve(limit)
        .timeout_connect(limit)
        .timeout_send_request(limit)
        .timeout_recv_response(limit)
        .timeout_per_read(limit)
}

#[cfg(test)]
mod tests {
    use std::{
        path::Path,
        sync::atomic::{AtomicBool, Ordering},
    };

    use gpui_kit::TestAppContext;

    use super::*;

    fn release() -> Release {
        Release {
            version: "9.0.0".to_string(),
            notes: "New".to_string(),
            page: "https://example.invalid/release".to_string(),
            package_url: "https://example.invalid/app.zip".to_string(),
            installer_url: "https://example.invalid/setup.exe".to_string(),
            installer_name: "setup.exe".to_string(),
            installer_size: 10,
            sha256: Some("00".repeat(32)),
        }
    }

    struct Fake {
        supported: bool,
        download: Result<PathBuf, String>,
        launched: AtomicBool,
    }

    impl Installer for Fake {
        fn is_supported(&self) -> bool {
            self.supported
        }

        fn download(&self, _: &Release, progress: &dyn Fn(f32)) -> Result<PathBuf, String> {
            progress(0.5);
            self.download.clone()
        }

        fn launch(&self, _: &Path) -> Result<(), String> {
            self.launched.store(true, Ordering::Relaxed);
            Ok(())
        }
    }

    fn updates(
        answer: Result<Option<Release>, String>,
        download: Result<PathBuf, String>,
        cx: &mut TestAppContext,
    ) -> (Entity<Updates>, Arc<Fake>) {
        let fake = Arc::new(Fake {
            supported: true,
            download,
            launched: AtomicBool::new(false),
        });
        let installer = Arc::clone(&fake) as Arc<dyn Installer>;
        let updates = cx.update(|cx| {
            let events = EventBus::new(cx);
            Updates::with(Arc::new(move || answer.clone()), installer, events, cx)
        });
        updates.update(cx, |updates, cx| updates.check(cx));
        updates.read_with(cx, |it, _| assert_eq!(*it.status(), Status::Checking));
        cx.run_until_parked();
        (updates, fake)
    }

    fn status(updates: &Entity<Updates>, cx: &TestAppContext) -> Status {
        updates.read_with(cx, |updates, _| updates.status().clone())
    }

    #[gpui_kit::test]
    fn a_check_finds_a_release_none_or_fails(cx: &mut TestAppContext) {
        let none = || Err("unused".to_string());
        let (found, _) = updates(Ok(Some(release())), none(), cx);
        assert_eq!(status(&found, cx), Status::Available(release()));
        let (current, _) = updates(Ok(None), none(), cx);
        assert_eq!(status(&current, cx), Status::UpToDate);
        let (offline, _) = updates(Err("offline".to_string()), none(), cx);
        assert_eq!(status(&offline, cx), Status::CheckFailed);
    }

    #[gpui_kit::test]
    fn a_verified_download_is_installed_and_the_app_closes(cx: &mut TestAppContext) {
        let file = PathBuf::from("/tmp/setup.exe");
        let (updates, fake) = updates(Ok(Some(release())), Ok(file.clone()), cx);
        // Nothing to install yet.
        updates.update(cx, |updates, cx| updates.install(cx));
        assert!(!fake.launched.load(Ordering::Relaxed));
        updates.update(cx, |updates, cx| updates.download(cx));
        assert!(matches!(status(&updates, cx), Status::Downloading(..)));
        cx.run_until_parked();
        assert_eq!(status(&updates, cx), Status::Ready(release(), file));

        let closing = Arc::new(AtomicBool::new(false));
        let _listener = cx.update(|cx| {
            let (events, closing) = (updates.read(cx).events.clone(), Arc::clone(&closing));
            cx.new(|cx| {
                events
                    .subscribe(cx, move |_: &mut (), event, _| {
                        if *event == AppEvent::CloseRequested {
                            closing.store(true, Ordering::Relaxed);
                        }
                    })
                    .detach();
            })
        });
        updates.update(cx, |updates, cx| updates.install(cx));
        cx.run_until_parked();
        assert!(fake.launched.load(Ordering::Relaxed) && closing.load(Ordering::Relaxed));
    }

    #[gpui_kit::test]
    fn a_failed_download_can_be_tried_again(cx: &mut TestAppContext) {
        let failed = Err("checksum mismatch".to_string());
        let (updates, fake) = updates(Ok(Some(release())), failed, cx);
        updates.update(cx, |updates, cx| updates.download(cx));
        cx.run_until_parked();
        assert_eq!(status(&updates, cx), Status::DownloadFailed(release()));
        updates.update(cx, |updates, cx| updates.install(cx));
        assert!(!fake.launched.load(Ordering::Relaxed));
        updates.update(cx, |updates, cx| updates.download(cx));
        assert!(matches!(status(&updates, cx), Status::Downloading(..)));
    }

    #[gpui_kit::test]
    fn without_a_checksum_nothing_is_installed(cx: &mut TestAppContext) {
        let (updates, _) = updates(Ok(None), Err(String::new()), cx);
        updates.read_with(cx, |updates, _| {
            assert!(updates.can_install(&release()));
            assert!(!updates.can_install(&Release {
                sha256: None,
                ..release()
            }));
        });
    }
}
