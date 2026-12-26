//! The app's mark.

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Hsla, Window, div, px};

use crate::{PaletteExt as _, pick};

/// A 40 px tile holding a white page with panels, in the colours of the style.
#[derive(Default, IntoElement)]
pub struct BrandMark;

fn block(left: f32, top: f32, width: f32, height: f32, corner: f32, color: Hsla) -> Div {
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(width))
        .h(px(height))
        .rounded(px(corner))
        .bg(color)
}

impl RenderOnce for BrandMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let brand = cx.palette().brand;
        div()
            .relative()
            .flex_none()
            .size(px(40.))
            .rounded(pick(px(12.), px(8.)))
            .bg(brand.tile)
            .child(block(11., 8., 18., 24., 3.5, brand.page))
            .child(block(14., 11., 12., 7., 1.5, brand.ink))
            .child(block(14., 20., 5., 9., 1.5, brand.amber))
            .child(block(21., 20., 5., 4., 1.5, brand.tint))
            .child(block(21., 25., 5., 4., 1.5, brand.black))
    }
}
