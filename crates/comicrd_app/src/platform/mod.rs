//! What belongs to the system or to the window rather than to a screen of the
//! app. OS-specific code goes here and nowhere else.

pub mod graphics;
pub mod install;
pub mod log;
pub mod memory;
pub mod notify;
pub mod open;
pub mod paths;
#[cfg(feature = "bench")]
pub mod process;
pub mod trash;
pub mod window_state;
