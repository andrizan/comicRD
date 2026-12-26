//! Every colour of the design, light and dark, for both styles.
//!
//! This is the single source: [`crate::theme`] builds the Kit's theme from
//! the same values, so the Kit's own components cannot drift from ours. The
//! contrast figures are WCAG ratios; text needs 4.5:1, controls 3:1.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, Hsla};

use crate::style::pick;

/// The colours of one mode. Read the current one with [`PaletteExt::palette`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The page ground.
    pub background: Hsla,
    /// Main text.
    pub foreground: Hsla,
    /// The surface cards, inputs and panels sit on.
    pub card: Hsla,
    /// The accent: active states and the main action.
    pub primary: Hsla,
    /// Text and icons on `primary`.
    pub primary_foreground: Hsla,
    /// The soft accent fill.
    pub secondary: Hsla,
    /// Accent ink: text and icons on `secondary`, and text buttons.
    pub secondary_foreground: Hsla,
    /// Tracks, segmented fills and placeholders.
    pub muted: Hsla,
    /// Secondary text.
    pub muted_foreground: Hsla,
    pub destructive: Hsla,
    pub destructive_foreground: Hsla,
    pub error: Hsla,
    pub error_foreground: Hsla,
    /// The outline of a control the user types into or toggles (3:1 or more).
    pub border: Hsla,

    /// The ground behind full-window images; dark in both modes.
    pub canvas: Hsla,
    /// The filled part of a progress bar.
    pub progress: Hsla,
    /// The unfilled part, also the track of a slider and a switch.
    pub progress_track: Hsla,
    /// The amber badge.
    pub badge_new: Hsla,
    pub badge_new_foreground: Hsla,
    /// A star that is on, over a surface.
    pub star: Hsla,
    /// Finished or connected.
    pub success: Hsla,
    /// The soft fill behind `success` text.
    pub success_soft: Hsla,
    /// The hairline around cards' controls and between rows; decorative only.
    pub line: Hsla,
    /// The tinted drop shadow of a card.
    pub shadow: Hsla,
    /// The tight shadow of a small control.
    pub shadow_soft: Hsla,

    /// What is drawn over cover art, whose colours are unknown.
    pub on_cover: OnCover,
    /// The colours of the brand mark.
    pub brand: Brand,
}

/// Colours of marks laid over an image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnCover {
    /// Behind an icon (4.38:1 for the star).
    pub scrim: Hsla,
    pub star: Hsla,
    pub progress: Hsla,
    pub progress_track: Hsla,
}

/// Colours of the bars and panels that float over the always-dark canvas.
///
/// They follow the style but never light and dark; see [`reader_palette`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReaderPalette {
    /// The ground behind the images.
    pub canvas: Hsla,
    /// The place of an image that has not arrived yet.
    pub paper: Hsla,
    pub text: Hsla,
    /// The icon of a control at rest.
    pub icon: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    /// Text and icons on `accent_soft`.
    pub accent_ink: Hsla,
    pub accent_soft: Hsla,
    /// What sits on a solid `accent`, such as the thumb of a switch.
    pub on_accent: Hsla,
    pub amber: Hsla,
    /// Text and icons on `amber`.
    pub amber_ink: Hsla,
    pub amber_soft: Hsla,
    /// The box behind an amber icon.
    pub amber_box: Hsla,
    /// Read to the end.
    pub success: Hsla,
    /// The surface of a bar.
    pub glass: Hsla,
    /// The surface of a panel: more opaque, because it holds text.
    pub panel: Hsla,
    pub line: Hsla,
    /// The resting fill of a control.
    pub fill: Hsla,
    /// The same control under the pointer; also the rule between controls.
    pub fill_hover: Hsla,
    /// The box around the name of a key.
    pub key_fill: Hsla,
    /// The unfilled part of a slider or switch.
    pub track: Hsla,
    pub ring: Hsla,
    /// The groove of the scrollbar.
    pub scrollbar: Hsla,
    pub scrollbar_thumb: Hsla,
    /// The label that follows the pointer.
    pub tooltip: Hsla,
}

/// The brand mark: the tile, and the page with its panels on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brand {
    pub tile: Hsla,
    pub page: Hsla,
    pub ink: Hsla,
    pub amber: Hsla,
    /// A light shade of the tile.
    pub tint: Hsla,
    pub black: Hsla,
}

/// An opaque `0xRRGGBB` colour.
const fn rgb(hex: u32) -> Hsla {
    argb(0xFF00_0000 | hex)
}

/// A `0xAARRGGBB` colour.
///
/// GPUI's own conversion cannot run at compile time; this is the same formula.
const fn argb(hex: u32) -> Hsla {
    let [a, r, g, b] = hex.to_be_bytes();
    let (r, g, b) = (r as f32 / 255., g as f32 / 255., b as f32 / 255.);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let l = (max + min) / 2.;
    let s = if l == 0. || l == 1. {
        0.
    } else if l < 0.5 {
        delta / (2. * l)
    } else {
        delta / (2. - 2. * l)
    };
    let sixths = if delta == 0. {
        0.
    } else if max == r {
        let sixths = (g - b) / delta;
        if sixths < 0. { sixths + 6. } else { sixths }
    } else if max == g {
        (b - r) / delta + 2.
    } else {
        (r - g) / delta + 4.
    };
    Hsla {
        h: sixths / 6.,
        s,
        l,
        a: a as f32 / 255.,
    }
}

const ON_COVER: OnCover = OnCover {
    scrim: argb(0x9E140F23),
    star: rgb(0xFFC15A),
    progress: rgb(0xFFFFFF),
    progress_track: argb(0x66FFFFFF),
};

const BRAND: Brand = Brand {
    tile: rgb(0x6D5DD3),
    page: rgb(0xFFFFFF),
    ink: rgb(0x3D3564),
    amber: rgb(0xFFB547),
    tint: rgb(0xB6ABFF),
    black: rgb(0x221F2C),
};

/// The colours over the dark canvas, the same in light and dark.
pub fn reader_palette() -> &'static ReaderPalette {
    pick(&READER, &GRAPHITE_READER)
}

pub const READER: ReaderPalette = ReaderPalette {
    canvas: rgb(0x0E0D13),
    paper: rgb(0x141414),
    text: rgb(0xF2EFFA),
    icon: rgb(0xF2EFFA),
    muted: rgb(0xB4AFC6),
    accent: rgb(0xA294FF),
    accent_ink: rgb(0xCFC7FF),
    accent_soft: argb(0x33A294FF),
    on_accent: rgb(0x1A1530),
    amber: rgb(0xFFC15A),
    amber_ink: rgb(0x2A1D00),
    amber_soft: argb(0x24FFC15A),
    amber_box: argb(0x38FFC15A),
    success: rgb(0x5FD3A8),
    glass: argb(0xE0181620),
    panel: argb(0xF51C1926),
    line: argb(0x17FFFFFF),
    fill: argb(0x14FFFFFF),
    fill_hover: argb(0x24FFFFFF),
    key_fill: argb(0x1AFFFFFF),
    track: argb(0x33FFFFFF),
    ring: argb(0x4DFFFFFF),
    scrollbar: rgb(0x0E0D13),
    scrollbar_thumb: rgb(0x5B5670),
    tooltip: rgb(0x222831),
};

pub const GRAPHITE_READER: ReaderPalette = ReaderPalette {
    canvas: rgb(0x22282A),
    paper: rgb(0x2A3134),
    text: rgb(0xE8F3F6),
    icon: rgb(0xC8D4D8),
    muted: rgb(0x97A5A9),
    accent: rgb(0x66E8FA),
    accent_ink: rgb(0x66E8FA),
    accent_soft: argb(0x2666E8FA),
    on_accent: rgb(0x082A30),
    amber: rgb(0xEAB308),
    amber_ink: rgb(0x2A1D00),
    amber_soft: argb(0x1FEAB308),
    amber_box: argb(0x33EAB308),
    success: rgb(0x22C55E),
    glass: rgb(0x2A3134),
    panel: rgb(0x2A3134),
    line: rgb(0x3A4248),
    fill: rgb(0x323A3E),
    fill_hover: rgb(0x3A4248),
    key_fill: rgb(0x3A4248),
    track: rgb(0x3A4248),
    ring: rgb(0x6F7E83),
    scrollbar: rgb(0x22282A),
    scrollbar_thumb: rgb(0x6F7E83),
    tooltip: rgb(0x323A3E),
};

/// Lavender-cream ground, white cards, violet accent.
pub const LIGHT: Palette = Palette {
    background: rgb(0xF6F5FA),
    foreground: rgb(0x1F1B2D),
    card: rgb(0xFFFFFF),
    primary: rgb(0x6D5DD3),
    primary_foreground: rgb(0xFFFFFF),
    secondary: rgb(0xECE9FB),
    secondary_foreground: rgb(0x4A3FB0),
    muted: rgb(0xEFEDF6),
    muted_foreground: rgb(0x6A6580),
    destructive: rgb(0xCC3B30),
    destructive_foreground: rgb(0xFFFFFF),
    error: rgb(0xE11D48),
    error_foreground: rgb(0xFFFFFF),
    border: rgb(0x857F9A),
    canvas: rgb(0x0E0D13),
    progress: rgb(0x6D5DD3),
    progress_track: rgb(0xEFEDF6),
    badge_new: rgb(0xFFF1D6),
    badge_new_foreground: rgb(0x7A4E00),
    star: rgb(0xBF7300),
    success: rgb(0x167A59),
    success_soft: rgb(0xE1F4EC),
    line: argb(0x141F1B2D),
    shadow: argb(0x474A3FB0),
    shadow_soft: argb(0x0F1F1B2D),
    on_cover: ON_COVER,
    brand: BRAND,
};

/// Deep plum ground, lavender accent.
pub const DARK: Palette = Palette {
    background: rgb(0x121018),
    foreground: rgb(0xEEEBF7),
    card: rgb(0x1B1824),
    primary: rgb(0xA294FF),
    primary_foreground: rgb(0x1A1530),
    secondary: rgb(0x312C47),
    secondary_foreground: rgb(0xCFC7FF),
    muted: rgb(0x262232),
    muted_foreground: rgb(0xA29DB8),
    destructive: rgb(0xE2685D),
    destructive_foreground: rgb(0x1B1926),
    error: rgb(0xF0708C),
    error_foreground: rgb(0x1B1926),
    border: rgb(0x7B768F),
    canvas: rgb(0x0E0D13),
    progress: rgb(0xA294FF),
    progress_track: rgb(0x262232),
    badge_new: rgb(0x40332D),
    badge_new_foreground: rgb(0xFFD58A),
    star: rgb(0xFFC15A),
    success: rgb(0x5FD3A8),
    success_soft: rgb(0x253237),
    line: argb(0x14FFFFFF),
    shadow: argb(0xB3000000),
    shadow_soft: argb(0x73000000),
    on_cover: ON_COVER,
    brand: Brand {
        tile: rgb(0xA294FF),
        ..BRAND
    },
};

/// Paper grey, darker cards without a shadow, blue accent.
pub const GRAPHITE_LIGHT: Palette = Palette {
    background: rgb(0xF8F8F7),
    foreground: rgb(0x2B383C),
    card: rgb(0xEBEBEB),
    primary: rgb(0x1C6FB0),
    primary_foreground: rgb(0xFFFFFF),
    secondary: rgb(0xD3DCE4),
    secondary_foreground: rgb(0x045798),
    muted: rgb(0xE0E1E2),
    muted_foreground: rgb(0x4F656D),
    destructive: rgb(0xB42318),
    destructive_foreground: rgb(0xFFFFFF),
    error: rgb(0xBE123C),
    error_foreground: rgb(0xFFFFFF),
    border: rgb(0x74868D),
    canvas: rgb(0x22282A),
    progress: rgb(0x1C6FB0),
    progress_track: rgb(0xE0E1E2),
    badge_new: rgb(0xEBE1C2),
    badge_new_foreground: rgb(0x735804),
    star: rgb(0x8C6B05),
    success: rgb(0x126B33),
    success_soft: rgb(0xCFE5D8),
    line: rgb(0xD3D6D7),
    shadow: argb(0),
    shadow_soft: argb(0),
    on_cover: ON_COVER,
    brand: Brand {
        tile: rgb(0x1C6FB0),
        ink: rgb(0x2B383C),
        tint: rgb(0x9CC9EC),
        black: rgb(0x22282A),
        ..BRAND
    },
};

/// Slate ground, cyan accent.
pub const GRAPHITE_DARK: Palette = Palette {
    background: rgb(0x22282A),
    foreground: rgb(0xE8F3F6),
    card: rgb(0x2A3134),
    primary: rgb(0x66E8FA),
    primary_foreground: rgb(0x082A30),
    secondary: rgb(0x32494E),
    secondary_foreground: rgb(0x66E8FA),
    muted: rgb(0x323A3E),
    muted_foreground: rgb(0x97A5A9),
    destructive: rgb(0xF08A7E),
    destructive_foreground: rgb(0x22282A),
    error: rgb(0xF48BA1),
    error_foreground: rgb(0x22282A),
    border: rgb(0x6F7E83),
    canvas: rgb(0x22282A),
    progress: rgb(0x66E8FA),
    progress_track: rgb(0x323A3E),
    badge_new: rgb(0x49462D),
    badge_new_foreground: rgb(0xEAB308),
    star: rgb(0xEAB308),
    success: rgb(0x22C55E),
    success_soft: rgb(0x29463A),
    line: rgb(0x323A3E),
    shadow: argb(0),
    shadow_soft: argb(0),
    on_cover: ON_COVER,
    brand: Brand {
        tile: rgb(0x2B97A8),
        ink: rgb(0x2F464C),
        tint: rgb(0x9AE9F5),
        black: rgb(0x1B2022),
        ..BRAND
    },
};

/// The palette of the style in use.
pub(crate) fn of_mode(dark: bool) -> &'static Palette {
    if dark {
        pick(&DARK, &GRAPHITE_DARK)
    } else {
        pick(&LIGHT, &GRAPHITE_LIGHT)
    }
}

impl Palette {
    /// `color` as it looks at half opacity on the page.
    ///
    /// GPUI multiplies an element's opacity into every shape it paints
    /// instead of fading the finished group, so a label at half opacity shows
    /// the button behind it. Disabled controls paint these opaque colours to
    /// get the look of a group that was faded as a whole.
    pub fn disabled(&self, color: Hsla) -> Hsla {
        self.background.blend(color.opacity(0.5))
    }
}

/// Reads the palette of the current style and mode.
pub trait PaletteExt {
    fn palette(&self) -> &'static Palette;
}

impl PaletteExt for App {
    /// Follows the Kit's own mode, so the two can never disagree.
    fn palette(&self) -> &'static Palette {
        of_mode(self.theme().is_dark())
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Rgba, rgba};

    use super::*;

    #[test]
    fn colours_convert_like_the_engine_converts_them() {
        for hex in [
            0xFF6D5DD3, 0xFFA29DB8, 0x474A3FB0, 0xE0181620, 0xFFFFC15A, 0xFF5FD3A8, 0xFFFFFFFF,
            0xFF000000, 0x24FFFFFF, 0xFFCC3B30,
        ] {
            let (ours, engine) = (argb(hex), Hsla::from(rgba(hex.rotate_left(8))));
            for (ours, engine) in [
                (ours.h, engine.h),
                (ours.s, engine.s),
                (ours.l, engine.l),
                (ours.a, engine.a),
            ] {
                assert!((ours - engine).abs() < 1e-5, "{hex:#x}: {ours} {engine}");
            }
        }
    }

    #[test]
    fn a_disabled_colour_is_opaque_and_halfway_to_the_page() {
        let faded = LIGHT.disabled(LIGHT.primary);
        assert_eq!(faded.a, 1.);
        let (page, full, faded) = (
            Rgba::from(LIGHT.background),
            Rgba::from(LIGHT.primary),
            Rgba::from(faded),
        );
        assert!((faded.r - (page.r + full.r) / 2.).abs() < 0.01);
    }

    /// The WCAG contrast of two opaque colours.
    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let luminance = |color: Hsla| {
            let color = Rgba::from(color);
            let linear = |channel: f32| {
                if channel <= 0.04045 {
                    channel / 12.92
                } else {
                    ((channel + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_and_controls_can_be_told_from_what_is_behind_them() {
        for (name, palette) in [
            ("light", &LIGHT),
            ("dark", &DARK),
            ("graphite light", &GRAPHITE_LIGHT),
            ("graphite dark", &GRAPHITE_DARK),
        ] {
            let p = palette;
            for (what, ink, ground, wanted) in [
                ("text", p.foreground, p.background, 4.5),
                ("text on a card", p.foreground, p.card, 4.5),
                ("muted text", p.muted_foreground, p.background, 4.5),
                ("muted text on a card", p.muted_foreground, p.card, 4.5),
                ("the main button", p.primary_foreground, p.primary, 4.5),
                ("a soft button", p.secondary_foreground, p.secondary, 4.5),
                ("an accent on a card", p.secondary_foreground, p.card, 4.5),
                ("a badge", p.badge_new_foreground, p.badge_new, 4.5),
                ("finished", p.success, p.card, 4.5),
                ("an error", p.destructive, p.card, 4.5),
                ("an outline", p.border, p.card, 3.),
                ("a star", p.star, p.card, 3.),
            ] {
                let measured = contrast(ink, ground);
                assert!(measured >= wanted, "{name}, {what}: {measured:.2}");
            }
        }
    }

    #[test]
    fn the_graphite_reader_is_readable() {
        let p = &GRAPHITE_READER;
        for (ink, wanted) in [
            (p.text, 4.5),
            (p.icon, 4.5),
            (p.muted, 4.5),
            (p.accent, 4.5),
            (p.success, 4.5),
            (p.amber, 3.),
        ] {
            assert!(contrast(ink, p.panel) >= wanted);
        }
        // Read and unread segments of the page rail, side by side.
        assert!(contrast(p.accent, p.track) >= 3.);
    }
}
