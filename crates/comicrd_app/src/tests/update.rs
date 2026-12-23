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

fn release() -> Release {
    Release {
        version: "9.1.0".to_string(),
        notes: String::new(),
        page: "https://example.invalid/release".to_string(),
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
    library
}

fn press(action: Option<&str>, cx: &mut TestAppContext) {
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
fn a_copy_that_cannot_update_itself_opens_the_release(cx: &mut TestAppContext) {
    let _library = start(Ok(Some(release())), false, cx);
    let button = cx.shown_system_notifications()[0].actions[0].id.to_string();
    press(Some(&button), cx);
    assert_eq!(cx.opened_url().as_deref(), Some(release().page.as_str()));
    assert_eq!(status(cx), Status::Available(release()));
}

#[gpui_kit::test]
fn without_a_new_release_or_a_network_nothing_is_said(cx: &mut TestAppContext) {
    for answer in [Ok(None), Err("offline".to_string())] {
        let _library = start(answer, true, cx);
        assert!(cx.shown_system_notifications().is_empty());
        assert_eq!(status(cx), Status::Idle);
    }
}
