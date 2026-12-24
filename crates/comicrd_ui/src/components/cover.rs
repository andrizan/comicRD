//! A picture with rounded corners, or an icon while there is none.

use gpui_kit::base::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Corners, ImageSource, ObjectFit, Pixels, StyleRefinement, Window, div, img, px,
};

use crate::{AppIcon, PaletteExt as _, tokens::radius};

/// Fills the box it is given and crops what does not fit.
///
/// Pass the picture once it is decoded; until then, and when it cannot be
/// read, the placeholder icon stands in its place.
#[derive(IntoElement)]
pub struct Cover {
    style: StyleRefinement,
    image: Option<ImageSource>,
    corners: Corners<Pixels>,
    placeholder: AppIcon,
    placeholder_size: Pixels,
}

impl Cover {
    pub fn new() -> Self {
        Self {
            style: StyleRefinement::default(),
            image: None,
            corners: Corners::all(radius::medium()),
            placeholder: AppIcon::Library,
            placeholder_size: px(28.),
        }
    }

    /// The picture, if it has arrived.
    pub fn image(mut self, image: Option<impl Into<ImageSource>>) -> Self {
        self.image = image.map(Into::into);
        self
    }

    pub fn radius(mut self, radius: Pixels) -> Self {
        self.corners = Corners::all(radius);
        self
    }

    /// Round at the top only, for a cover something is attached to below.
    pub fn top_radius(mut self, radius: Pixels) -> Self {
        self.corners = Corners {
            top_left: radius,
            top_right: radius,
            ..Default::default()
        };
        self
    }

    pub fn placeholder(mut self, icon: AppIcon) -> Self {
        self.placeholder = icon;
        self
    }

    pub fn placeholder_size(mut self, size: Pixels) -> Self {
        self.placeholder_size = size;
        self
    }
}

impl Default for Cover {
    fn default() -> Self {
        Self::new()
    }
}

impl Styled for Cover {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

fn rounded<E: Styled>(element: E, corners: Corners<Pixels>) -> E {
    element
        .rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_br(corners.bottom_right)
        .rounded_bl(corners.bottom_left)
}

impl RenderOnce for Cover {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let icon = self
            .placeholder
            .draw(self.placeholder_size, palette.muted_foreground);
        let corners = self.corners;
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .map(|this| rounded(this, corners))
            .bg(palette.muted)
            .refine_style(&self.style)
            .map(|this| match self.image {
                None => this.child(icon),
                // The picture rounds its own corners: that costs nothing,
                // where clipping it to the box would add a mask per cover.
                Some(image) => this.child(
                    img(image)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .map(|this| rounded(this, corners))
                        .object_fit(ObjectFit::Cover)
                        .with_fallback(move || {
                            div()
                                .flex()
                                .size_full()
                                .items_center()
                                .justify_center()
                                .child(icon.clone())
                                .into_any_element()
                        }),
                ),
            })
    }
}
