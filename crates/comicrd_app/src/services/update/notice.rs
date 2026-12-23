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
const RELEASE_PAGE: &str = "release-page";

/// Shows that `release` is there. Its button starts the update, or opens the
/// release's page where the app cannot install it by itself.
pub(super) fn show(release: &Release, can_install: bool, cx: &App) {
    let text = cx.strings();
    let (id, label) = if can_install {
        (UPDATE, text.update_now)
    } else {
        (RELEASE_PAGE, text.view_release)
    };
    cx.show_system_notification(SystemNotification {
        tag: TAG.into(),
        title: text.update_available.into(),
        body: format!("{} v{}", text.app_name, release.version).into(),
        actions: vec![SystemNotificationAction {
            id: id.into(),
            label: label.into(),
        }],
    });
}

/// Acts on a press on the notification. Wherever it leads, the app comes to
/// the front; the settings page shows the update and how far it is.
pub(super) fn answer(response: &SystemNotificationResponse, cx: &mut App) {
    if response.tag != TAG {
        return;
    }
    let updates = cx.services().updates.clone();
    if response.action_id.as_deref() == Some(RELEASE_PAGE) {
        let page = updates
            .read(cx)
            .status()
            .release()
            .map(|it| it.page.clone());
        if let Some(page) = page {
            cx.open_url(&page);
        }
        return;
    }
    cx.activate(true);
    if let Some(window) = cx.windows().first().copied() {
        window
            .update(cx, |_, window, _| window.activate_window())
            .ok();
    }
    cx.go(Route::Settings);
    if response.action_id.as_deref() == Some(UPDATE) {
        updates.update(cx, Updates::download);
    }
}
