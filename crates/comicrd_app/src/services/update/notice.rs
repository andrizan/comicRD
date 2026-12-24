//! Tells the user about a new release through the system's notifications.

use gpui_kit::{App, SystemNotification, SystemNotificationAction, SystemNotificationResponse};

use super::{Release, Updates};
use crate::{
    nav::{Navigate as _, Route},
    services::ServicesExt as _,
};

/// Names the notification, so that a newer one takes its place.
const TAG: &str = "comicrd-update";
const UPDATE: &str = "update";
const DOWNLOAD: &str = "download";
const IGNORE: &str = "ignore";

/// Shows that `release` is there. One button starts the update, or downloads
/// the new version where the app cannot install it by itself; the other one
/// ignores it.
pub(super) fn show(release: &Release, can_install: bool, cx: &App) {
    let text = cx.strings();
    let get = if can_install {
        (UPDATE, text.update_now)
    } else {
        (DOWNLOAD, text.download_update)
    };
    let actions = [get, (IGNORE, text.ignore_update)];
    cx.show_system_notification(SystemNotification {
        tag: TAG.into(),
        title: text.update_available.into(),
        body: format!("{} v{}", text.app_name, release.version).into(),
        actions: actions
            .map(|(id, label)| SystemNotificationAction {
                id: id.into(),
                label: label.into(),
            })
            .into(),
    });
}

/// Takes the notification back, if it is still there.
pub(super) fn hide(cx: &App) {
    cx.dismiss_system_notification(TAG).detach();
}

/// Acts on a press on the notification. Ignoring and downloading leave the
/// app where it is. Anything else brings it to the front, at the update in the
/// settings, which also shows how far a download is.
pub(super) fn answer(response: &SystemNotificationResponse, cx: &mut App) {
    if response.tag != TAG {
        return;
    }
    let updates = cx.services().updates.clone();
    match response.action_id.as_deref() {
        Some(IGNORE) => return updates.update(cx, Updates::ignore),
        Some(DOWNLOAD) => {
            let release = updates.read(cx).status().release();
            if let Some(url) = release.map(|it| it.package_url.clone()) {
                cx.open_url(&url);
            }
            return;
        }
        _ => {}
    }
    cx.activate(true);
    if let Some(window) = cx.windows().first().copied() {
        window
            .update(cx, |_, window, _| window.activate_window())
            .ok();
    }
    updates.update(cx, Updates::want);
    cx.go(Route::Settings);
    if response.action_id.as_deref() == Some(UPDATE) {
        updates.update(cx, Updates::download);
    }
}
