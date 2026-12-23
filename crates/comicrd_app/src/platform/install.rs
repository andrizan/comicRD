//! How this copy of the app came to be on the machine.

use std::path::Path;

/// Whether the Windows installer put it here. Only such a copy can be updated
/// by running the next installer; a portable one, and every copy on another
/// system, is replaced by hand.
pub fn was_installed() -> bool {
    cfg!(target_os = "windows")
        && std::env::current_exe()
            .ok()
            .and_then(|exe| Some(has_uninstaller(exe.parent()?)))
            .unwrap_or(false)
}

/// Inno Setup leaves its uninstaller, `unins000.exe`, next to the app.
fn has_uninstaller(folder: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        name.strip_prefix("unins")
            .and_then(|rest| rest.strip_suffix(".exe"))
            .is_some_and(|digits| {
                digits.len() == 3 && digits.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

#[cfg(test)]
mod tests {
    use super::has_uninstaller;

    #[test]
    fn the_uninstaller_tells_an_installed_copy_from_a_portable_one() {
        let temp = tempfile::tempdir().unwrap();
        assert!(!has_uninstaller(temp.path()));
        std::fs::write(temp.path().join("uninstall.exe"), b"").unwrap();
        assert!(!has_uninstaller(temp.path()));
        std::fs::write(temp.path().join("Unins000.exe"), b"").unwrap();
        assert!(has_uninstaller(temp.path()));
        assert!(!has_uninstaller(&temp.path().join("missing")));
    }
}
