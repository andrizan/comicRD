//! The limits a change has to stay within.
//!
//! They are the table in `docs/gpui/architecture.md`, section 1, measured on
//! the reference PC described in `docs/gpui/benchmark.md`. Loosening one is a
//! decision to record there, not a way to get a run to pass.
//!
//! Measure on a machine that is idle and has cooled down. Right after long
//! builds the same binary dropped more frames and used a few percent more CPU;
//! repeat a failing run before reading it as a regression.

/// Opening the app at a chapter until its first picture shows, warm disk
/// cache: median of the startup runs, in milliseconds.
pub const FIRST_PICTURE_MS: f64 = 350.;
/// Gaps between frames longer than 33 ms in one 12 s scroll at 12,000 px/s,
/// not counting the scroll's first moments (see [`SCROLL_START_MS`]).
pub const LONG_GAPS: usize = 2;
/// The first frames of a scroll are left out of the gap count: waking from
/// idle, the app draws its first two frames about 40 ms apart every time.
/// They are reported on their own line instead, so a change there shows.
pub const SCROLL_START_MS: f64 = 150.;
/// Mean share of the screen showing no picture at 12,000 px/s.
pub const BLANK_SHARE: f64 = 0.005;
/// The same at 25,000 px/s.
pub const BLANK_SHARE_FAST: f64 = 0.01;
/// Gaps longer than 50 ms in the same scroll: three frames or more, which is
/// a stall the eye catches.
pub const STALLS: usize = 0;
/// Memory of the app's own while scrolling, in MB: what it allocated plus its
/// GPU buffers, without the graphics driver's shared libraries. Measured at
/// 184 to 190 MB (peaks to 241) on 2026-12-23.
pub const MEMORY_MB: f64 = 250.;
/// CPU while scrolling at 12,000 px/s, in percent of one core.
pub const CPU_PERCENT: f64 = 50.;
