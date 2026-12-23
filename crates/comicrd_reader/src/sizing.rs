//! How wide and how tall a page is drawn.
//!
//! The width rules are the Flutter reader's (`_ReaderPageLayout`), so both
//! draw a chapter the same way. Sizes leave here as whole device pixels: a
//! page is then resized straight from its source to exactly that size.

use crate::model::{PageMeta, ViewSpec};

/// Width a page is drawn at with zoom 1, in logical pixels.
pub const PORTRAIT_WIDTH: f64 = 1000.0;
/// Width a spread is drawn at with zoom 1, in logical pixels.
pub const LANDSCAPE_WIDTH: f64 = 1500.0;
/// No page is drawn narrower than this.
pub const MIN_WIDTH: f64 = 240.0;
/// Room kept beside the page.
pub const SIDE_PADDING: f64 = 24.0;
/// A landscape page is a spread only past this aspect ratio ...
const SPREAD_ASPECT: f64 = 1.5;
/// ... and only when it is this much wider than the previous page's longer
/// side.
const SPREAD_GROWTH: f64 = 1.5;
/// The box of a page whose size is not known.
pub const UNKNOWN_SIZE: (u32, u32) = (900, 1300);

fn is_landscape(page: &PageMeta) -> bool {
    page.known_size()
        .is_some_and(|(width, height)| width > height)
}

/// The width a page asks for by its own shape alone.
fn own_width(page: &PageMeta) -> f64 {
    if is_landscape(page) {
        LANDSCAPE_WIDTH
    } else {
        PORTRAIT_WIDTH
    }
}

/// The width a page is drawn at before zoom.
///
/// Landscape is kept for real spreads: a page clearly wider than tall that
/// is also much wider than the page before it. Anything else follows the
/// previous page, so the column stays even.
fn target_width(page: &PageMeta, previous: Option<&PageMeta>, force_portrait: bool) -> f64 {
    if force_portrait {
        return PORTRAIT_WIDTH;
    }
    let Some((width, height)) = page.known_size().filter(|(width, height)| width > height) else {
        return PORTRAIT_WIDTH;
    };
    if f64::from(width) / f64::from(height) <= SPREAD_ASPECT {
        return previous.map_or(PORTRAIT_WIDTH, own_width);
    }
    let Some(previous) = previous else {
        return LANDSCAPE_WIDTH;
    };
    let (previous_width, previous_height) = previous.size.unwrap_or((0, 0));
    let longer = previous_width.max(previous_height);
    if longer > 0 && f64::from(width) > f64::from(longer) * SPREAD_GROWTH {
        LANDSCAPE_WIDTH
    } else {
        own_width(previous)
    }
}

/// The widest a page may be drawn in this view, in logical pixels.
#[must_use]
pub fn max_width(view: &ViewSpec) -> f64 {
    (f64::from(view.width) / f64::from(view.scale) - SIDE_PADDING).max(MIN_WIDTH)
}

/// The width `page` is drawn at, in logical pixels.
#[must_use]
pub fn display_width(page: &PageMeta, previous: Option<&PageMeta>, view: &ViewSpec) -> f64 {
    let wanted = target_width(page, previous, view.force_portrait) * f64::from(view.zoom);
    // `max` then `min` rather than `clamp`: a view without a usable width or
    // zoom must give a narrow page, not a panic.
    wanted.max(MIN_WIDTH).min(max_width(view))
}

/// The size `page` is drawn at, in device pixels: the width from the rules
/// above, the height from the page's own shape.
#[must_use]
pub fn page_size(page: &PageMeta, previous: Option<&PageMeta>, view: &ViewSpec) -> (u32, u32) {
    let logical = display_width(page, previous, view);
    let width = ((logical * f64::from(view.scale)).round() as u32).max(1);
    let (source_width, source_height) = page.known_size().unwrap_or(UNKNOWN_SIZE);
    let (source_width, source_height) = (u64::from(source_width), u64::from(source_height));
    let height = (u64::from(width) * source_height + source_width / 2) / source_width;
    (width, u32::try_from(height).unwrap_or(u32::MAX).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn view(width: u32, zoom: f32, scale: f32) -> ViewSpec {
        ViewSpec {
            width,
            height: 800,
            scale,
            zoom,
            page_gap: 0.0,
            force_portrait: false,
            pad_top: 0.0,
            pad_bottom: 0.0,
        }
    }

    #[test]
    fn a_portrait_page_is_drawn_at_the_portrait_width_times_zoom() {
        let page = PageMeta::sized(800, 1200);
        assert_eq!(display_width(&page, None, &view(4000, 1.0, 1.0)), 1000.0);
        assert_eq!(page_size(&page, None, &view(4000, 0.5, 1.0)), (500, 750));
        // 800x3000 at zoom 0.7 on a 125% screen: 700 logical, 875 device.
        let strip = PageMeta::sized(800, 3000);
        assert_eq!(page_size(&strip, None, &view(1600, 0.7, 1.25)), (875, 3281));
    }

    #[test]
    fn only_a_real_spread_is_drawn_wide() {
        let wide = view(4000, 1.0, 1.0);
        let portrait = PageMeta::sized(800, 1200);
        let spread = PageMeta::sized(2000, 1200);
        let slightly_wide = PageMeta::sized(1300, 1200);
        assert_eq!(display_width(&spread, Some(&portrait), &wide), 1500.0);
        // Wider than tall, but not past the spread ratio: follows the page
        // before it.
        assert_eq!(
            display_width(&slightly_wide, Some(&portrait), &wide),
            1000.0
        );
        assert_eq!(display_width(&slightly_wide, Some(&spread), &wide), 1500.0);
        assert_eq!(display_width(&slightly_wide, None, &wide), 1000.0);
        // A spread with nothing before it is trusted.
        assert_eq!(display_width(&spread, None, &wide), 1500.0);
        // Not much wider than the previous page's longer side: no spread.
        let tall = PageMeta::sized(1000, 1600);
        assert_eq!(display_width(&spread, Some(&tall), &wide), 1000.0);
        let after_spread = PageMeta::sized(2600, 1200);
        assert_eq!(display_width(&after_spread, Some(&spread), &wide), 1500.0);
    }

    #[test]
    fn portrait_mode_draws_every_page_at_the_portrait_width() {
        let forced = ViewSpec {
            force_portrait: true,
            ..view(4000, 1.0, 1.0)
        };
        let spread = PageMeta::sized(2000, 1200);
        assert_eq!(display_width(&spread, None, &forced), 1000.0);
    }

    #[test]
    fn the_width_stays_between_the_minimum_and_the_window() {
        let page = PageMeta::sized(800, 1200);
        // 1200 wide window: 1176 left after the padding.
        assert_eq!(display_width(&page, None, &view(1200, 1.5, 1.0)), 1176.0);
        assert_eq!(display_width(&page, None, &view(1200, 0.2, 1.0)), 240.0);
        // A window narrower than the minimum still gets the minimum.
        assert_eq!(display_width(&page, None, &view(100, 1.0, 1.0)), 240.0);
        // On a 150% screen the same 1200 device pixels are 800 logical.
        assert_eq!(display_width(&page, None, &view(1200, 1.0, 1.5)), 776.0);
    }

    #[test]
    fn a_page_of_unknown_size_gets_the_fallback_box() {
        let wide = view(4000, 1.0, 1.0);
        assert_eq!(page_size(&PageMeta::unknown(), None, &wide), (1000, 1444));
        assert_eq!(
            page_size(&PageMeta::sized(0, 500), None, &wide),
            (1000, 1444)
        );
        // An unknown page before a spread counts as "no longer side".
        let spread = PageMeta::sized(2000, 1200);
        assert_eq!(
            display_width(&spread, Some(&PageMeta::unknown()), &wide),
            1000.0
        );
    }

    #[test]
    fn a_broken_view_gives_a_small_page_instead_of_a_panic() {
        let page = PageMeta::sized(800, 1200);
        for broken in [
            view(1200, f32::NAN, 1.0),
            view(1200, 1.0, 0.0),
            view(0, -1.0, 1.0),
        ] {
            let (width, height) = page_size(&page, None, &broken);
            assert!(width >= 1 && height >= 1);
        }
    }
}
