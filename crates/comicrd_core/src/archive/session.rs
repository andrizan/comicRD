//! Archives without cheap access to one page, extracted once and served from
//! disk: RAR, 7z and tar.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::archive::natural_sort::natural_compare;
use crate::archive::page_source::PageCache;
use crate::archive::{
    archive_image_bytes, archive_image_entries, extract_images_in_one_pass, is_rar_archive,
};

/// One extracted chapter: `entries` (archive names, list order)
/// and `files` (extracted paths) are parallel. Served from disk until the
/// page source is evicted or the reader closes.
#[derive(Clone)]
pub(crate) struct ExtractSession {
    /// The archive the pages came from (see `CachedSource`).
    source_path: String,
    pub(super) dir: PathBuf,
    pub(crate) entries: Arc<Vec<String>>,
    pub(crate) files: Arc<Vec<PathBuf>>,
}

/// Disk file name for one extracted session entry. The index prefix keeps
/// entries unique (archives may repeat bare names across folders) and
/// preserves list order under natural sort; the original extension is kept
/// because the picture's format is guessed from it first.
fn session_file_name(index: usize, entry: &str) -> String {
    // Split by hand: entries are archive names, not paths of this system, and
    // on Windows `Path` would drop a leading "a:" as a drive.
    let base = entry.rsplit(['/', '\\']).next().unwrap_or("");
    let base = if base.is_empty() {
        "page".to_string()
    } else {
        base.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_")
    };
    format!("{index:05}-{base}")
}

/// Extract every entry into `dir`, returning paths in entry order.
/// A failed entry removes the half-written dir so retries start clean.
/// `extract_one` is a parameter (not hardcoded to unrar) so the lifecycle
/// is unit-testable with a fake extractor; production passes
/// `archive_image_bytes`.
fn extract_entries(
    entries: &[String],
    extract_one: impl Fn(&str) -> Result<Vec<u8>, String>,
    dir: &Path,
) -> Result<Vec<PathBuf>, String> {
    if let Err(e) = fs::create_dir_all(dir) {
        return Err(format!("failed creating session dir: {e}"));
    }
    let mut files = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let bytes = extract_one(entry).inspect_err(|_| {
            let _ = fs::remove_dir_all(dir);
        })?;
        let path = dir.join(session_file_name(index, entry));
        if let Err(e) = fs::write(&path, &bytes) {
            let _ = fs::remove_dir_all(dir);
            return Err(format!("failed writing session file: {e}"));
        }
        files.push(path);
    }
    Ok(files)
}

/// Extracts a 7z/cb7 or tar/cbt chapter into `dir` in one pass (solid 7z
/// blocks and tar only read front to back), then renames the files into
/// page order. Returns the natural-sorted entry names and their files; a
/// failure removes the half-written dir so retries start clean.
fn extract_session_in_one_pass(
    source_path: &Path,
    dir: &Path,
) -> Result<(Vec<String>, Vec<PathBuf>), String> {
    if let Err(e) = fs::create_dir_all(dir) {
        return Err(format!("failed creating session dir: {e}"));
    }
    let result = (|| {
        let mut written = extract_images_in_one_pass(source_path, dir)?;
        written.sort_by(|a, b| natural_compare(&a.0, &b.0));
        let mut entries = Vec::with_capacity(written.len());
        let mut files = Vec::with_capacity(written.len());
        for (index, (name, temp)) in written.into_iter().enumerate() {
            let path = dir.join(session_file_name(index, &name));
            fs::rename(&temp, &path).map_err(|e| format!("failed naming session file: {e}"))?;
            entries.push(name);
            files.push(path);
        }
        Ok((entries, files))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(dir);
    }
    result
}

/// Session for one rar/cbr, 7z/cb7 or tar/cbt chapter, extracted once and
/// served from disk.
/// Slow work (listing, decompress, file writes) runs outside the cache lock,
/// which only guards the map check/insert; a lock of the chapter's own keeps
/// the extraction to one request. Never call under the DB mutex.
pub(crate) fn ensure_session(
    cache: &PageCache,
    chapter_id: i64,
    source_path: &str,
) -> Result<Arc<ExtractSession>, String> {
    let is_ours = |session: &Arc<ExtractSession>| session.source_path == source_path;
    if let Some(session) = cache.live_session(chapter_id)?.filter(is_ours) {
        return Ok(session);
    }
    // One extraction per chapter at a time. Requests for two pages of a
    // chapter without a session (its page list came from the database, or
    // the LRU dropped its session) used to extract side by side into the same
    // dir, and the one that finished second deleted it, the first one's
    // files included.
    let setup = cache.session_setup(chapter_id)?;
    let session = match setup.lock() {
        Ok(_extracting) => match cache.live_session(chapter_id) {
            // Whoever held the lock before us left the session behind.
            Ok(Some(session)) if is_ours(&session) => Ok(session),
            Ok(_) => extract_session(cache, chapter_id, source_path),
            Err(error) => Err(error),
        },
        Err(_) => Err("session setup lock poisoned".to_string()),
    };
    cache.release_session_setup(chapter_id, &setup);
    session
}

/// Extracts a chapter into its session dir and registers the session. Only
/// called with the chapter's setup lock held (see `ensure_session`).
fn extract_session(
    cache: &PageCache,
    chapter_id: i64,
    source_path: &str,
) -> Result<Arc<ExtractSession>, String> {
    let base = cache.session_base.clone();
    let _ = fs::create_dir_all(&base);
    let dir = base.join(format!("chapter-{chapter_id}"));
    // Stale leftovers (crash between extract and evict, or an evicted
    // session re-opened) must not mix with fresh files.
    let _ = fs::remove_dir_all(&dir);
    let (entries, files) = if is_rar_archive(Path::new(source_path)) {
        let entries = archive_image_entries(Path::new(source_path))?;
        let files = extract_entries(
            &entries,
            |name| archive_image_bytes(Path::new(source_path), name),
            &dir,
        )?;
        (entries, files)
    } else {
        extract_session_in_one_pass(Path::new(source_path), &dir)?
    };
    let session = Arc::new(ExtractSession {
        source_path: source_path.to_string(),
        dir,
        entries: Arc::new(entries),
        files: Arc::new(files),
    });
    cache.remember_session(chapter_id, Arc::clone(&session))?;
    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_file_name_is_indexed_and_safe() {
        // Index prefix keeps entries unique and list-ordered; extension
        // survives for mime probing; separators and Windows-illegal chars
        // are neutralized.
        assert_eq!(session_file_name(0, "2.png"), "00000-2.png");
        assert_eq!(session_file_name(12, "sub/dir/10.JPG"), "00012-10.JPG");
        assert_eq!(session_file_name(12, r"sub\dir\10.JPG"), "00012-10.JPG");
        assert_eq!(session_file_name(3, "a:b*c?.png"), "00003-a_b_c_.png");
        assert_eq!(session_file_name(0, ""), "00000-page");
    }

    #[test]
    fn extract_entries_writes_entries_in_order() {
        let temp = tempfile::tempdir().expect("tempdir");
        let dir = temp.path().join("session");
        let entries = vec![
            "sub/2.png".to_string(),
            "10.png".to_string(),
            "anim.gif".to_string(),
        ];
        let files = extract_entries(
            &entries,
            |name| Ok(format!("bytes-of-{name}").into_bytes()),
            &dir,
        )
        .expect("extract");
        assert_eq!(files.len(), 3);
        // Order follows the entry list (archive order), not the sort.
        assert_eq!(files[0].file_name().unwrap(), "00000-2.png");
        assert_eq!(files[1].file_name().unwrap(), "00001-10.png");
        assert_eq!(files[2].file_name().unwrap(), "00002-anim.gif");
        for (entry, path) in entries.iter().zip(files.iter()) {
            assert_eq!(
                std::fs::read(path).expect("read session file"),
                format!("bytes-of-{entry}").into_bytes()
            );
        }
    }

    #[test]
    fn extract_entries_failure_removes_half_written_dir() {
        let temp = tempfile::tempdir().expect("tempdir");
        let dir = temp.path().join("session");
        let entries = vec!["ok.png".to_string(), "bad.png".to_string()];
        let result = extract_entries(
            &entries,
            |name| {
                if name == "bad.png" {
                    Err("boom".to_string())
                } else {
                    Ok(vec![1, 2, 3])
                }
            },
            &dir,
        );
        assert!(result.is_err());
        assert!(!dir.exists(), "half-written session dir must be gone");
    }
}
