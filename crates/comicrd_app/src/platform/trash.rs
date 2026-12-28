//! The system's trash.

use std::path::Path;

/// Moves a file or folder to the trash, where the user can get it back from.
///
/// Never deletes for good: where there is no trash to move it to, such as on
/// most network shares, it stays and the answer says why.
pub fn move_to_trash(path: &Path) -> Result<(), String> {
    // The app's tests delete comics of their own, which have no business in
    // the trash of whoever runs them.
    #[cfg(test)]
    return tests::take_away(path);
    #[cfg(not(test))]
    system::move_to_trash(path)
}

/// The trash as <https://specifications.freedesktop.org/trash-spec/latest/>
/// has it: a folder with the files and, beside them, a note on each that says
/// where it was.
#[cfg(target_os = "linux")]
mod system {
    use std::{
        ffi::{OsStr, OsString},
        fs::{self, DirBuilder, File},
        io::{self, ErrorKind, Write as _},
        os::unix::{
            ffi::{OsStrExt as _, OsStringExt as _},
            fs::{DirBuilderExt as _, MetadataExt as _},
        },
        path::{Path, PathBuf},
    };

    /// The longest file name Linux file systems take, in bytes.
    const NAME_MAX: usize = 255;
    const NOTE: &str = ".trashinfo";

    pub(super) fn move_to_trash(path: &Path) -> Result<(), String> {
        let home = home_trash().ok_or("there is no home folder")?;
        let mounts = fs::read("/proc/self/mountinfo").map_err(|e| e.to_string())?;
        put(path, &home, &mounts).map_err(|e| e.to_string())
    }

    fn home_trash() -> Option<PathBuf> {
        let absolute = |name| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        let data = absolute("XDG_DATA_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".local/share")))?;
        Some(data.join("Trash"))
    }

    /// Only ever renames. Another file system has a trash of its own at its
    /// top, so nothing is copied, however large.
    pub(super) fn put(path: &Path, home: &Path, mounts: &[u8]) -> io::Result<()> {
        // Where it really is: the way there may lead through links.
        let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
        let path = path
            .parent()
            .ok_or(ErrorKind::InvalidInput)?
            .canonicalize()?
            .join(name);
        let device = fs::symlink_metadata(&path)?.dev();
        make_private(home)?;
        if fs::metadata(home)?.dev() == device {
            return put_into(home, &path, &path);
        }
        let top = mount_of(&path, mounts).ok_or(ErrorKind::NotFound)?;
        let trash = trash_at(&top)?;
        let below = path.strip_prefix(&top).unwrap_or(&path);
        put_into(&trash, &path, below)
    }

    /// The trash of the file system mounted at `top`: the one its
    /// administrator set up for everybody, else one for this user alone.
    fn trash_at(top: &Path) -> io::Result<PathBuf> {
        const STICKY: u32 = 0o1000;
        let user = fs::metadata("/proc/self")?.uid();
        let shared = top.join(".Trash");
        let trash = match fs::symlink_metadata(&shared) {
            Ok(found) if found.is_dir() && found.mode() & STICKY != 0 => {
                shared.join(user.to_string())
            }
            _ => top.join(format!(".Trash-{user}")),
        };
        make_private(&trash)?;
        // Not somebody else's folder, reached through a link.
        if fs::symlink_metadata(&trash)?.is_dir() {
            Ok(trash)
        } else {
            Err(ErrorKind::NotADirectory.into())
        }
    }

    fn make_private(folder: &Path) -> io::Result<()> {
        DirBuilder::new().recursive(true).mode(0o700).create(folder)
    }

    /// The note is written first: creating it is what claims the name.
    fn put_into(trash: &Path, path: &Path, noted: &Path) -> io::Result<()> {
        let (files, notes) = (trash.join("files"), trash.join("info"));
        make_private(&files)?;
        make_private(&notes)?;
        let own_name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
        for attempt in 1..=10_000 {
            let name = name_in_trash(own_name, attempt);
            let target = files.join(&name);
            if fs::symlink_metadata(&target).is_ok() {
                continue;
            }
            let mut note = name;
            note.push(NOTE);
            let note = notes.join(note);
            let mut file = match File::create_new(&note) {
                Ok(file) => file,
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            };
            let moved = write!(
                file,
                "[Trash Info]\nPath={}\nDeletionDate={}\n",
                escaped(noted.as_os_str()),
                jiff::ZonedDateTime::now().strftime("%Y-%m-%dT%H:%M:%S"),
            )
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::rename(path, &target));
            if moved.is_err() {
                let _ = fs::remove_file(&note);
            }
            return moved;
        }
        Err(ErrorKind::AlreadyExists.into())
    }

    /// The name itself, numbered when the trash has it already, and cut when
    /// its note could not be named after it. The note keeps the full one.
    fn name_in_trash(name: &OsStr, attempt: u32) -> OsString {
        let number = match attempt {
            1 => String::new(),
            _ => format!(".{attempt}"),
        };
        let mut name = name.as_bytes().to_vec();
        let room = NAME_MAX - NOTE.len() - number.len();
        if name.len() > room {
            // Not in the middle of a character.
            let cut = (0..=room).rev().find(|&at| name[at] & 0xC0 != 0x80);
            name.truncate(cut.unwrap_or(room));
        }
        name.extend(number.bytes());
        OsString::from_vec(name)
    }

    fn escaped(path: &OsStr) -> String {
        let mut text = String::with_capacity(path.len());
        for &byte in path.as_bytes() {
            if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
                text.push(byte.into());
            } else {
                text.push_str(&format!("%{byte:02X}"));
            }
        }
        text
    }

    /// Where the file system that holds `path` is mounted, from the kernel's
    /// list: the fifth field of each line.
    fn mount_of(path: &Path, mounts: &[u8]) -> Option<PathBuf> {
        mounts
            .split(|&byte| byte == b'\n')
            .filter_map(|line| line.split(|&byte| byte == b' ').nth(4))
            .map(|mount| PathBuf::from(OsString::from_vec(unescaped(mount))))
            .filter(|mount| path.starts_with(mount))
            .max_by_key(|mount| mount.components().count())
    }

    /// The kernel writes a space as `\040`, and so on.
    fn unescaped(field: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(field.len());
        let mut rest = field;
        while let [first, tail @ ..] = rest {
            let octal = tail
                .get(..3)
                .filter(|_| *first == b'\\')
                .and_then(|digits| std::str::from_utf8(digits).ok())
                .and_then(|digits| u8::from_str_radix(digits, 8).ok());
            bytes.push(octal.unwrap_or(*first));
            rest = if octal.is_some() { &tail[3..] } else { tail };
        }
        bytes
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn note(trash: &Path, name: &str) -> String {
            fs::read_to_string(trash.join("info").join(format!("{name}{NOTE}"))).expect("a note")
        }

        #[test]
        fn what_is_deleted_lies_in_the_trash_with_a_note_on_where_it_was() {
            let temp = tempfile::tempdir().expect("a temporary folder");
            let folder = temp.path().canonicalize().expect("its real path");
            let trash = folder.join("Trash");
            let comic = folder.join("Kopi & Café 100%");
            for page in ["first", "second"] {
                fs::create_dir(&comic).expect("a comic");
                fs::write(comic.join("001.png"), page).expect("a page");
                put(&comic, &trash, b"").expect("moved");
                assert!(!comic.exists());
            }
            let page = |name: &str| {
                fs::read_to_string(trash.join("files").join(name).join("001.png")).expect("a page")
            };
            assert_eq!(page("Kopi & Café 100%"), "first");
            assert_eq!(page("Kopi & Café 100%.2"), "second");
            let note = note(&trash, "Kopi & Café 100%");
            let path = format!(
                "Path={}/Kopi%20%26%20Caf%C3%A9%20100%25\n",
                folder.display()
            );
            assert!(
                note.starts_with("[Trash Info]\n") && note.contains(&path),
                "{note}"
            );
            let date = note.lines().nth(2).expect("a date");
            assert_eq!(date.len(), "DeletionDate=2026-12-28T21:00:00".len());
        }

        #[test]
        fn a_name_too_long_for_its_note_is_cut_between_characters() {
            let temp = tempfile::tempdir().expect("a temporary folder");
            let trash = temp.path().join("Trash");
            // 255 bytes, three to a character.
            let long = "漫".repeat(85);
            let comic = temp.path().join(&long);
            fs::write(&comic, "pages").expect("a comic");
            put(&comic, &trash, b"").expect("moved");
            let cut = "漫".repeat(81);
            assert!(trash.join("files").join(&cut).exists());
            assert!(note(&trash, &cut).contains(&"%E6%BC%AB".repeat(85)));
        }

        #[test]
        fn what_cannot_be_moved_leaves_no_note() {
            let temp = tempfile::tempdir().expect("a temporary folder");
            let trash = temp.path().join("Trash");
            assert!(put(&temp.path().join("missing"), &trash, b"").is_err());
            // A folder does not fit into itself.
            assert!(put(temp.path(), &trash, b"").is_err());
            let notes = fs::read_dir(trash.join("info")).expect("the notes");
            assert_eq!(notes.count(), 0);
        }

        #[test]
        fn the_mount_is_the_innermost_one() {
            let mounts = b"22 1 0:20 / / rw - ext4 /dev/a rw\n\
                40 22 8:1 / /run/media/me/My\\040Disk rw - ext4 /dev/b rw\n\
                41 22 8:2 / /run/media rw - tmpfs none rw\n";
            let mount = |path: &str| mount_of(Path::new(path), mounts).expect("a mount");
            assert_eq!(
                mount("/run/media/me/My Disk/Comics/One"),
                Path::new("/run/media/me/My Disk")
            );
            assert_eq!(
                mount("/run/media/me/My Disk 2/One"),
                Path::new("/run/media")
            );
            assert_eq!(mount("/home/me/One"), Path::new("/"));
        }
    }
}

#[cfg(target_os = "windows")]
mod system {
    use std::path::{Path, PathBuf};

    use windows::Win32::{
        Foundation::E_ABORT,
        System::Com::{
            CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
        },
        UI::Shell::{
            FOF_NO_UI, FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation,
            IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
            IShellItem, SHCreateItemFromParsingName, TSF_DELETE_RECYCLE_IF_POSSIBLE,
        },
    };
    use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, Result, implement};

    pub(super) fn move_to_trash(path: &Path) -> std::result::Result<(), String> {
        // The shell takes nothing but backslashes.
        let path: PathBuf = path.components().collect();
        // On a thread of its own, because the shell wants one set up its way.
        std::thread::spawn(move || recycle(&path).map_err(|error| error.message().to_string()))
            .join()
            .unwrap_or_else(|_| Err("the Recycle Bin did not answer".to_string()))
    }

    fn recycle(path: &Path) -> Result<()> {
        // SAFETY: COM is set up on this thread before anything uses it, and
        // everything that does is gone again when it is shut down.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let result = recycle_with_shell(path);
            CoUninitialize();
            result
        }
    }

    /// # Safety
    ///
    /// COM has to be set up on this thread.
    unsafe fn recycle_with_shell(path: &Path) -> Result<()> {
        // SAFETY: plain COM calls with arguments that outlive them.
        unsafe {
            let shell: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            shell.SetOperationFlags(
                FOF_NO_UI | FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD | FOFX_EARLYFAILURE,
            )?;
            let item: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
            let guard: IFileOperationProgressSink = OnlyRecycle.into();
            shell.DeleteItem(&item, &guard)?;
            shell.PerformOperations()?;
            if shell.GetAnyOperationsAborted()?.as_bool() {
                return Err(windows::core::Error::new(
                    E_ABORT,
                    "there is no Recycle Bin for it",
                ));
            }
            Ok(())
        }
    }

    /// Stops the shell from deleting for good what the Recycle Bin does not
    /// take. Without asking, that is what it does on a network share.
    #[implement(IFileOperationProgressSink)]
    struct OnlyRecycle;

    #[allow(non_snake_case)]
    impl IFileOperationProgressSink_Impl for OnlyRecycle_Impl {
        fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
                return Err(E_ABORT.into());
            }
            Ok(())
        }

        fn StartOperations(&self) -> Result<()> {
            Ok(())
        }
        fn FinishOperations(&self, _: HRESULT) -> Result<()> {
            Ok(())
        }
        fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostRenameItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> Result<()> {
            Ok(())
        }
        fn PostMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> Result<()> {
            Ok(())
        }
        fn PostCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PostDeleteItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostNewItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: &PCWSTR,
            _: u32,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> Result<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> Result<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> Result<()> {
            Ok(())
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::path::Path;

    use objc2_foundation::{NSFileManager, NSString, NSURL};

    pub(super) fn move_to_trash(path: &Path) -> Result<(), String> {
        let path = path.to_str().ok_or("its name is not valid text")?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|error| error.localizedDescription().to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    /// Stands in for the trash while the app's tests run.
    pub(super) fn take_away(path: &Path) -> Result<(), String> {
        if path.is_dir() {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        }
        .map_err(|error| error.to_string())
    }

    /// The real thing, on every system, but only where the trash is nobody's.
    #[test]
    fn the_system_takes_folders_and_files() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let temp = tempfile::tempdir().expect("a temporary folder");
        let comic = temp.path().join("Café 漫画 100%");
        let archive = temp.path().join("One.cbz");
        fs::create_dir(&comic).expect("a comic");
        fs::write(comic.join("001.png"), "a page").expect("a page");
        fs::write(&archive, "pages").expect("an archive");
        for path in [&comic, &archive] {
            super::system::move_to_trash(path).expect("moved to the trash");
            assert!(!path.exists());
        }
    }
}
