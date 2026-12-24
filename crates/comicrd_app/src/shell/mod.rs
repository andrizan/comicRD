//! The window's frame: the sidebar, the page it points at, and the reader,
//! which takes the whole window.

mod sidebar;
mod view;

pub use view::{Shell, before_closing, bind_keys};
