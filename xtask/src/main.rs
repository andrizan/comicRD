//! Development tasks for ComicRD: `cargo run -p xtask -- <task>`.
//!
//! - `check`: formatting, lints, tests and the layering rules of the Rust app.
//! - `package`: builds what a release offers for this system.
//! - `shot`: photographs a window without showing it on the desktop.
//! - `bench`: runs the app's `--bench` scenarios and holds them against the
//!   budgets in `bench/budgets.rs`.

mod bench;
mod check;
mod layering;
mod licenses;
mod package;
mod shot;
mod workspace;

use std::process::ExitCode;

const USAGE: &str = "\
cargo run -p xtask -- <task>

  check [--only layering|fmt|clippy|test]
  bench --comic DIR --chapter PATH [--library DIR] [--scenario NAME] [--no-build]
        scenarios: startup, warm, cold, fast (default: all four)
        COMICRD_BENCH_COMIC, COMICRD_BENCH_CHAPTER and COMICRD_BENCH_LIBRARY
        stand in for the options
  package [--profile release]
        makes dist/: a tarball on Linux, a zip and an installer on Windows
        (needs Inno Setup 7.1.1), an application bundle on macOS
  shot --out FILE.png --title WINDOW_TITLE [--size 1440x900] [--scale 1]
        [--delay SECONDS] -- PROGRAM [ARGS...]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("check") => check::run(&args[1..]),
        Some("bench") => bench::run(&args[1..]),
        Some("package") => package::run(&args[1..]),
        Some("shot") => shot::run(&args[1..]),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: {error}");
            ExitCode::FAILURE
        }
    }
}
