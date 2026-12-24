//! Where the app keeps its files.

use std::path::PathBuf;

/// The folder of 2.x, whose data the app takes over. On macOS 2.x ran in a
/// sandbox that kept it from every library outside, so nothing is taken from
/// there.
const RELEASE_FOLDER: &str = if cfg!(target_os = "windows") {
    r"Andrizan\ComicRD"
} else {
    "com.andrizan.comicrd"
};
/// A development version keeps to itself: 2.x cannot read its database any more
/// once this app has opened it.
const DEV_FOLDER: &str = "comicrd-gpui-prototype";

fn folder(version: &str) -> &'static str {
    if version.ends_with("-dev") {
        DEV_FOLDER
    } else {
        RELEASE_FOLDER
    }
}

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
    base.unwrap_or_else(std::env::temp_dir)
        .join(folder(env!("CARGO_PKG_VERSION")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_release_takes_over_the_data_of_2x() {
        assert_eq!(folder("3.0.0-dev"), DEV_FOLDER);
        assert_eq!(folder("3.0.0-beta.1"), RELEASE_FOLDER);
        assert_eq!(folder("3.0.0"), RELEASE_FOLDER);
    }
}
