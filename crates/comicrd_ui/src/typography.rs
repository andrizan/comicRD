//! The fonts and the text styles.

use std::borrow::Cow;

use gpui_kit::{App, FontWeight, Pixels, Styled, TextRenderingMode, px, relative};

use crate::style::{Style, pick, style};

/// The font family of the app, embedded in the binary.
pub const FONT_FAMILY: &str = "Plus Jakarta Sans";

/// The font of folder paths, also embedded: the family without ligatures,
/// which would redraw a name like `a->b`. It has one weight, medium, and that
/// one stands in for the others.
pub const MONO_FONT_FAMILY: &str = "Ioskeley Mono NL";

/// Line height of text that sets none, the font's own ascent plus descent.
const NATURAL_LINE: f32 = 1.26;

const FONTS: [&[u8]; 6] = [
    include_bytes!("../assets/fonts/PlusJakartaSans-Regular.ttf"),
    include_bytes!("../assets/fonts/PlusJakartaSans-Medium.ttf"),
    include_bytes!("../assets/fonts/PlusJakartaSans-SemiBold.ttf"),
    include_bytes!("../assets/fonts/PlusJakartaSans-Bold.ttf"),
    include_bytes!("../assets/fonts/PlusJakartaSans-ExtraBold.ttf"),
    include_bytes!("../assets/fonts/IoskeleyMonoNL-Medium.ttf"),
];

/// Adds the fonts to the text system and says how glyphs are smoothed.
///
/// Subpixel smoothing would put coloured fringes on the letters where the
/// system asks for it; the design's text is smoothed in shades of grey.
pub(crate) fn install(cx: &mut App) {
    cx.text_system()
        .add_fonts(FONTS.map(Cow::Borrowed).to_vec())
        .expect("the embedded font files are valid");
    cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
}

/// Size, line height, weight and letter spacing of a piece of text.
///
/// The constants and functions are the roles the design uses; the functions
/// are the ones whose size depends on the style. Apply one with
/// [`TypeStyled::type_style`]; letter spacing only takes effect through
/// [`crate::SpacedText`], because GPUI has no such style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypeStyle {
    pub size: Pixels,
    pub line_height: Pixels,
    pub weight: FontWeight,
    pub letter_spacing: Pixels,
}

impl TypeStyle {
    /// The title of a page.
    pub fn page_title() -> Self {
        pick(
            Self::new(32., 40., FontWeight::EXTRA_BOLD).spaced(-0.8),
            Self::new(26., 40., FontWeight::EXTRA_BOLD),
        )
    }
    /// The title of the one thing a page is about.
    pub fn display() -> Self {
        pick(
            Self::new(38., 46., FontWeight::EXTRA_BOLD).spaced(-1.14),
            Self::new(28., 46., FontWeight::EXTRA_BOLD),
        )
    }
    /// The same in a narrow window.
    pub fn display_compact() -> Self {
        pick(
            Self::new(28., 36., FontWeight::EXTRA_BOLD).spaced(-0.84),
            Self::new(24., 36., FontWeight::EXTRA_BOLD),
        )
    }
    /// The headline of a landing page.
    pub const HERO: Self = Self::new(46., 54., FontWeight::EXTRA_BOLD).spaced(-1.6);
    /// The headline of a landing page in a narrow window.
    pub const HERO_COMPACT: Self = Self::new(34., 42., FontWeight::EXTRA_BOLD).spaced(-1.);
    /// A large figure.
    pub const FIGURE: Self = Self::new(36., 44., FontWeight::EXTRA_BOLD).spaced(-1.08);
    /// The heading over a page's main list.
    pub const HEADING: Self = Self::new(22., 30., FontWeight::EXTRA_BOLD).spaced(-0.44);
    /// The app's name beside its mark.
    pub const BRAND: Self = Self::new(19., 26., FontWeight::EXTRA_BOLD).spaced(-0.38);
    /// The heading of a section.
    pub const SECTION: Self = Self::new(18., 26., FontWeight::EXTRA_BOLD).spaced(-0.18);
    /// The heading of a panel or a card.
    pub const PANEL: Self = Self::new(16., 24., FontWeight::EXTRA_BOLD).spaced(-0.16);
    /// The lead paragraph of a landing page.
    pub const LEAD: Self = Self::new(17., 28., FontWeight::MEDIUM);

    /// Text of a control, one line.
    pub const LABEL: Self = Self::one_line(14., FontWeight::SEMIBOLD);
    /// Text of a control that is active or an action.
    pub const LABEL_STRONG: Self = Self::one_line(14., FontWeight::BOLD);
    /// The label of a large button.
    pub const LABEL_LARGE: Self = Self::one_line(16., FontWeight::EXTRA_BOLD);
    /// Running text.
    pub const BODY: Self = Self::new(14., 22., FontWeight::MEDIUM);
    /// A message that stands alone.
    pub const MESSAGE: Self = Self::new(14., 22., FontWeight::SEMIBOLD);
    /// Second lines and descriptions.
    pub const CAPTION: Self = Self::new(13., 20., FontWeight::MEDIUM);
    /// The smallest text that is still read as a sentence.
    pub const SMALL: Self = Self::new(12.5, 18., FontWeight::MEDIUM);
    /// A fact in a pill.
    pub const PILL: Self = Self::one_line(13., FontWeight::SEMIBOLD);
    /// A status in a badge.
    pub const BADGE: Self = Self::new(12., 20., FontWeight::BOLD);

    pub const fn new(size: f32, line_height: f32, weight: FontWeight) -> Self {
        Self {
            size: px(size),
            line_height: px(line_height),
            weight,
            letter_spacing: px(0.),
        }
    }

    const fn one_line(size: f32, weight: FontWeight) -> Self {
        Self::new(size, size * NATURAL_LINE, weight)
    }

    /// The same style with `letter_spacing` added after every character.
    pub const fn spaced(mut self, letter_spacing: f32) -> Self {
        self.letter_spacing = px(letter_spacing);
        self
    }

    /// The same style in another weight.
    pub const fn weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }
}

/// `weight` as the style in use sets it: one step lighter in Graphite.
pub fn weight(weight: FontWeight) -> FontWeight {
    match style() {
        Style::Soft => weight,
        Style::Graphite => FontWeight((weight.0 - 100.).max(FontWeight::NORMAL.0)),
    }
}

/// Applies a [`TypeStyle`] to anything GPUI can style.
pub trait TypeStyled: Styled + Sized {
    fn type_style(self, style: TypeStyle) -> Self {
        self.text_size(style.size)
            .line_height(style.line_height)
            .font_weight(weight(style.weight))
    }

    /// Text that is mostly figures: counts, sizes, dates, a place in a list.
    fn figures(self) -> Self {
        match style() {
            Style::Soft => self,
            Style::Graphite => self.font_family(MONO_FONT_FAMILY),
        }
    }

    /// The text every page starts from: 14 px, regular, 1.25 lines.
    fn base_text(self) -> Self {
        self.text_size(px(14.))
            .line_height(relative(1.25))
            .font_weight(FontWeight::NORMAL)
    }
}

impl<T: Styled + Sized> TypeStyled for T {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A misspelt family is not an error: the system's own font would show up
    /// in its place.
    #[test]
    fn the_families_are_named_like_the_embedded_fonts() {
        for family in [FONT_FAMILY, MONO_FONT_FAMILY] {
            let name: Vec<u8> = family.encode_utf16().flat_map(u16::to_be_bytes).collect();
            assert!(
                FONTS
                    .iter()
                    .any(|font| font.windows(name.len()).any(|it| it == name)),
                "{family}"
            );
        }
    }
}
