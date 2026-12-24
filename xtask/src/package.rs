//! `package`: the files a release offers for the system this runs on, in
//! `dist/`. Their names are the ones the in-app updater, the website and the
//! AUR package look for.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use crate::{licenses, workspace};

/// What the installed program is called, as in 2.x: menus, shortcuts and the
/// AUR package point at it.
const PROGRAM: &str = "ComicRD";

pub fn run(args: &[String]) -> Result<(), String> {
    let mut profile = "release";
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        match arg {
            "--profile" => profile = args.next().ok_or("--profile needs a name")?,
            other => return Err(format!("unknown option {other}")),
        }
    }
    let version = app_version(&read(
        &workspace::root().join("crates/comicrd_app/Cargo.toml"),
    )?)
    .ok_or("no version in crates/comicrd_app/Cargo.toml")?;
    let third_party = licenses::third_party()?;
    workspace::cargo(&["build", "--profile", profile, "-p", "comicrd_app"])?;
    let program = workspace::target_dir()
        .join(profile)
        .join(format!("comicrd{}", std::env::consts::EXE_SUFFIX));

    let notices = workspace::target_dir().join(licenses::FILE_NAME);
    fs::write(&notices, third_party).map_err(|error| in_file(&notices, error))?;

    let dist = workspace::root().join("dist");
    let made = match std::env::consts::OS {
        "linux" => linux(&dist, &version, &program, &notices)?,
        "windows" => windows(&dist, &version, &program, &notices)?,
        "macos" => macos(&dist, &version, &program, &notices)?,
        other => return Err(format!("there is no package for {other}")),
    };
    for file in made {
        let size = fs::metadata(&file)
            .map_err(|error| in_file(&file, error))?
            .len();
        println!("{} ({:.1} MB)", file.display(), size as f64 / 1e6);
    }
    Ok(())
}

/// The `version` of a manifest's `[package]`.
fn app_version(manifest: &str) -> Option<String> {
    let package = manifest.split("[package]").nth(1)?.split("\n[").next()?;
    package.lines().find_map(|line| {
        let value = line
            .strip_prefix("version")?
            .trim_start()
            .strip_prefix('=')?;
        Some(value.trim().trim_matches('"').to_string())
    })
}

/// A tarball laid out like the file system, for the AUR package.
fn linux(
    dist: &Path,
    version: &str,
    program: &Path,
    notices: &Path,
) -> Result<Vec<PathBuf>, String> {
    let name = format!("comicrd-{version}-linux-{}", std::env::consts::ARCH);
    let stage = empty_folder(&dist.join(&name))?;
    let from = workspace::root().join("packaging/linux");
    let share = stage.join("usr/share");
    copy(program, &stage.join("opt/comicrd").join(PROGRAM))?;
    copy(
        &from.join("com.andrizan.comicrd.desktop"),
        &share.join("applications/com.andrizan.comicrd.desktop"),
    )?;
    copy(
        &from.join("comicrd.png"),
        &share.join("icons/hicolor/512x512/apps/comicrd.png"),
    )?;
    copy(
        &workspace::root().join("LICENSE"),
        &share.join("licenses/comicrd-bin/LICENSE"),
    )?;
    copy(
        notices,
        &share.join("licenses/comicrd-bin").join(licenses::FILE_NAME),
    )?;
    let archive = dist.join(format!("{name}.tar.gz"));
    run_tool(
        Command::new("tar")
            .args(["--owner=0", "--group=0", "-C"])
            .arg(dist)
            .arg("-czf")
            .arg(&archive)
            .arg(&name),
    )?;
    Ok(vec![archive])
}

/// A portable zip and the installer.
fn windows(
    dist: &Path,
    version: &str,
    program: &Path,
    notices: &Path,
) -> Result<Vec<PathBuf>, String> {
    let name = format!("comicrd-{version}-windows-{}", std::env::consts::ARCH);
    let stage = empty_folder(&dist.join(&name))?;
    copy(program, &stage.join(format!("{PROGRAM}.exe")))?;
    for library in visual_c_runtime()? {
        let file = library.file_name().ok_or("a library without a name")?;
        copy(&library, &stage.join(file))?;
    }
    copy(
        &workspace::root().join("LICENSE"),
        &stage.join("LICENSE.txt"),
    )?;
    copy(notices, &stage.join(licenses::FILE_NAME))?;

    let zip = dist.join(format!("{name}.zip"));
    // The tar of Windows itself, which writes zip files; one from Git, earlier
    // on the PATH, does not.
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()))
        .join("System32\\tar.exe");
    run_tool(
        Command::new(tar)
            .args(["-a", "-c", "-f"])
            .arg(&zip)
            .arg("-C")
            .arg(&stage)
            .arg("."),
    )?;

    let define = |name: &str, value: &Path| format!("/D{name}={}", value.display());
    // Inno Setup 7, which Scoop and CI put on the PATH.
    run_tool(
        Command::new("ISCC")
            .arg("/Qp")
            .arg(format!("/DAppVersion={version}"))
            .arg(define("Stage", &stage))
            .arg(define("Output", dist))
            .arg(workspace::root().join("packaging\\windows\\comicrd.iss")),
    )?;
    Ok(vec![zip, dist.join(format!("{name}-setup.exe"))])
}

/// The two libraries of Microsoft's compiler the app needs. Most PCs have
/// them from some other program; next to the app they are never missing.
fn visual_c_runtime() -> Result<Vec<PathBuf>, String> {
    let program_files = std::env::var_os("ProgramFiles(x86)").ok_or("no ProgramFiles(x86)")?;
    let vswhere =
        PathBuf::from(program_files).join("Microsoft Visual Studio\\Installer\\vswhere.exe");
    let found = output_of(Command::new(vswhere).args([
        "-latest",
        "-products",
        "*",
        "-find",
        "VC\\Redist\\MSVC\\*\\x64\\Microsoft.VC*.CRT\\vcruntime140*.dll",
    ]))?;
    let libraries: Vec<PathBuf> = pick_runtime(&found)
        .into_iter()
        .map(PathBuf::from)
        .collect();
    if libraries.len() == 2 {
        Ok(libraries)
    } else {
        Err(format!(
            "looked for two C runtime libraries, found: {found:?}"
        ))
    }
}

/// `vcruntime140.dll` and `vcruntime140_1.dll` of the newest version listed;
/// Visual Studio keeps several, and a third one only managed code needs.
fn pick_runtime(listed: &str) -> Vec<&str> {
    ["vcruntime140.dll", "vcruntime140_1.dll"]
        .iter()
        .filter_map(|wanted| {
            listed
                .lines()
                .map(str::trim)
                .filter(|path| path.rsplit('\\').next() == Some(wanted))
                .max()
        })
        .collect()
}

/// An application bundle in a zip, signed for this machine only.
fn macos(
    dist: &Path,
    version: &str,
    program: &Path,
    notices: &Path,
) -> Result<Vec<PathBuf>, String> {
    let app = empty_folder(&dist.join(format!("{PROGRAM}.app")))?;
    let contents = app.join("Contents");
    let binary = contents.join("MacOS").join(PROGRAM);
    copy(program, &binary)?;
    let from = workspace::root().join("packaging");
    let plist = read(&from.join("macos/Info.plist"))?.replace("@VERSION@", version);
    let path = contents.join("Info.plist");
    fs::write(&path, plist).map_err(|error| in_file(&path, error))?;
    make_icns(
        &from.join("icon.png"),
        &contents.join("Resources").join(format!("{PROGRAM}.icns")),
        dist,
    )?;

    copy(
        notices,
        &contents.join("Resources").join(licenses::FILE_NAME),
    )?;

    // Libraries from Homebrew are not on other people's machines.
    let linked = output_of(Command::new("otool").arg("-L").arg(&binary))?;
    for library in homebrew_libraries(&linked) {
        let name = library.rsplit('/').next().unwrap_or(library);
        copy(Path::new(library), &contents.join("Frameworks").join(name))?;
        run_tool(
            Command::new("install_name_tool")
                .args(["-change", library])
                .arg(format!("@executable_path/../Frameworks/{name}"))
                .arg(&binary),
        )?;
    }
    run_tool(
        Command::new("codesign")
            .args(["--force", "--deep", "--sign", "-"])
            .arg(&app),
    )?;
    let zip = dist.join(format!("comicrd-{version}-macos.zip"));
    run_tool(
        Command::new("ditto")
            .args(["-c", "-k", "--sequesterRsrc", "--keepParent"])
            .arg(&app)
            .arg(&zip),
    )?;
    Ok(vec![zip])
}

/// The paths in the answer of `otool -L` that Homebrew installed.
fn homebrew_libraries(linked: &str) -> Vec<&str> {
    linked
        .lines()
        .filter_map(|line| line.trim().split(" (").next())
        .filter(|path| {
            path.ends_with(".dylib")
                && (path.starts_with("/opt/homebrew/") || path.starts_with("/usr/local/"))
        })
        .collect()
}

fn make_icns(png: &Path, icns: &Path, dist: &Path) -> Result<(), String> {
    let set = empty_folder(&dist.join("ComicRD.iconset"))?;
    for (points, scale) in [16, 32, 128, 256, 512]
        .into_iter()
        .flat_map(|p| [(p, 1), (p, 2)])
    {
        let pixels = (points * scale).to_string();
        let suffix = if scale == 2 { "@2x" } else { "" };
        run_tool(
            Command::new("sips")
                .args(["-z", &pixels, &pixels])
                .arg(png)
                .arg("--out")
                .arg(set.join(format!("icon_{points}x{points}{suffix}.png"))),
        )?;
    }
    if let Some(folder) = icns.parent() {
        fs::create_dir_all(folder).map_err(|error| in_file(folder, error))?;
    }
    run_tool(
        Command::new("iconutil")
            .args(["-c", "icns", "-o"])
            .arg(icns)
            .arg(&set),
    )?;
    fs::remove_dir_all(&set).map_err(|error| in_file(&set, error))
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| in_file(path, error))
}

fn in_file(path: &Path, error: std::io::Error) -> String {
    format!("{}: {error}", path.display())
}

/// Creates a folder below `dist/`, without what an earlier run left in it.
fn empty_folder(path: &Path) -> Result<PathBuf, String> {
    if path.exists() {
        fs::remove_dir_all(path).map_err(|error| in_file(path, error))?;
    }
    fs::create_dir_all(path).map_err(|error| in_file(path, error))?;
    Ok(path.to_path_buf())
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).map_err(|error| in_file(folder, error))?;
    }
    fs::copy(from, to)
        .map(|_| ())
        .map_err(|error| in_file(from, error))
}

fn run_tool(command: &mut Command) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|error| format!("cannot run {:?}: {error}", command.get_program()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{:?} failed: {status}", command.get_program()))
    }
}

fn output_of(command: &mut Command) -> Result<String, String> {
    let output = command
        .output()
        .map_err(|error| format!("cannot run {:?}: {error}", command.get_program()))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "{:?} failed: {}",
            command.get_program(),
            output.status
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_the_packages_own() {
        let manifest = "[package]\nname = \"x\"\nversion = \"3.0.0-dev\"\nrust-version.workspace \
                        = true\n\n[dependencies]\nversion = \"9\"\n";
        assert_eq!(app_version(manifest).as_deref(), Some("3.0.0-dev"));
        assert_eq!(app_version("[package]\nname = \"x\"\n"), None);
        let own = read(&workspace::root().join("crates/comicrd_app/Cargo.toml")).unwrap();
        assert!(app_version(&own).is_some());
    }

    #[test]
    fn the_newest_runtime_is_taken_without_the_managed_part() {
        let folder = "C:\\VS\\VC\\Redist\\MSVC";
        let listed = [
            "14.40.1\\x64\\Microsoft.VC143.CRT\\vcruntime140.dll",
            "14.40.1\\x64\\Microsoft.VC143.CRT\\vcruntime140_1.dll",
            "14.44.0\\x64\\Microsoft.VC143.CRT\\vcruntime140.dll",
            "14.44.0\\x64\\Microsoft.VC143.CRT\\vcruntime140_1.dll",
            "14.44.0\\x64\\Microsoft.VC143.CRT\\vcruntime140_threads.dll",
        ]
        .map(|path| format!("{folder}\\{path}"))
        .join("\r\n");
        let picked = pick_runtime(&listed);
        assert_eq!(picked.len(), 2);
        assert!(picked.iter().all(|path| path.contains("14.44.0")));
        assert!(pick_runtime("").is_empty());
    }

    #[test]
    fn only_homebrews_libraries_travel_with_the_bundle() {
        let linked = "/x/ComicRD:\n\
            \t/opt/homebrew/opt/dav1d/lib/libdav1d.7.dylib (compatibility version 7.0.0)\n\
            \t/System/Library/Frameworks/Metal.framework/Versions/A/Metal (compatibility)\n\
            \t/usr/lib/libSystem.B.dylib (compatibility version 1.0.0)\n";
        assert_eq!(
            homebrew_libraries(linked),
            ["/opt/homebrew/opt/dav1d/lib/libdav1d.7.dylib"]
        );
    }

    /// The updater of installed copies asks for exactly this name.
    #[test]
    fn the_installer_script_keeps_the_names_the_updater_needs() {
        let script = read(&workspace::root().join("packaging/windows/comicrd.iss")).unwrap();
        for needed in [
            "AppId={{B1A2C3D4-E5F6-7890-ABCD-EF1234567890}",
            "OutputBaseFilename=comicrd-{#AppVersion}-windows-x86_64-setup",
            "{param:relaunch|0}",
        ] {
            assert!(script.contains(needed), "{needed}");
        }
    }

    /// Everything the Windows releases up to 2.11.2 installed besides the
    /// program itself; what is not named here stays behind after an update.
    #[test]
    fn the_installer_removes_what_2_x_installed() {
        let script = read(&workspace::root().join("packaging/windows/comicrd.iss")).unwrap();
        for left_behind in [
            "data\\flutter_assets",
            "data\\app.so",
            "data\\icudtl.dat",
            "flutter_windows.dll",
            "comicrd_bridge.dll",
            "dartjni.dll",
            "cnativeapi.dll",
            "file_selector_windows_plugin.dll",
            "screen_retriever_windows_plugin.dll",
            "window_manager_plugin.dll",
        ] {
            let line = format!("Name: \"{{app}}\\{left_behind}\"");
            assert!(script.contains(&line), "{left_behind}");
        }
    }
}
