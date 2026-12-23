//! Where the app keeps its files.

use std::path::PathBuf;

/// The folder's name until the app takes over from the Flutter one (task T7.1
/// in docs/gpui/tasks.md): its own, so trying it never touches real data.
const FOLDER: &str = "comicrd-gpui-prototype";

/// The folder of the database, covers and logs.
pub fn data_dir() -> PathBuf {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let base = if cfg!(target_os = "windows") {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share")))
    };
    base.unwrap_or_else(std::env::temp_dir).join(FOLDER)
}
