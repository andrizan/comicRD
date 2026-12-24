//! Tests that run the app's stores and views against the real core and a small
//! library on disk. No fake backend: it would have to be kept true to the real
//! one, and the bugs that mattered sat between the two.

mod app;
mod comic;
mod library;
mod pictures;
mod reader;
mod settings;
pub mod support;
mod update;
