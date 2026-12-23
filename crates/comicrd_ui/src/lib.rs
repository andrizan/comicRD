//! ComicRD's design system on GPUI Kit: tokens, theme and components.
//!
//! Knows nothing about comics or the app's state; features compose what is
//! here. See `docs/gpui/architecture.md`, section 10.
//!
//! ```no_run
//! gpui_kit::application()
//!     .with_assets(comicrd_ui::Assets)
//!     .run(|cx| {
//!         gpui_kit::init(cx);
//!         comicrd_ui::init(cx);
//!         // gpui_kit::open_window(..), then `comicrd_ui::follow_system` once per
//!         // window so the "system" mode tracks the desktop.
//!     });
//! ```
//!
//! - Colours: [`PaletteExt::palette`] on any `App` or `Context`. Feature code
//!   never needs a colour literal. What floats over the dark canvas uses the
//!   constant [`READER`], which does not follow the theme.
//! - Sizes, radii and spacing: [`tokens`]; shadows: [`shadow`].
//! - Text: [`TypeStyle`] roles applied with [`TypeStyled::type_style`].
//! - Icons: [`AppIcon`].
//! - Light, dark or system: [`set_mode`].

mod assets;
pub mod components;
mod icons;
pub mod motion;
pub mod palette;
pub mod shadow;
pub mod theme;
pub mod tokens;
pub mod typography;

pub use assets::Assets;
pub use components::*;
pub use icons::AppIcon;
pub use palette::{Palette, PaletteExt, READER, ReaderPalette};
pub use theme::{Mode, follow_system, is_dark, mode, set_mode};
pub use typography::{TypeStyle, TypeStyled};

use gpui_kit::App;

/// Registers the font and installs the light and dark theme into the Kit.
///
/// Call it once, right after `gpui_kit::init`. The window starts in the
/// system's mode; [`set_mode`] changes that at any time.
pub fn init(cx: &mut App) {
    typography::install(cx);
    theme::install(cx);
}
