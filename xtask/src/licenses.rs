//! The licences of everything that is part of the program without being ours:
//! the crates it is built from, the C libraries inside them, the fonts and the
//! icons. Most of them ask that their text travels with the program, so every
//! package carries this file.
//!
//! It is made anew for each package from the crates cargo builds the app from on
//! the system this runs on. A crate whose terms cannot be told is an error, which
//! the test below reports long before a release would.

use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::Value;

use crate::workspace;

pub const FILE_NAME: &str = "THIRD-PARTY-LICENSES.txt";

/// Something the program contains.
struct Component {
    name: String,
    license: String,
    home: String,
    /// The licence texts it brings along.
    texts: Vec<String>,
}

/// The whole file, for a program built on and for this system.
pub fn third_party() -> Result<String, String> {
    third_party_on(&rustc("host: ")?)
}

fn third_party_on(system: &str) -> Result<String, String> {
    let own = workspace::root();
    let apache = read(&own.join("packaging/licenses/Apache-2.0.txt"))?;
    let mit = read(&own.join("LICENSE"))?;
    let mut components = others(own)?;
    for package in linked_crates(system)? {
        components.push(of_crate(&package, &mit)?);
    }
    components.sort_by_key(|component| component.name.to_lowercase());
    Ok(written(&components, &apache))
}

/// What is not a crate. The fonts are files of ours: theirs is the version
/// written inside them.
fn others(own: &Path) -> Result<Vec<Component>, String> {
    let fonts = "crates/comicrd_ui/assets/fonts";
    let pkg_config = std::env::var_os("PKG_CONFIG").unwrap_or_else(|| "pkg-config".into());
    let dav1d = output_of(Command::new(pkg_config).args(["--modversion", "dav1d"]))?;
    [
        (
            format!("dav1d {}", dav1d.trim()),
            "BSD-2-Clause",
            "https://code.videolan.org/videolan/dav1d",
            Some("packaging/licenses/dav1d.txt".to_string()),
        ),
        (
            "Ioskeley Mono (font) 2.2.0".to_string(),
            "OFL-1.1",
            "https://github.com/ahatem/IoskeleyMono",
            Some(format!("{fonts}/IoskeleyMono-OFL.txt")),
        ),
        (
            "Plus Jakarta Sans (font) 2.071".to_string(),
            "OFL-1.1",
            "https://github.com/tokotype/PlusJakartaSans",
            Some(format!("{fonts}/PlusJakartaSans-OFL.txt")),
        ),
        (
            format!("Rust standard library {}", rustc("release: ")?),
            "MIT OR Apache-2.0",
            "https://github.com/rust-lang/rust",
            None,
        ),
    ]
    .into_iter()
    .map(|(name, license, home, text)| {
        Ok(Component {
            name,
            license: license.to_string(),
            home: home.to_string(),
            texts: match text {
                Some(path) => vec![read(&own.join(path))?],
                None => Vec::new(),
            },
        })
    })
    .collect()
}

/// The crates the app is built from on a system, as `cargo metadata`
/// describes them. Which ones those are only `cargo tree` says: the other also
/// counts what tests and features that are off would need.
fn linked_crates(system: &str) -> Result<Vec<Value>, String> {
    let tree = cargo(&[
        "tree",
        "--locked",
        "--package=comicrd_app",
        "--edges=normal",
        "--prefix=none",
        "--format={p}",
        "--target",
        system,
    ])?;
    // "name v1.2.3", and more behind it for some.
    let linked: HashSet<(&str, &str)> = tree
        .lines()
        .filter_map(|line| {
            let mut words = line.split(' ');
            Some((words.next()?, words.next()?.strip_prefix('v')?))
        })
        .collect();
    let metadata = cargo(&[
        "metadata",
        "--locked",
        "--format-version=1",
        "--filter-platform",
        system,
    ])?;
    let mut metadata: Value =
        serde_json::from_str(&metadata).map_err(|error| format!("cargo metadata: {error}"))?;
    let Value::Array(mut packages) = metadata["packages"].take() else {
        return Err("cargo metadata without packages".into());
    };
    packages.retain(|package| {
        let text = |key: &str| package[key].as_str().unwrap_or_default();
        linked.contains(&(text("name"), text("version")))
    });
    if packages.len() != linked.len() {
        return Err(format!(
            "{} crates are linked, {} of them known",
            linked.len(),
            packages.len()
        ));
    }
    // Our own come from no registry.
    packages.retain(|package| !package["source"].is_null());
    Ok(packages)
}

fn of_crate(package: &Value, mit: &str) -> Result<Component, String> {
    let text = |key: &str| package[key].as_str().unwrap_or_default();
    let (name, version) = (text("name"), text("version"));
    let folder = Path::new(text("manifest_path"))
        .parent()
        .ok_or("a crate without a folder")?;
    let mut files = Vec::new();
    license_files(folder, &mut files)?;
    files.sort();
    let license = text("license");
    let mut texts = files
        .iter()
        .map(|file| read(file))
        .collect::<Result<Vec<_>, _>>()?;
    // The texts of code inside a crate do not speak for the crate itself.
    let speaks_for_itself = files.iter().any(|file| file.parent() == Some(folder));
    if !speaks_for_itself && !license.contains("Apache-2.0") {
        if !license.contains("MIT") {
            return Err(format!(
                "{name} {version} is under {license:?} and brings no text"
            ));
        }
        texts.push(mit_of(package, mit));
    }
    Ok(Component {
        name: format!("{name} {version}"),
        license: license.to_string(),
        home: format!("https://crates.io/crates/{name}/{version}"),
        texts,
    })
}

/// The MIT licence for a crate that names it without bringing the text: ours,
/// with the names the crate gives.
fn mit_of(package: &Value, mit: &str) -> String {
    let authors: Vec<&str> = package["authors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|author| author.as_str()?.split(" <").next())
        .collect();
    let holders = if authors.is_empty() {
        format!(
            "the {} authors",
            package["name"].as_str().unwrap_or("crate")
        )
    } else {
        authors.join(", ")
    };
    mit.lines()
        .map(|line| {
            if line.starts_with("Copyright (c)") {
                format!("Copyright (c) {holders}\n")
            } else {
                format!("{line}\n")
            }
        })
        .collect()
}

/// The licence files in a crate, also those of the code it carries along, but
/// not of its tests: those are not in the program.
fn license_files(folder: &Path, found: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(folder).map_err(|error| in_file(folder, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| in_file(folder, error))?;
        let kind = entry.file_type().map_err(|error| in_file(folder, error))?;
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if kind.is_dir() {
            let unused = ["test", "bench", "example", "fuzz"];
            if !unused.iter().any(|unused| name.contains(unused)) {
                license_files(&entry.path(), found)?;
            }
        } else if is_license(&name) {
            found.push(entry.path());
        }
    }
    Ok(())
}

/// By its name in lower case. FreeType keeps its own in `FTL.TXT`, and UnRAR
/// those of the code it took over in `acknow.txt`.
fn is_license(name: &str) -> bool {
    let starts = [
        "license",
        "licence",
        "copying",
        "copyright",
        "notice",
        "patents",
        "unlicense",
    ];
    let code = [".rs", ".c", ".h", ".py", ".js", ".toml", ".yml"];
    ["ftl.txt", "acknow.txt"].contains(&name)
        || (starts.iter().any(|start| name.starts_with(start))
            && !code.iter().any(|code| name.ends_with(code)))
}

fn written(components: &[Component], apache: &str) -> String {
    let rule = "=".repeat(80);
    let mut file = String::from(
        "ComicRD is under the MIT licence. It contains the components listed here, each\n\
         under its own terms; their texts follow the list. The source code of each is at\n\
         the address next to it.\n\n\
         A component under the Apache License 2.0 that brings no text of its own is\n\
         used under the one at the end. Where a component leaves the choice between\n\
         licences, one that is not the GPL applies.\n\n",
    );
    for Component {
        name,
        license,
        home,
        ..
    } in components
    {
        let _ = writeln!(file, "- {name}: {license}\n  {home}");
    }
    // Many share a text to the letter, or to the line breaks.
    let mut place = HashMap::new();
    let mut texts: Vec<(Vec<&str>, &str)> = Vec::new();
    for component in components {
        for text in &component.texts {
            let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let at = *place.entry(words).or_insert_with(|| {
                texts.push((Vec::new(), text));
                texts.len() - 1
            });
            if !texts[at].0.contains(&component.name.as_str()) {
                texts[at].0.push(&component.name);
            }
        }
    }
    for (names, text) in texts {
        let _ = write!(file, "\n{rule}\n{}\n{rule}\n\n", names.join("\n"));
        push_text(&mut file, text);
    }
    let _ = write!(file, "\n{rule}\nThe Apache License 2.0\n{rule}\n\n");
    push_text(&mut file, apache);
    file
}

/// A text without the blank space around it and at the ends of its lines.
fn push_text(file: &mut String, text: &str) {
    for line in text.trim_matches(['\r', '\n', '\u{feff}']).lines() {
        file.push_str(line.trim_end());
        file.push('\n');
    }
}

/// Some old ones are not in UTF-8.
fn read(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| in_file(path, error))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn in_file(path: &Path, error: std::io::Error) -> String {
    format!("{}: {error}", path.display())
}

/// What the compiler says about itself behind `key`.
fn rustc(key: &str) -> Result<String, String> {
    let answer = output_of(Command::new("rustc").arg("-vV"))?;
    let value = answer.lines().find_map(|line| line.strip_prefix(key));
    Ok(value.ok_or(format!("rustc names no {key}"))?.to_string())
}

/// What cargo answers at the workspace root.
fn cargo(args: &[&str]) -> Result<String, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    output_of(
        Command::new(cargo)
            .args(args)
            .current_dir(workspace::root()),
    )
}

fn output_of(command: &mut Command) -> Result<String, String> {
    let output = command
        .output()
        .map_err(|error| format!("cannot run {:?}: {error}", command.get_program()))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "{command:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fails when a new crate brings neither a text nor terms we have one for,
    /// before a release does.
    #[test]
    fn everything_in_the_program_has_its_terms() {
        let file = third_party().unwrap();
        for (what, words) in [
            ("libwebp", "Copyright (c) 2010, Google Inc."),
            ("libwebp-sys itself", "Copyright (c) XianYou, Kornel"),
            ("dav1d", "VideoLAN and dav1d authors"),
            ("UnRAR", "Alexander Roshal"),
            ("the icons", "Lucide Icons and Contributors"),
            ("the page font", "The Plus Jakarta Sans Project Authors"),
            ("the number font", "Copyright (c) 2025, Ahmed Hatem"),
            ("the Apache License", "END OF TERMS AND CONDITIONS"),
        ] {
            assert!(file.contains(words), "{what}");
        }
        if cfg!(target_os = "linux") {
            assert!(file.contains("The FreeType Project LICENSE"));
        }
        for line in file.lines().filter_map(|line| line.strip_prefix("- ")) {
            let Some((name, _)) = line.split_once(": ") else {
                continue;
            };
            let version = name.rsplit(' ').next().unwrap_or_default();
            assert!(
                version.starts_with(|first: char| first.is_ascii_digit()),
                "no version: {name}"
            );
        }
        assert!(!file.contains("- comicrd_"), "our own crates");
        assert!(!file.contains("- criterion "), "only the tests use it");
    }

    #[test]
    fn a_text_is_printed_once_for_all_who_share_it() {
        let component = |name: &str, text: &str| Component {
            name: name.to_string(),
            license: "MIT".to_string(),
            home: format!("https://example.org/{name}"),
            texts: vec![text.to_string()],
        };
        let components = [
            component("a 1", "Do as\r\nyou like.  \r\n"),
            component("b 2", "Do as you\nlike.\n"),
            component("c 3", "Ask first.\n"),
        ];
        let file = written(&components, "Apache\n");
        assert!(file.contains("- b 2: MIT\n  https://example.org/b 2\n"));
        assert_eq!(file.matches("you like.").count(), 1);
        assert!(file.contains("a 1\nb 2\n==="));
        assert!(file.contains("c 3\n==="));
        assert!(!file.contains('\r') && !file.contains(" \n"));
    }

    #[test]
    fn licence_files_are_told_by_their_names() {
        for name in [
            "license",
            "license-mit",
            "licence.md",
            "copying.lib",
            "ftl.txt",
        ] {
            assert!(is_license(name), "{name}");
        }
        for name in ["copying.rs", "license.toml", "readme.md", "gplv2.txt"] {
            assert!(!is_license(name), "{name}");
        }
    }
}
