//! The soft, tinted shadows. A palette whose shadow colours are transparent
//! has none.

use gpui_kit::{BoxShadow, Hsla, Pixels, Window, black, px};

use crate::{Palette, style::pick};

/// A drop shadow given the way the design writes it.
///
/// The renderer takes a blur radius as the standard deviation itself, where
/// the design's figure is a radius that becomes a deviation of `r / √3 + 0.5`.
/// Passing the figure through unchanged would blur almost twice as wide.
fn drop_shadow(color: Hsla, y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow::new(px(0.), px(y), color)
        .blur_radius(sigma(blur))
        .spread_radius(px(spread))
}

fn sigma(blur: f32) -> Pixels {
    px(blur / 3_f32.sqrt() + 0.5)
}

/// Small controls raised off their surface.
pub fn control(palette: &Palette) -> Vec<BoxShadow> {
    seen(vec![drop_shadow(palette.shadow_soft, 1., 2., 0.)])
}

fn seen(mut shadows: Vec<BoxShadow>) -> Vec<BoxShadow> {
    shadows.retain(|shadow| shadow.color.a > 0.);
    shadows
}

/// Cards at rest.
pub fn card(palette: &Palette) -> Vec<BoxShadow> {
    card_lift(palette, 0.)
}

/// A card on its way from rest (`0.`) to lifted under the pointer (`1.`).
pub fn card_lift(palette: &Palette, lift: f32) -> Vec<BoxShadow> {
    let between = |rest: f32, lifted: f32| rest + (lifted - rest) * lift;
    let contact = palette.shadow_soft.opacity(1. - lift);
    let mut shadows = Vec::with_capacity(2);
    if lift < 1. {
        shadows.push(drop_shadow(contact, 1., 2., 0.));
    }
    shadows.push(drop_shadow(
        palette.shadow,
        between(14., 22.),
        between(32., 44.),
        between(-14., -16.),
    ));
    seen(shadows)
}

/// A bar floating over an image.
pub fn glass() -> Vec<BoxShadow> {
    vec![pick(
        drop_shadow(black().opacity(0.6), 16., 40., -12.),
        drop_shadow(black().opacity(0.55), 16., 40., -14.),
    )]
}

/// A panel floating over an image, higher than a bar.
pub fn glass_panel() -> Vec<BoxShadow> {
    pick(
        vec![drop_shadow(black().opacity(0.75), 28., 70., -16.)],
        glass(),
    )
}

/// A small label floating over an image.
pub fn bubble() -> Vec<BoxShadow> {
    vec![drop_shadow(black().opacity(0.28), 4., 12., 0.)]
}

/// A lone button floating over a page.
pub fn floating(palette: &Palette) -> Vec<BoxShadow> {
    vec![drop_shadow(palette.foreground.opacity(0.18), 8., 20., 0.)]
}

/// The thumb of a switch, `strength` of its full ink.
pub(crate) fn thumb(strength: f32) -> Vec<BoxShadow> {
    vec![drop_shadow(black().opacity(0.3 * strength), 1., 3., 0.)]
}

/// The part of a border that is lost when its width is rounded to whole
/// pixels of the screen, as a faint line along its inner edge.
///
/// GPUI draws a 1.5 px border as one full pixel on a plain screen, which
/// makes the accent rings look thin. Together with this they weigh what the
/// design asks for, at any scale of the screen.
pub(crate) fn border_remainder(width: Pixels, color: Hsla, window: &Window) -> Option<BoxShadow> {
    remainder(width, color, window.scale_factor())
}

fn remainder(width: Pixels, color: Hsla, scale: f32) -> Option<BoxShadow> {
    let wanted = f32::from(width) * scale;
    // GPUI rounds halves down and never below one pixel.
    let drawn = (wanted - 0.5).ceil().max(1.);
    let rest = wanted - drawn;
    (rest > 0.05).then(|| {
        BoxShadow::new(px(0.), px(0.), color.opacity(rest))
            .spread_radius(px((drawn + 1.) / scale))
            .inset()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::{GRAPHITE_DARK, LIGHT};

    #[test]
    fn a_border_keeps_its_weight_on_every_screen() {
        let rest = |scale| {
            remainder(px(1.5), black(), scale)
                .map(|line| (line.color.a, f32::from(line.spread_radius)))
        };
        assert_eq!(rest(1.), Some((0.5, 2.)));
        assert_eq!(rest(1.25), None, "1.875 is drawn as two");
        assert_eq!(rest(1.5), Some((0.25, 2.)));
        assert_eq!(rest(2.), None, "three whole pixels");
    }

    #[test]
    fn a_lifted_card_drops_its_contact_shadow() {
        let palette = &LIGHT;
        assert_eq!(card(palette).len(), 2);
        assert_eq!(card_lift(palette, 1.).len(), 1);
        let half = card_lift(palette, 0.5);
        assert_eq!(half[1].offset.y, px(18.));
        assert!(half[0].color.a < palette.shadow_soft.a);
    }

    #[test]
    fn a_flat_palette_casts_nothing() {
        for lift in [0., 0.5, 1.] {
            assert!(card_lift(&GRAPHITE_DARK, lift).is_empty());
        }
        assert!(control(&GRAPHITE_DARK).is_empty());
    }
}
