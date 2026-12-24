//! The styles of the app: the same pages, drawn in another shape.
//!
//! A style is separate from light and dark; both styles have both. What
//! differs is written where it is used, as the two values side by side in
//! [`pick`], so nothing has to be looked up in a table elsewhere.

use std::cell::Cell;

/// How the app is drawn, apart from light and dark.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Style {
    /// Round corners, soft shadows and a violet accent.
    #[default]
    Soft,
    /// Flat and square, with a cyan accent, figures in the monospaced font and
    /// controls of its own in the reader.
    Graphite,
}

thread_local! {
    /// An app lives on one thread, so this is one value per app. It is not in
    /// GPUI's globals because sizes are asked for where there is no `App`: in
    /// the builders of the components.
    static CURRENT: Cell<Style> = const { Cell::new(Style::Soft) };
}

/// The style in use. Change it with [`crate::set_style`].
pub fn style() -> Style {
    CURRENT.get()
}

/// The value that belongs to the style in use.
pub fn pick<T>(soft: T, graphite: T) -> T {
    match style() {
        Style::Soft => soft,
        Style::Graphite => graphite,
    }
}

pub(crate) fn set_current(style: Style) {
    CURRENT.set(style);
}
