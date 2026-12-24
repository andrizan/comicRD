//! The progress bar.

use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Hsla, Pixels, Role, SharedString, Window, div, px, relative};

use crate::{PaletteExt as _, tokens::radius};

/// A rounded track filled to a share of its width.
#[derive(IntoElement)]
pub struct SoftProgressBar {
    value: f32,
    height: Pixels,
    color: Option<Hsla>,
    track_color: Option<Hsla>,
    label: Option<(ElementId, SharedString)>,
}

impl SoftProgressBar {
    /// `value` is a share from 0 to 1; anything else is brought into range.
    pub fn new(value: f32) -> Self {
        Self {
            value: share(value),
            height: px(6.),
            color: None,
            track_color: None,
            label: None,
        }
    }

    /// 6 px unless set; the design uses 10 for a summary.
    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    pub fn track_color(mut self, color: Hsla) -> Self {
        self.track_color = Some(color);
        self
    }

    /// Announces the bar under this name, with its value in percent. Without
    /// one it is decoration, for places where the figure is also written out.
    pub fn label(mut self, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        self.label = Some((id.into(), label.into()));
        self
    }
}

/// The nearest share from 0 to 1; nothing for something that is not a number.
fn share(value: f32) -> f32 {
    if value.is_nan() {
        0.
    } else {
        value.clamp(0., 1.)
    }
}

impl RenderOnce for SoftProgressBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui_kit::base::TestSupportExt as _;

        let palette = cx.palette();
        let bar = div()
            .w_full()
            .flex_none()
            .h(self.height)
            .rounded(radius::bar())
            .overflow_hidden()
            .bg(self.track_color.unwrap_or(palette.progress_track))
            .child(
                div()
                    .h_full()
                    .w(relative(self.value))
                    .rounded(radius::bar())
                    .bg(self.color.unwrap_or(palette.progress)),
            );
        match self.label {
            None => bar.into_any_element(),
            Some((id, label)) => {
                let percent = f64::from((self.value * 100.).round());
                bar.id(id)
                    .test_support()
                    .role(Role::ProgressIndicator)
                    .aria_label(label)
                    .aria_numeric_value(percent)
                    .aria_min_numeric_value(0.)
                    .aria_max_numeric_value(100.)
                    .aria_value(format!("{percent}%"))
                    .into_any_element()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn a_share_stays_between_nothing_and_everything() {
        assert_eq!(share(1.8), 1.);
        assert_eq!(share(-1.), 0.);
        assert_eq!(share(0.4), 0.4);
        assert_eq!(share(f32::NAN), 0.);
    }
}
