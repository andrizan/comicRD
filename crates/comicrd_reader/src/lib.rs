//! The reader's rules as plain logic.
//!
//! Layout of the chained chapters, where reading is, which pictures to keep
//! and what progress to write. Nothing here draws, reads a file or depends on
//! another crate: the app feeds it events and carries out what it answers.
//! See `docs/technical.md`, "Reader".
//!
//! # How the app drives it
//!
//! - One [`Engine`] per opened chapter. Give it the view
//!   ([`Input::Viewport`]) and the chapter ([`Input::Opened`]), in either
//!   order.
//! - Pass on everything that happens as an [`Input`] and carry out every
//!   [`Command`] that comes back, in order, before the next input.
//! - The list owns the scroll offset: report it with [`Input::Scrolled`].
//!   The engine moves the list only through [`Command::Relayout`] and
//!   [`Command::ScrollTo`].
//! - Whenever a decode worker is free, ask [`Engine::next_job`]. A job
//!   decodes its page once and cuts every tile; [`Input::TilesReady`], as
//!   they come, and [`Input::PageReady`] are answered with which of them to
//!   keep.
//! - Send [`Input::Tick`] when [`Engine::next_wake`] says so, so the engine
//!   notices that scrolling stopped.
//!
//! Every length is a whole device pixel. A "row" is one device pixel of
//! height, a "screen" the viewport's height in rows.
//!
//! ```
//! use comicrd_reader::{ChapterMeta, Command, Engine, Input, PageMeta, ViewSpec};
//!
//! let mut engine = Engine::new(true);
//! engine.handle(Input::Viewport(ViewSpec {
//!     width: 1280,
//!     height: 720,
//!     scale: 1.0,
//!     zoom: 0.7,
//!     page_gap: 0.0,
//!     force_portrait: false,
//!     pad_top: 0.0,
//!     pad_bottom: 0.0,
//! }));
//! let commands = engine.handle(Input::Opened(ChapterMeta {
//!     id: 7,
//!     prev: None,
//!     next: Some(8),
//!     pages: vec![PageMeta::sized(800, 3000); 12],
//!     progress: None,
//! }));
//! // The list is laid out and put at the chapter's first page ...
//! assert!(commands.iter().any(|c| matches!(c, Command::Relayout { top: 0, .. })));
//! // ... and the first page is waiting to be decoded.
//! let job = engine.next_job().expect("a page to decode");
//! assert_eq!((job.key.page, job.width, job.height), (0, 700, 2625));
//! ```

#![forbid(unsafe_code)]

pub mod anchor;
pub mod auto_scroll;
pub mod engine;
pub mod glide;
pub mod layout;
pub mod model;
pub mod progress;
pub mod schedule;
pub mod sizing;
pub mod strip;
pub mod tiles;
pub mod window;

pub use auto_scroll::AutoScroll;
pub use engine::{Command, Engine, Input, Position, Stats, Target, Tiles};
pub use glide::Glide;
pub use layout::{Item, ItemKind, PageBox, StripLayout};
pub use model::{
    ChapterId, ChapterMeta, Direction, End, PageKey, PageMeta, StoredProgress, TileKey, ViewSpec,
};
pub use progress::{ProgressWrite, When};
pub use schedule::PageJob;
pub use tiles::TileSpan;
