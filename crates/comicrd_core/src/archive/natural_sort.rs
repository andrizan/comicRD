//! The order of chapters and pages: `2` before `10`.

use std::path::{Path, PathBuf};

/// Name used for natural sorting of chapter entries. Archives sort by their
/// file stem so the `.cbz`/`.cbr` extension does not influence ordering
/// (e.g. "Chapter 06.5.cbz" must come after "Chapter 06.cbz").
fn sort_name(path: &Path) -> String {
    if path.is_dir() {
        return path
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("")
            .to_string();
    }
    path.file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_string()
}

/// Natural ("Chapter 2" < "Chapter 10"), case-insensitive ordering.
///
/// Allocation-free: digit runs are accumulated into a `u64` as they are
/// walked and other characters are compared through their lowercase
/// iterators, so sorting a large library no longer allocates two strings
/// per compared character.
pub(crate) fn natural_compare(a: &str, b: &str) -> std::cmp::Ordering {
    let mut a_chars = a.chars().peekable();
    let mut b_chars = b.chars().peekable();
    loop {
        match (a_chars.peek().copied(), b_chars.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ac), Some(bc)) => {
                if ac.is_ascii_digit() && bc.is_ascii_digit() {
                    match take_digit_run(&mut a_chars).cmp(&take_digit_run(&mut b_chars)) {
                        std::cmp::Ordering::Equal => continue,
                        other => return other,
                    }
                } else {
                    // Lowercase expansions compared code point by code point:
                    // the same order as comparing the collected strings,
                    // without building them.
                    match ac.to_lowercase().cmp(bc.to_lowercase()) {
                        std::cmp::Ordering::Equal => {
                            a_chars.next();
                            b_chars.next();
                            continue;
                        }
                        other => return other,
                    }
                }
            }
        }
    }
}

/// Consume a run of ASCII digits as a number. A run that overflows `u64`
/// yields 0, matching the old `parse().unwrap_or(0)`.
fn take_digit_run(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> u64 {
    let mut value = Some(0u64);
    while let Some(c) = chars.next_if(|c| c.is_ascii_digit()) {
        value = value
            .and_then(|v| v.checked_mul(10))
            .and_then(|v| v.checked_add(u64::from(c as u8 - b'0')));
    }
    value.unwrap_or(0)
}

/// Natural sort of paths by `sort_name`, computing each key once. The key
/// allocates and stats its path, so per-comparison keys would cost
/// O(n log n) syscalls.
pub(crate) fn sort_paths_naturally(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut keyed: Vec<(String, PathBuf)> = paths
        .into_iter()
        .map(|path| (sort_name(&path), path))
        .collect();
    keyed.sort_by(|a, b| natural_compare(&a.0, &b.0));
    keyed.into_iter().map(|(_, path)| path).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_compare_orders_numbers_correctly() {
        assert_eq!(
            natural_compare("Chapter 2", "Chapter 10"),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            natural_compare("Chapter 10", "Chapter 2"),
            std::cmp::Ordering::Greater
        );
        assert_eq!(
            natural_compare("Chapter 5", "Chapter 5"),
            std::cmp::Ordering::Equal
        );
        assert_eq!(
            natural_compare("Chapter 1a", "Chapter 1b"),
            std::cmp::Ordering::Less
        );
    }

    #[test]
    fn natural_compare_orders_decimal_chapters_after_whole_chapters() {
        assert_eq!(
            natural_compare("Chapter 06", "Chapter 06.5"),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            natural_compare("Chapter 06.5", "Chapter 06"),
            std::cmp::Ordering::Greater
        );
        assert_eq!(
            natural_compare("Chapter 46", "Chapter 46.1"),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            natural_compare("Chapter 46.1", "Chapter 46.2"),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            natural_compare("Chapter 46.2", "Chapter 46.10"),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            natural_compare("Chapter 06.5", "Chapter 07"),
            std::cmp::Ordering::Less
        );
    }

    #[test]
    fn natural_compare_is_case_insensitive_and_treats_overflowing_numbers_as_zero() {
        assert_eq!(natural_compare("Ä", "ä"), std::cmp::Ordering::Equal);
        assert_eq!(
            natural_compare("CHAPTER 2", "chapter 10"),
            std::cmp::Ordering::Less
        );
        assert_eq!(
            natural_compare("Chapter 010", "Chapter 10"),
            std::cmp::Ordering::Equal
        );
        // Runs past u64 parse as 0 (the old `parse().unwrap_or(0)`).
        assert_eq!(
            natural_compare("99999999999999999999999", "1"),
            std::cmp::Ordering::Less
        );
        assert_eq!(natural_compare("abc", "abcd"), std::cmp::Ordering::Less);
        assert_eq!(natural_compare("", ""), std::cmp::Ordering::Equal);
    }

    #[test]
    fn sort_paths_naturally_orders_dirs_and_archives_by_stem() {
        let temp = tempfile::tempdir().expect("tempdir");
        let names = ["Chapter 10", "Chapter 2", "Chapter 06.5.cbz", "Chapter 06"];
        let mut paths = Vec::new();
        for name in names {
            let path = temp.path().join(name);
            if name.ends_with(".cbz") {
                std::fs::write(&path, b"").expect("archive");
            } else {
                std::fs::create_dir_all(&path).expect("dir");
            }
            paths.push(path);
        }

        let sorted: Vec<String> = sort_paths_naturally(paths)
            .into_iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(
            sorted,
            ["Chapter 2", "Chapter 06", "Chapter 06.5.cbz", "Chapter 10"]
        );
    }

    #[test]
    fn sort_name_uses_stem_for_archives_and_name_for_dirs() {
        let temp = tempfile::tempdir().expect("tempdir");
        let archive = temp.path().join("Chapter 06.5.cbz");
        std::fs::write(&archive, b"").expect("archive");
        let dir = temp.path().join("Chapter 07");
        std::fs::create_dir_all(&dir).expect("dir");
        assert_eq!(sort_name(&archive), "Chapter 06.5");
        assert_eq!(sort_name(&dir), "Chapter 07");
    }
}
