//! Gives the Windows executable its icon and version. The manifest comes from
//! GPUI, which needs one of its own.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(windows)]
    windows::embed_resources();
}

#[cfg(windows)]
mod windows {
    use std::{env, fs, path::Path};

    pub fn embed_resources() {
        let icon =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/windows/comicrd.ico");
        println!("cargo::rerun-if-changed={}", icon.display());
        let script = include_str!("../../packaging/windows/comicrd.rc")
            .replace("@ICON@", &icon.to_string_lossy().replace('\\', "\\\\"))
            .replace("@VERSION@", env!("CARGO_PKG_VERSION"))
            .replace(
                "@NUMBERS@",
                concat!(
                    env!("CARGO_PKG_VERSION_MAJOR"),
                    ",",
                    env!("CARGO_PKG_VERSION_MINOR"),
                    ",",
                    env!("CARGO_PKG_VERSION_PATCH"),
                    ",0"
                ),
            );
        let path = Path::new(&env::var_os("OUT_DIR").expect("OUT_DIR")).join("comicrd.rc");
        fs::write(&path, script).expect("the resource script");
        embed_resource::compile(&path, embed_resource::NONE)
            .manifest_optional()
            .expect("the resources of the executable");
    }
}
