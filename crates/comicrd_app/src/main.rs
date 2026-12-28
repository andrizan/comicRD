//! ComicRD: a desktop comic reader on GPUI Kit and GPUI Fast.
//!
//! - `features`: the screens, one folder each;
//! - `shell`: the window's frame around them, `nav` which one is shown,
//!   `page` what the scrolling ones share;
//! - `services`: the core and everything that runs off the UI thread;
//! - `platform`: what differs between systems.
//!
//! The design is described in `docs/technical.md`.

// Without this Windows opens a console next to the window. Development builds
// keep it, for the log.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(feature = "bench")]
mod bench;
mod bootstrap;
mod cli;
mod deletion;
mod features;
mod format;
mod i18n;
mod nav;
mod page;
mod platform;
mod prefs;
mod services;
mod shell;
#[cfg(test)]
mod tests;

fn main() {
    bootstrap::run(cli::Options::from_env());
}
