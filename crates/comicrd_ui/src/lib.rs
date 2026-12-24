//! ComicRD's design system on GPUI Kit: tokens, theme and components.
//!
//! Knows nothing about comics or the app's state; features compose what is
//! here. See `docs/technical.md`, "Design System".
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
//!   never needs a colour literal. What floats over the dark canvas uses
//!   [`reader_palette`], which follows the style but not light and dark.
//! - Sizes, radii and spacing: [`tokens`]; shadows: [`shadow`].
//! - Text: [`TypeStyle`] roles applied with [`TypeStyled::type_style`].
//! - Icons: [`AppIcon`].
//! - Light, dark or system: [`set_mode`].
//! - The shape of everything: [`Style`], switched with [`set_style`]. Tokens,
//!   palettes and components follow it; a page asks [`pick`] or [`style()`]
//!   only for what it draws differently itself.

mod assets;
pub mod components;
mod icons;
pub mod motion;
pub mod palette;
pub mod shadow;
mod style;
pub mod theme;
pub mod tokens;
pub mod typography;

pub use assets::Assets;
pub use components::*;
pub use icons::AppIcon;
pub use palette::{Palette, PaletteExt, ReaderPalette, reader_palette};
pub use style::{Style, pick, style};
pub use theme::{Mode, follow_system, is_dark, mode, set_mode, set_style};
pub use typography::{TypeStyle, TypeStyled, weight};

use gpui_kit::App;

/// Registers the fonts and installs the light and dark theme into the Kit.
///
/// Call it once, right after `gpui_kit::init`. The app starts in the soft
/// style and the system's mode; [`set_style`] and [`set_mode`] change that at
/// any time.
pub fn init(cx: &mut App) {
    typography::install(cx);
    theme::install(cx);
}
