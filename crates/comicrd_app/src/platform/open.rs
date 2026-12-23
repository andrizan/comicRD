//! Handing files to the system.

use std::path::Path;

use gpui_kit::App;

/// Shows a comic or chapter in the file manager: the folder itself, or the one
/// an archive lies in.
pub fn show_in_file_manager(path: &str, cx: &App) {
    let path = Path::new(path);
    let folder = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    cx.open_with_system(folder);
}
