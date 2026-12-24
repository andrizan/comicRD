//! How the database names comics and chapters: by a [`Key`], the path below
//! the library folder.
//!
//! The library folder is the only absolute path the database stores, so a
//! library can move to another drive, PC or OS, or come back from a backup,
//! and still find its progress, bookmarks and favourites. The rest of the app
//! works with absolute paths; this is the one place that turns one into the
//! other, and [`Key`] is a type of its own so the compiler catches a mix-up.
//!
//! Plain string work without IO, so the rules for Windows paths are tested on
//! every OS.

use rusqlite::types::{Assign, FromSql, FromSqlResult, ToSql, ValueRef};

/// How an absolute path is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathStyle {
    Posix,
    Windows,
}

impl PathStyle {
    pub(crate) const NATIVE: Self = if cfg!(windows) {
        Self::Windows
    } else {
        Self::Posix
    };

    /// The style of an absolute path, from its looks alone: a drive (`D:\`,
    /// `D:/` or just `D:`) and a leading `\\` or `//` are Windows, a single
    /// leading `/` is POSIX. A guess, for paths another OS may have written.
    pub(crate) fn of(path: &str) -> Option<Self> {
        let (drive, rest) = Self::Windows.split_drive(path);
        let on_drive = !drive.is_empty() && (rest.is_empty() || rest.starts_with(['\\', '/']));
        if on_drive || path.starts_with("\\\\") || path.starts_with("//") {
            return Some(Self::Windows);
        }
        path.starts_with('/').then_some(Self::Posix)
    }

    fn is_separator(self, c: char) -> bool {
        c == '/' || (self == Self::Windows && c == '\\')
    }

    /// Names of the library folder itself compare exactly on POSIX and
    /// ignoring ASCII case on Windows. Names below it keep their case.
    fn same_name(self, a: &str, b: &str) -> bool {
        match self {
            Self::Posix => a == b,
            Self::Windows => a.eq_ignore_ascii_case(b),
        }
    }

    /// Splits off a Windows drive (`D:`), empty when there is none.
    fn split_drive(self, path: &str) -> (&str, &str) {
        let bytes = path.as_bytes();
        let has_drive = self == Self::Windows
            && bytes.len() >= 2
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':';
        path.split_at(if has_drive { 2 } else { 0 })
    }

    fn names(self, path: &str) -> impl Iterator<Item = &str> {
        path.split(move |c| self.is_separator(c))
            .filter(|name| !name.is_empty())
    }
}

/// A comic or a chapter as the database names it: its path below the library
/// folder, names joined by `/`, in their exact case, without a slash at
/// either end. `Title` or `Title.cbz` is a comic, `Title/Chapter 12.cbz` a
/// chapter; the chapter of a comic that is one archive has the comic's key.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Key(String);

impl Key {
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this is a comic, an entry of the library folder itself.
    pub(crate) fn is_comic(&self) -> bool {
        !self.0.contains('/')
    }

    /// The part of this key below `comic`: empty for the comic itself, `None`
    /// when it is not part of that comic.
    pub(crate) fn below(&self, comic: &Key) -> Option<&str> {
        let rest = self.0.strip_prefix(&comic.0)?;
        if rest.is_empty() {
            return Some(rest);
        }
        // "Comic A2" is not part of "Comic A".
        rest.strip_prefix('/')
    }

    /// This key with the comic `from` renamed to `to`, when it is that comic
    /// or part of it.
    pub(crate) fn rebased(&self, from: &Key, to: &Key) -> Option<Key> {
        let rest = self.below(from)?;
        if rest.is_empty() {
            return Some(to.clone());
        }
        Some(Key(format!("{}/{rest}", to.0)))
    }
}

impl ToSql for Key {
    fn to_sql(&self, a: Assign) -> rusqlite::Result<()> {
        self.0.to_sql(a)
    }
}

/// Unchecked: whatever a path column holds is taken for a key.
impl FromSql for Key {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        String::column_result(value).map(Self)
    }
}

/// The library folder keys are relative to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LibraryRoot {
    path: String,
    style: PathStyle,
}

impl LibraryRoot {
    /// The folder as configured on this OS. `None` for an empty path.
    pub(crate) fn new(path: impl Into<String>) -> Option<Self> {
        Self::with_style(path.into(), PathStyle::NATIVE)
    }

    /// A folder as some OS recorded it, for the key migration only.
    pub(crate) fn recorded(path: impl Into<String>) -> Option<Self> {
        let path = path.into();
        let style = Self::recorded_style(&path, PathStyle::NATIVE);
        Self::with_style(path, style)
    }

    /// The rules for Windows paths read POSIX ones as well (only a name with
    /// a backslash in it differs, and Windows cannot hold one), so on Windows
    /// there is nothing to guess: `/Comics` may be a folder of its own there.
    fn recorded_style(path: &str, native: PathStyle) -> PathStyle {
        match native {
            PathStyle::Windows => native,
            PathStyle::Posix => PathStyle::of(path).unwrap_or(native),
        }
    }

    fn with_style(path: String, style: PathStyle) -> Option<Self> {
        (!path.is_empty()).then_some(Self { path, style })
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.path
    }

    /// The names of `path` below this folder: none for the folder itself,
    /// `None` when `path` is somewhere else.
    ///
    /// Compared name by name, not as a string prefix: `/lib2/x` is not inside
    /// `/lib`, and a separator at the end of the folder makes no difference.
    fn names_below<'a>(&self, path: &'a str) -> Option<Vec<&'a str>> {
        let style = self.style;
        // "/lib" and "lib" are different folders, and so are "\\srv" and
        // "\srv"; more separators than two mean nothing.
        let lead = |text: &str| {
            text.chars()
                .take_while(|&c| style.is_separator(c))
                .take(2)
                .count()
        };
        let (root_drive, root) = style.split_drive(&self.path);
        let (path_drive, path) = style.split_drive(path);
        if !style.same_name(root_drive, path_drive) || lead(root) != lead(path) {
            return None;
        }
        let mut names = style.names(path);
        for part in style.names(root) {
            if !style.same_name(part, names.next()?) {
                return None;
            }
        }
        Some(names.collect())
    }

    /// The key of a path under this folder. `None` for a path that is not
    /// under it, for the folder itself, and for a path that steps around with
    /// `.` or `..`.
    pub(crate) fn key_of(&self, path: &str) -> Option<Key> {
        let names = self.names_below(path)?;
        if names.is_empty() || names.iter().any(|name| matches!(*name, "." | "..")) {
            return None;
        }
        Some(Key(names.join("/")))
    }

    /// [`Self::key_of`] for a call that cannot go on without one.
    pub(crate) fn require_key(&self, path: &str) -> Result<Key, String> {
        self.key_of(path)
            .ok_or_else(|| "comic is not under the current library source".to_string())
    }

    /// The absolute path of a key under this folder, byte for byte the path
    /// that walking the folder yields: the app compares these strings. That
    /// is the folder as configured with each name added the way `Path::join`
    /// adds it, except that a name can never replace the folder, as one that
    /// looks absolute would (`K:`, from a library last used on Linux).
    pub(crate) fn path_of(&self, key: &Key) -> String {
        let mut path = self.path.clone();
        for name in PathStyle::Posix.names(&key.0) {
            // "D:" alone means the current folder of that drive.
            let (_, below_drive) = self.style.split_drive(&path);
            if !below_drive.is_empty() && !below_drive.ends_with(|c| self.style.is_separator(c)) {
                path.push(match self.style {
                    PathStyle::Posix => '/',
                    PathStyle::Windows => '\\',
                });
            }
            path.push_str(name);
        }
        path
    }

    /// Whether `other` is this very folder, however it is written.
    pub(crate) fn is_same_folder(&self, other: &str) -> bool {
        self.names_below(other)
            .is_some_and(|names| names.is_empty())
    }

    /// Number of names, to pick the longest of several folders that hold a
    /// path.
    pub(crate) fn depth(&self) -> usize {
        let (_, path) = self.style.split_drive(&self.path);
        self.style.names(path).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::library_entries;
    use std::path::Path;
    use walkdir::WalkDir;

    fn root(path: &str, style: PathStyle) -> LibraryRoot {
        LibraryRoot::with_style(path.to_string(), style).expect("root")
    }

    fn posix(library: &str, path: &str) -> Option<String> {
        root(library, PathStyle::Posix)
            .key_of(path)
            .map(|key| key.0)
    }

    fn windows(library: &str, path: &str) -> Option<String> {
        root(library, PathStyle::Windows)
            .key_of(path)
            .map(|key| key.0)
    }

    fn key(text: &str) -> Key {
        Key(text.to_string())
    }

    #[test]
    fn a_posix_key_is_the_path_below_the_library() {
        let comic = Some("Comic A".to_string());
        assert_eq!(posix("/lib", "/lib/Comic A"), comic);
        assert_eq!(posix("/lib/", "/lib/Comic A"), comic);
        assert_eq!(posix("/lib", "/lib//Comic A/"), comic);
        assert_eq!(
            posix("/lib", "/lib/Comic A/Chapter 1.cbz").as_deref(),
            Some("Comic A/Chapter 1.cbz")
        );
        // A library at the root of the filesystem.
        assert_eq!(posix("/", "/Comic A"), comic);
        // The folder has to match exactly, name by name.
        assert_eq!(posix("/lib", "/lib2/Comic A"), None);
        assert_eq!(posix("/lib2", "/lib/Comic A"), None);
        assert_eq!(posix("/lib", "/Lib/Comic A"), None);
        assert_eq!(posix("/lib", "lib/Comic A"), None);
        assert_eq!(posix("/lib", "//lib/Comic A"), None);
        assert_eq!(posix("/lib/deep", "/lib"), None);
    }

    #[test]
    fn a_windows_key_uses_slashes_and_ignores_the_case_of_the_library_only() {
        let chapter = Some("Comic A/Chapter 1.cbz".to_string());
        assert_eq!(
            windows("C:\\Lib", "C:\\Lib\\Comic A\\Chapter 1.cbz"),
            chapter
        );
        assert_eq!(
            windows("C:\\Lib\\", "C:\\Lib\\Comic A\\Chapter 1.cbz"),
            chapter
        );
        assert_eq!(windows("C:\\Lib", "c:/lib/Comic A/Chapter 1.cbz"), chapter);
        assert_eq!(windows("C:/Lib", "C:/Lib\\Comic A\\Chapter 1.cbz"), chapter);
        assert_eq!(
            windows("C:\\Lib", "C:\\Lib\\comic a").as_deref(),
            Some("comic a")
        );
        assert_eq!(windows("C:\\Lib", "D:\\Lib\\Comic A"), None);
        assert_eq!(windows("C:\\Lib", "C:\\Lib2\\Comic A"), None);
        // A whole drive, and the current folder of one.
        assert_eq!(windows("D:\\", "D:\\Comic A\\Chapter 1.cbz"), chapter);
        assert_eq!(windows("D:", "D:Comic A\\Chapter 1.cbz"), chapter);
        assert_eq!(windows("D:", "D:\\Comic A"), None);
        // Network shares.
        assert_eq!(
            windows("\\\\nas\\Comics", "\\\\NAS\\Comics\\Comic A\\Chapter 1.cbz"),
            chapter
        );
        assert_eq!(windows("\\\\nas\\Comics", "\\nas\\Comics\\Comic A"), None);
    }

    #[test]
    fn the_library_itself_and_steps_out_of_it_have_no_key() {
        assert_eq!(posix("/lib", "/lib"), None);
        assert_eq!(posix("/lib", "/lib/"), None);
        assert_eq!(posix("/", "/"), None);
        assert_eq!(windows("C:\\Lib", "c:\\lib\\"), None);
        assert_eq!(posix("/lib", "/lib/../secret"), None);
        assert_eq!(posix("/lib", "/lib/Comic A/./Chapter 1"), None);
        assert_eq!(windows("C:\\Lib", "C:\\Lib\\Comic A\\..\\..\\x"), None);
        assert_eq!(posix("/lib", ""), None);
        assert_eq!(LibraryRoot::new(""), None);
        assert!(
            root("/lib", PathStyle::Posix)
                .require_key("/other/Comic A")
                .is_err()
        );
    }

    #[test]
    fn a_backslash_is_part_of_the_name_outside_windows() {
        let library = root("/lib", PathStyle::Posix);
        let comic = library.key_of("/lib/AC\\DC").expect("key");
        assert_eq!(comic.as_str(), "AC\\DC");
        assert_eq!(library.path_of(&comic), "/lib/AC\\DC");
        let chapter = library.key_of("/lib/AC\\DC/K:\\1.cbz").expect("key");
        assert_eq!(chapter.below(&comic), Some("K:\\1.cbz"));
        assert_eq!(library.path_of(&chapter), "/lib/AC\\DC/K:\\1.cbz");
    }

    #[test]
    fn the_style_of_a_recorded_folder_shows_in_its_looks() {
        for path in [
            "C:\\Lib",
            "c:/Lib",
            "D:\\",
            "D:",
            "\\\\nas\\Comics",
            "//nas/Comics",
        ] {
            assert_eq!(PathStyle::of(path), Some(PathStyle::Windows), "{path}");
        }
        for path in ["/", "/home/me/Comics", "/C:\\Lib"] {
            assert_eq!(PathStyle::of(path), Some(PathStyle::Posix), "{path}");
        }
        for path in [
            "",
            "Comics",
            "Comic A/Chapter 1",
            "Re:Zero",
            "C:Lib",
            "\\Lib",
        ] {
            assert_eq!(PathStyle::of(path), None, "{path}");
        }

        use PathStyle::{Posix, Windows};
        assert_eq!(LibraryRoot::recorded_style("D:\\Komik", Posix), Windows);
        assert_eq!(LibraryRoot::recorded_style("/home/me", Posix), Posix);
        assert_eq!(LibraryRoot::recorded_style("Komik", Posix), Posix);
        // `\Komik` typed as `/Komik` on Windows, where the listing went on
        // with backslashes.
        assert_eq!(LibraryRoot::recorded_style("/Komik", Windows), Windows);
        assert_eq!(
            windows("/Komik", "/Komik\\Comic A").as_deref(),
            Some("Comic A")
        );
    }

    #[test]
    fn a_path_is_the_library_as_configured_plus_the_names() {
        let path = |library, style, text| root(library, style).path_of(&key(text));
        use PathStyle::{Posix, Windows};
        assert_eq!(path("/lib", Posix, "A/1.cbz"), "/lib/A/1.cbz");
        assert_eq!(path("/lib/", Posix, "A/1.cbz"), "/lib/A/1.cbz");
        assert_eq!(path("/", Posix, "A/1.cbz"), "/A/1.cbz");
        assert_eq!(path("C:\\Lib", Windows, "A/1.cbz"), "C:\\Lib\\A\\1.cbz");
        assert_eq!(path("C:/Lib", Windows, "A/1.cbz"), "C:/Lib\\A\\1.cbz");
        assert_eq!(path("D:\\", Windows, "A/1.cbz"), "D:\\A\\1.cbz");
        assert_eq!(path("D:", Windows, "A/1.cbz"), "D:A\\1.cbz");
        assert_eq!(
            path("\\\\nas\\C", Windows, "A/1.cbz"),
            "\\\\nas\\C\\A\\1.cbz"
        );
        // Names that look absolute stay inside the library.
        assert_eq!(path("C:\\Lib", Windows, "K:/1.cbz"), "C:\\Lib\\K:\\1.cbz");
        assert_eq!(path("/lib", Posix, "/etc/passwd"), "/lib/etc/passwd");
    }

    #[test]
    fn every_path_the_listing_yields_comes_back_byte_for_byte() {
        let temp = tempfile::tempdir().expect("tempdir");
        let library = temp.path().join("library");
        let comic = library.join("Comic é 漫画");
        std::fs::create_dir_all(comic.join("Chapter 1")).expect("chapter");
        std::fs::write(comic.join("Chapter 1").join("001.png"), b"").expect("page");
        std::fs::write(library.join("..One Shot...cbz"), b"").expect("archive");
        #[cfg(unix)]
        std::fs::create_dir_all(library.join("back\\slash").join("C:\\1")).expect("odd names");

        let plain = library.to_string_lossy().to_string();
        let separator = std::path::MAIN_SEPARATOR;
        for spelling in [
            plain.clone(),
            format!("{plain}{separator}"),
            format!("{plain}{separator}{separator}"),
            format!("{plain}/"),
        ] {
            let root = LibraryRoot::new(spelling.clone()).expect("root");
            let mut seen = 0;
            for comic in library_entries(Path::new(&spelling)) {
                for entry in WalkDir::new(comic) {
                    let path = entry.expect("entry").into_path();
                    let path = path.to_string_lossy();
                    let key = root.key_of(&path).expect("key");
                    assert_eq!(root.path_of(&key), path, "library {spelling:?}");
                    seen += 1;
                }
            }
            assert!(seen >= 4);
        }
    }

    #[test]
    fn keys_of_a_renamed_comic_follow_it() {
        let (old, new) = (key("Old Title"), key("New Title"));
        assert_eq!(old.rebased(&old, &new), Some(new.clone()));
        assert_eq!(
            key("Old Title/Vol 1/2.cbz").rebased(&old, &new),
            Some(key("New Title/Vol 1/2.cbz"))
        );
        assert_eq!(key("Old Title 2/1.cbz").rebased(&old, &new), None);
        assert_eq!(key("Old").rebased(&old, &new), None);
        assert_eq!(key("Old Title/1.cbz").below(&old), Some("1.cbz"));
        assert_eq!(old.below(&old), Some(""));
    }

    #[test]
    fn a_folder_is_the_same_however_it_is_written() {
        let library = root("/mnt/lib", PathStyle::Posix);
        assert!(library.is_same_folder("/mnt/lib/"));
        assert!(!library.is_same_folder("/mnt/lib2"));
        assert!(!library.is_same_folder("/mnt"));
        assert!(!library.is_same_folder("/mnt/lib/Comic"));
        assert!(root("C:\\Lib", PathStyle::Windows).is_same_folder("c:/lib/"));
        assert_eq!(library.depth(), 2);
        assert_eq!(root("/", PathStyle::Posix).depth(), 0);
        assert_eq!(root("C:\\Lib", PathStyle::Windows).depth(), 1);
    }
}
