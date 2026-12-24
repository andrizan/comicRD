//! News of a release when the app starts, and where pressing it leads.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui_kit::{SystemNotificationResponse, TestAppContext};

use super::support::Library;
use crate::{
    nav::Route,
    services::{
        Services, ServicesExt as _,
        update::{Installer, Release, Status, Updates},
    },
};

struct Fake {
    supported: bool,
}

impl Installer for Fake {
    fn is_supported(&self) -> bool {
        self.supported
    }

    fn download(&self, _: &Release, _: &dyn Fn(f32)) -> Result<PathBuf, String> {
        Ok(PathBuf::from("setup.exe"))
    }

    fn launch(&self, _: &Path) -> Result<(), String> {
        Ok(())
    }
}

pub(super) fn release() -> Release {
    Release {
        version: "9.1.0".to_string(),
        notes: String::new(),
        page: "https://example.invalid/release".to_string(),
        package_url: "https://example.invalid/app.zip".to_string(),
        installer_url: String::new(),
        installer_name: "setup.exe".to_string(),
        installer_size: 1,
        sha256: Some("00".repeat(32)),
    }
}

/// Starts the app with GitHub answering `answer`.
fn start(
    answer: Result<Option<Release>, String>,
    supported: bool,
    cx: &mut TestAppContext,
) -> Library {
    let library = Library::new();
    library.open(cx);
    announce(answer, supported, cx);
    library
}

/// What happens at every start, in an app that is open already.
pub(super) fn announce(
    answer: Result<Option<Release>, String>,
    supported: bool,
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        // As `notify::identify` does on Windows, which shows no notification
        // of an app it cannot name.
        cx.set_app_identity("com.andrizan.comicrd", "ComicRD");
        let events = cx.services().events.clone();
        let check = Arc::new(move || answer.clone());
        let updates = Updates::with(check, Arc::new(Fake { supported }), events, cx);
        cx.global_mut::<Services>().updates = updates;
        Updates::announce_new_release(cx);
    });
    cx.run_until_parked();
}

pub(super) fn press(action: Option<&str>, cx: &mut TestAppContext) {
    let shown = cx.shown_system_notifications();
    cx.simulate_system_notification_response(SystemNotificationResponse {
        tag: shown[0].tag.clone(),
        action_id: action.map(|action| action.to_string().into()),
    });
    cx.run_until_parked();
}

fn status(cx: &TestAppContext) -> Status {
    cx.read(|cx| cx.services().updates.read(cx).status().clone())
}

#[gpui_kit::test]
fn a_new_release_is_announced_and_its_button_updates(cx: &mut TestAppContext) {
    let _library = start(Ok(Some(release())), true, cx);
    let shown = cx.shown_system_notifications();
    assert_eq!(shown.len(), 1);
    assert!(shown[0].body.contains("9.1.0"));
    assert_eq!(status(cx), Status::Available(release()));
    let button = shown[0].actions[0].id.to_string();
    press(Some(&button), cx);
    assert!(matches!(status(cx), Status::Ready(..)));
    cx.read(|cx| assert_eq!(*cx.services().nav.read(cx).route(), Route::Settings));
}

/// Pressed anywhere else it only shows what there is; nothing is downloaded.
#[gpui_kit::test]
fn the_notification_itself_leads_to_the_settings(cx: &mut TestAppContext) {
    let _library = start(Ok(Some(release())), true, cx);
    press(None, cx);
    assert_eq!(status(cx), Status::Available(release()));
    cx.read(|cx| assert_eq!(*cx.services().nav.read(cx).route(), Route::Settings));
}

#[gpui_kit::test]
fn a_copy_that_cannot_update_itself_downloads_the_file(cx: &mut TestAppContext) {
    let _library = start(Ok(Some(release())), false, cx);
    let button = cx.shown_system_notifications()[0].actions[0].id.to_string();
    press(Some(&button), cx);
    assert_eq!(cx.opened_url(), Some(release().package_url));
    assert_eq!(status(cx), Status::Available(release()));
}

#[gpui_kit::test]
fn an_ignored_release_is_not_announced_again_but_the_next_one_is(cx: &mut TestAppContext) {
    let _library = start(Ok(Some(release())), true, cx);
    let button = cx.shown_system_notifications()[0].actions[1].id.to_string();
    press(Some(&button), cx);
    assert_eq!(status(cx), Status::Idle);
    assert_eq!(cx.opened_url(), None);
    // The app was not called to the front for it.
    cx.read(|cx| assert_eq!(*cx.services().nav.read(cx).route(), Route::Library));
    assert!(cx.delivered_system_notifications().is_empty());

    announce(Ok(Some(release())), true, cx);
    assert!(cx.delivered_system_notifications().is_empty());
    assert_eq!(status(cx), Status::Idle);
    // Whoever looks for it finds it all the same.
    cx.update(|cx| {
        let updates = cx.services().updates.clone();
        updates.update(cx, Updates::check);
    });
    cx.run_until_parked();
    assert_eq!(status(cx), Status::Available(release()));

    let next = Release {
        version: "9.2.0".to_string(),
        ..release()
    };
    announce(Ok(Some(next)), true, cx);
    assert!(
        cx.delivered_system_notifications()[0]
            .body
            .contains("9.2.0")
    );
}

#[gpui_kit::test]
fn without_a_new_release_or_a_network_nothing_is_said(cx: &mut TestAppContext) {
    for answer in [Ok(None), Err("offline".to_string())] {
        let _library = start(answer, true, cx);
        assert!(cx.shown_system_notifications().is_empty());
        assert_eq!(status(cx), Status::Idle);
    }
}
