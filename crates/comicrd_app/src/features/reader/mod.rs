//! The reader. Its rules are in `comicrd_reader`; the session here feeds them
//! with what happens and carries out what they answer, and the views draw it.

mod graphite;
pub mod marks;
mod page_bar;
mod panels;
mod scrollbar;
pub mod session;
mod strip;
mod top_bar;
mod unreadable;
pub mod view;

pub use view::bind_keys;
