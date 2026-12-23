//! The segmented control: one choice out of a few, all visible.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    App, ElementId, FontWeight, Pixels, SharedString, Window, div, px, transparent_black,
};

use super::{ChangeHandler, Pressable};
use crate::{
    AppIcon, PaletteExt as _, TypeStyle, TypeStyled as _, shadow,
    tokens::{radius, size, space},
};

/// How thick the accent ring of the selected segment is.
const RING: Pixels = px(1.5);

/// One option of a [`SoftSegmented`] control.
#[derive(Clone, Debug)]
pub struct Segment<T> {
    value: T,
    label: Option<SharedString>,
    icon: Option<AppIcon>,
    tooltip: Option<SharedString>,
    count: Option<usize>,
}

impl<T> Segment<T> {
    pub fn new(value: T, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: Some(label.into()),
            icon: None,
            tooltip: None,
            count: None,
        }
    }

    /// A segment that is only an icon. Its tooltip is also its spoken name.
    pub fn icon_only(value: T, icon: AppIcon, tooltip: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: None,
            icon: Some(icon),
            tooltip: Some(tooltip.into()),
            count: None,
        }
    }

    pub fn icon(mut self, icon: AppIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// A muted count after the label.
    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }

    fn name(&self) -> SharedString {
        match (&self.label, &self.tooltip, self.count) {
            (Some(label), _, Some(count)) => format!("{label} {count}").into(),
            (_, Some(tooltip), _) => tooltip.clone(),
            (label, ..) => label.clone().unwrap_or_default(),
        }
    }
}

/// A 44 px track of segments; the selected one is a raised white pill with a
/// 1.5 px accent ring.
#[derive(IntoElement)]
pub struct SoftSegmented<T: Clone + PartialEq + 'static> {
    id: ElementId,
    segments: Vec<Segment<T>>,
    value: T,
    on_change: Option<ChangeHandler<T>>,
}

impl<T: Clone + PartialEq + 'static> SoftSegmented<T> {
    pub fn new(id: impl Into<ElementId>, value: T) -> Self {
        Self {
            id: id.into(),
            segments: Vec::new(),
            value,
            on_change: None,
        }
    }

    pub fn segment(mut self, segment: Segment<T>) -> Self {
        self.segments.push(segment);
        self
    }

    pub fn segments(mut self, segments: impl IntoIterator<Item = Segment<T>>) -> Self {
        self.segments.extend(segments);
        self
    }

    /// Reports the segment that was pressed, also the one already selected.
    pub fn on_change(mut self, handler: impl Fn(T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for SoftSegmented<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let mut raised = shadow::control(palette);
        raised.extend(shadow::border_remainder(RING, palette.primary, window));
        let segments = self.segments.into_iter().enumerate().map(|(ix, segment)| {
            let selected = segment.value == self.value;
            let icon_only = segment.label.is_none();
            let ink = match (selected, icon_only) {
                (true, true) => palette.secondary_foreground,
                (true, false) => palette.foreground,
                (false, _) => palette.muted_foreground,
            };
            let on_change = self.on_change.clone();
            let value = segment.value.clone();
            Pressable::new(ix)
                .label(segment.name())
                .toggled(selected)
                .when_some(segment.tooltip.clone(), |this, tooltip| {
                    this.tooltip(tooltip)
                })
                .when_some(on_change, |this, on_change| {
                    this.on_press(move |window, cx| on_change(value.clone(), window, cx))
                })
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h(size::CONTROL_SMALL)
                .map(|this| {
                    if icon_only {
                        this.w(px(40.))
                    } else {
                        this.px(space::LG)
                    }
                })
                .rounded(radius::SMALL)
                // The border is always there, so selecting moves nothing.
                .border(RING)
                .border_color(if selected {
                    palette.primary
                } else {
                    transparent_black()
                })
                .when(selected, |this| {
                    this.bg(palette.card).shadow(raised.clone())
                })
                .type_style(if selected {
                    TypeStyle::LABEL_STRONG
                } else {
                    TypeStyle::LABEL
                })
                .whitespace_nowrap()
                .text_color(ink)
                .children(segment.icon.map(|icon| {
                    let icon_size = if icon_only {
                        size::ICON
                    } else {
                        size::ICON_SMALL
                    };
                    icon.draw(icon_size, ink)
                }))
                .children(segment.label.map(|label| {
                    div()
                        .when(segment.icon.is_some(), |this| this.ml(space::SM))
                        .child(label)
                }))
                .children(segment.count.map(|count| {
                    div()
                        .ml(px(6.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.muted_foreground)
                        .child(count.to_string())
                }))
        });
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .gap(space::XS)
            .h(size::CONTROL)
            .p(space::XS)
            .rounded(radius::CONTROL)
            .bg(palette.muted)
            .children(segments)
    }
}
