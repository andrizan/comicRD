//! The layering rules of the Rust app that the compiler cannot enforce.
//!
//! Crate boundaries are enforced by cargo; these are the rules inside
//! `comicrd_app` and the two manifests that must stay bare. See
//! `docs/gpui/architecture.md`, section 3.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// One broken rule: where and what.
#[derive(Debug, PartialEq, Eq)]
pub struct Violation {
    pub file: String,
    pub line: usize,
    pub rule: &'static str,
}

/// Checks one source file of `comicrd_app`. `file` is relative to its `src`,
/// with `/` separators.
pub fn check_app_source(file: &str, source: &str) -> Vec<Violation> {
    let feature = file
        .strip_prefix("features/")
        .and_then(|rest| rest.split('/').next())
        .map(|name| name.trim_end_matches(".rs"));
    // The tests run the app on the real core.
    let may_name_core = ["services/", "bench/", "tests/"]
        .iter()
        .any(|folder| file.starts_with(folder))
        || file == "bootstrap.rs";
    let may_name_os = file.starts_with("platform/");

    let mut found = Vec::new();
    for (index, line) in source.lines().enumerate() {
        // Comments may name anything.
        let code = line.split("//").next().unwrap_or_default();
        let mut report = |rule| {
            found.push(Violation {
                file: file.to_string(),
                line: index + 1,
                rule,
            });
        };
        if !may_name_core && names_the_core(code) {
            report("only services/ talks to comicrd_core");
        }
        if !may_name_os && names_an_os(code) {
            report("OS-specific code lives in platform/");
        }
        if let Some(own) = feature
            && other_features(code).any(|other| other != own)
        {
            report("a feature must not import another feature");
        }
    }
    found
}

/// Whether a line uses the crate. Its name alone, as in a log filter, is fine.
fn names_the_core(code: &str) -> bool {
    code.contains("comicrd_core::") || code.contains("use comicrd_core")
}

fn names_an_os(code: &str) -> bool {
    ["target_os", "target_family", "cfg(windows)", "cfg(unix)"]
        .iter()
        .any(|needle| code.contains(needle))
}

/// The feature names a line refers to through `features::<name>`.
fn other_features(code: &str) -> impl Iterator<Item = &str> {
    code.split("features::").skip(1).filter_map(|rest| {
        let name: &str = rest
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .next()?;
        // `features::{a, b}` and re-exports of the module itself say nothing.
        (!name.is_empty()).then_some(name)
    })
}

/// A manifest that must not gain dependencies it has no business with.
pub fn check_manifest(crate_name: &str, manifest: &str) -> Vec<Violation> {
    let forbidden: &[&str] = match crate_name {
        // Pure logic: nothing at all, tests included.
        "comicrd_reader" => &["[dependencies", "[dev-dependencies", "[build-dependencies"],
        // The design system knows no comics and no app state.
        "comicrd_ui" => &["comicrd_core", "comicrd_reader", "comicrd_app"],
        _ => &[],
    };
    let mut found = Vec::new();
    for (index, line) in manifest.lines().enumerate() {
        let code = line.split('#').next().unwrap_or_default();
        if forbidden.iter().any(|needle| code.contains(needle)) {
            found.push(Violation {
                file: format!("crates/{crate_name}/Cargo.toml"),
                line: index + 1,
                rule: match crate_name {
                    "comicrd_reader" => "comicrd_reader has no dependencies",
                    _ => "comicrd_ui depends on the UI kit only",
                },
            });
        }
    }
    found
}

/// Every rule over the workspace at `root`.
pub fn check_workspace(root: &Path) -> Result<Vec<Violation>, String> {
    let mut found = Vec::new();
    let app_src = root.join("crates/comicrd_app/src");
    for path in rust_files(&app_src)? {
        let relative = path
            .strip_prefix(&app_src)
            .map_err(|error| error.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        let source = read(&path)?;
        found.extend(
            check_app_source(&relative, &source)
                .into_iter()
                .map(|v| Violation {
                    file: format!("crates/comicrd_app/src/{}", v.file),
                    ..v
                }),
        );
    }
    for crate_name in ["comicrd_reader", "comicrd_ui"] {
        let manifest = read(&root.join("crates").join(crate_name).join("Cargo.toml"))?;
        found.extend(check_manifest(crate_name, &manifest));
    }
    Ok(found)
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn rust_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries = fs::read_dir(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        for entry in entries {
            let path = entry.map_err(|error| error.to_string())?.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(file: &str, source: &str) -> Vec<&'static str> {
        check_app_source(file, source)
            .into_iter()
            .map(|violation| violation.rule)
            .collect()
    }

    #[test]
    fn a_feature_may_use_itself_and_services_but_no_other_feature() {
        let own =
            "use crate::features::library::store::LibraryStore;\nuse crate::services::Backend;";
        assert!(rules("features/library/view.rs", own).is_empty());
        assert_eq!(
            rules(
                "features/library/view.rs",
                "use crate::features::comic::ComicStore;"
            ),
            ["a feature must not import another feature"]
        );
        // The shell wires features together; that is its job.
        assert!(rules("shell/view.rs", "use crate::features::comic::ComicView;").is_empty());
    }

    #[test]
    fn only_services_name_the_core() {
        for file in ["services/backend.rs", "tests/support.rs", "bootstrap.rs"] {
            assert!(
                rules(file, "use comicrd_core::ComicRdCore;").is_empty(),
                "{file}"
            );
        }
        assert_eq!(rules("main.rs", "use comicrd_core::ComicRdCore;").len(), 1);
        assert_eq!(rules("main.rs", "use comicrd_core as core;").len(), 1);
        assert!(rules("platform/log.rs", "\"warn,comicrd_core=info\"").is_empty());
        assert_eq!(
            rules(
                "features/comic/store.rs",
                "let core: comicrd_core::ComicRdCore;"
            ),
            ["only services/ talks to comicrd_core"]
        );
        assert_eq!(
            rules("shell/sidebar.rs", "use comicrd_core::RawComic;"),
            ["only services/ talks to comicrd_core"]
        );
    }

    #[test]
    fn os_specific_code_stays_in_platform() {
        assert!(rules("platform/paths.rs", "#[cfg(target_os = \"windows\")]").is_empty());
        assert_eq!(
            rules(
                "features/update/installer.rs",
                "if cfg!(target_os = \"windows\") {}"
            ),
            ["OS-specific code lives in platform/"]
        );
        assert_eq!(
            rules("shell/title_bar.rs", "#[cfg(windows)]"),
            ["OS-specific code lives in platform/"]
        );
    }

    #[test]
    fn comments_are_left_alone() {
        assert!(
            rules(
                "features/comic/view.rs",
                "// not comicrd_core, see features::reader"
            )
            .is_empty()
        );
    }

    #[test]
    fn the_line_of_a_violation_is_reported() {
        let found = check_app_source("features/a/x.rs", "\n\nuse comicrd_core::X;");
        assert_eq!(found[0].line, 3);
    }

    #[test]
    fn bare_manifests_stay_bare() {
        let bare = "[package]\nname = \"comicrd_reader\"\n\n[lints]\nworkspace = true\n";
        assert!(check_manifest("comicrd_reader", bare).is_empty());
        assert_eq!(
            check_manifest("comicrd_reader", "[dev-dependencies]\nproptest = \"1\"\n").len(),
            1
        );
        assert!(
            check_manifest(
                "comicrd_ui",
                "[dependencies]\ngpui-kit = { workspace = true }\n"
            )
            .is_empty()
        );
        assert_eq!(
            check_manifest(
                "comicrd_ui",
                "comicrd_core = { path = \"../comicrd_core\" }\n"
            )
            .len(),
            1
        );
    }
}
