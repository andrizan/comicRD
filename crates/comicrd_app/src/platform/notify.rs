//! System notifications.

use gpui_kit::App;

/// Whether the app announces new releases by itself when it starts. Only on
/// Windows: elsewhere the system's package manager, or the user, brings them.
pub const ANNOUNCES_RELEASES: bool = cfg!(target_os = "windows");

/// Tells the system whose notifications they are. Windows shows none without.
pub fn identify(cx: &App) {
    if cfg!(target_os = "windows") {
        cx.set_app_identity("com.andrizan.comicrd", "ComicRD");
    }
}
