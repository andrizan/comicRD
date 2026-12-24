//! Whether the library folder can be read.

use std::path::Path;

use crate::ComicRdCore;
use crate::model::LibrarySourceStatus;
use crate::settings::get_library_source_setting;

impl ComicRdCore {
    pub fn check_library_source(&self) -> Result<LibrarySourceStatus, String> {
        // The database is free again before the disk is asked: one that sleeps
        // takes seconds to answer.
        let path = get_library_source_setting(&*self.db()?).unwrap_or_default();
        Ok(library_source_status_for(&path))
    }
}

pub(crate) fn library_source_status_for(path: &str) -> LibrarySourceStatus {
    if path.is_empty() {
        return LibrarySourceStatus {
            configured: false,
            path: String::new(),
            exists: false,
            is_dir: false,
            readable: false,
            error: None,
        };
    }
    let p = Path::new(path);
    let exists = p.exists();
    let is_dir = exists && p.is_dir();
    let readable = is_dir && p.read_dir().is_ok();
    let error = if !exists {
        Some(format!(
            "path '{path}' not found. On Linux, you may need to mount the partition first."
        ))
    } else if !is_dir {
        Some(format!("path '{path}' exists but is not a directory."))
    } else if !readable {
        Some(format!(
            "path '{path}' is not readable (permission denied)."
        ))
    } else {
        None
    };
    LibrarySourceStatus {
        configured: true,
        path: path.to_string(),
        exists,
        is_dir,
        readable,
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_source_status_for_empty_path_is_unconfigured() {
        let status = library_source_status_for("");
        assert!(!status.configured);
        assert_eq!(status.path, "");
        assert!(!status.exists);
        assert!(!status.is_dir);
        assert!(!status.readable);
        assert!(status.error.is_none());
    }

    #[test]
    fn library_source_status_for_missing_path_reports_error() {
        let status = library_source_status_for("/nonexistent/path/12345");
        assert!(status.configured);
        assert!(!status.exists);
        assert!(!status.is_dir);
        assert!(!status.readable);
        assert!(status.error.is_some());
        assert!(status.error.unwrap().contains("not found"));
    }

    #[test]
    fn library_source_status_for_file_reports_not_dir() {
        let temp = tempfile::tempdir().expect("tempdir");
        let file = temp.path().join("file.txt");
        std::fs::write(&file, "").expect("write");

        let status = library_source_status_for(&file.to_string_lossy());
        assert!(status.configured);
        assert!(status.exists);
        assert!(!status.is_dir);
        assert!(!status.readable);
        assert!(status.error.unwrap().contains("not a directory"));
    }

    #[test]
    fn library_source_status_for_valid_dir_is_readable() {
        let temp = tempfile::tempdir().expect("tempdir");
        let status = library_source_status_for(&temp.path().to_string_lossy());
        assert!(status.configured);
        assert!(status.exists);
        assert!(status.is_dir);
        assert!(status.readable);
        assert!(status.error.is_none());
    }
}
