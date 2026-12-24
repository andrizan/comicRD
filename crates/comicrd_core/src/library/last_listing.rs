//! The listing of the last time: something to show while the disk is read,
//! which takes seconds for a large library on a hard disk that was just
//! switched on.
//!
//! It is a file next to the database and not a table in it. The disk stays the
//! only source for which comics exist: this file is only ever shown until the
//! disk has answered, is not part of a backup and may go missing at any time.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::listing::ListedEntry;

pub(crate) const FILE: &str = "library-list.json";

#[derive(Serialize, Deserialize)]
struct LastListing {
    /// The library folder it is about, as the setting has it.
    library_path: String,
    entries: Vec<ListedEntry>,
}

/// What was listed last in `library_path`. `None` when that is not known:
/// another folder was listed since, or the file is missing or damaged.
pub(crate) fn load(file: &Path, library_path: &str) -> Option<Vec<ListedEntry>> {
    let last: LastListing = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    (last.library_path == library_path).then_some(last.entries)
}

/// Keeps a listing for the next start. Written only when it changed, and never
/// halfway. Not being able to is no error: the next start then waits for the
/// disk.
pub(crate) fn store(file: &Path, library_path: &str, entries: &[ListedEntry]) {
    let last = LastListing {
        library_path: library_path.to_string(),
        entries: entries.to_vec(),
    };
    let Ok(json) = serde_json::to_vec(&last) else {
        return;
    };
    if fs::read(file).is_ok_and(|stored| stored == json) {
        return;
    }
    let staged = file.with_extension("json.new");
    if fs::write(&staged, json).is_ok() {
        let _ = fs::rename(&staged, file);
    }
}
