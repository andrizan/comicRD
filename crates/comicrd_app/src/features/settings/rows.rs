//! What the settings are made of: a card with rows, each with a name, what it
//! does, and its control.

use comicrd_ui::{
    AppIcon, PaletteExt as _, SoftCard, SoftSlider, TypeStyle, TypeStyled as _, tokens::radius,
};
use gpui_kit::{prelude::*, *};

/// Rows separated by hairlines.
pub fn card(rows: impl IntoIterator<Item = Row>, width: f32, cx: &App) -> SoftCard {
    let line = cx.palette().line;
    SoftCard::new()
        .radius(radius::large())
        .overflow_hidden()
        .w(px(width))
        .children(rows.into_iter().enumerate().map(|(at, row)| {
            row.draw(width, cx)
                .when(at > 0, |this| this.border_t_1().border_color(line))
        }))
}

pub struct Row {
    title: SharedString,
    description: Option<AnyElement>,
    control: AnyElement,
    /// Shown under the title and control: a field, progress, a result.
    below: Option<AnyElement>,
    /// Sliders get a fixed width; buttons size themselves.
    control_width: Option<f32>,
}

impl Row {
    pub fn new(title: impl Into<SharedString>, control: impl IntoElement) -> Self {
        Self {
            title: title.into(),
            description: None,
            control: control.into_any_element(),
            below: None,
            control_width: None,
        }
    }

    pub fn description(mut self, description: impl IntoElement) -> Self {
        self.description = Some(description.into_any_element());
        self
    }

    pub fn below(mut self, below: Option<impl IntoElement>) -> Self {
        self.below = below.map(IntoElement::into_any_element);
        self
    }

    fn control_width(mut self, width: f32) -> Self {
        self.control_width = Some(width);
        self
    }

    fn draw(self, width: f32, cx: &App) -> Div {
        let palette = *cx.palette();
        let room = width - 48.;
        let narrow = room < 560.;
        let label = div()
            .min_w_0()
            .child(
                div()
                    .type_style(TypeStyle::new(15., 24., FontWeight::BOLD))
                    .text_color(palette.foreground)
                    .child(self.title),
            )
            .children(self.description.map(|description| {
                div()
                    .type_style(TypeStyle::CAPTION)
                    .text_color(palette.muted_foreground)
                    .child(description)
            }));
        let control = div()
            .flex_none()
            .when_some(self.control_width, |this, wanted| {
                this.w(px(if narrow {
                    room
                } else {
                    wanted.min(room * 0.55)
                }))
            })
            .child(self.control);
        let head = if narrow {
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap_3()
                .child(label)
                .child(control)
        } else {
            div()
                .flex()
                .items_center()
                .gap_6()
                .child(label.flex_1())
                .child(control)
        };
        div()
            .px_6()
            .py_5()
            .child(head)
            .children(self.below.map(|below| div().mt_3().child(below)))
    }
}

/// A setting on a scale, with its value beside the slider.
pub struct Scale {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub shown: String,
    pub value: f32,
    pub range: (f32, f32),
    pub step: f32,
}

impl Scale {
    pub fn row(self, on_change: impl Fn(f32, &mut App) + 'static, cx: &App) -> Row {
        let slider = SoftSlider::new(self.id, self.title, self.value)
            .range(self.range.0, self.range.1)
            .step(self.step)
            .on_change(move |value, _, cx| on_change(value, cx));
        Row::new(
            self.title,
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(div().flex_1().min_w_0().child(slider))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .justify_end()
                        .w(px(52.))
                        .type_style(TypeStyle::LABEL_STRONG)
                        .text_color(cx.palette().foreground)
                        .child(self.shown),
                ),
        )
        .description(self.description)
        .control_width(340.)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Muted,
    Success,
    Error,
    Accent,
}

/// A line that says how something stands, with a dot or a tick before it.
pub fn status_line(line: impl Into<SharedString>, tone: Tone, dot: bool, cx: &App) -> Div {
    let palette = cx.palette();
    let color = match tone {
        Tone::Muted => palette.muted_foreground,
        Tone::Success => palette.success,
        Tone::Error => palette.destructive,
        Tone::Accent => palette.secondary_foreground,
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .when(dot, |this| {
            this.child(div().flex_none().size(px(7.)).rounded_full().bg(color))
        })
        .when(!dot && tone == Tone::Success, |this| {
            this.child(AppIcon::Check.draw(px(14.), color))
        })
        .child(
            div()
                .min_w_0()
                .type_style(TypeStyle::CAPTION.weight(FontWeight::SEMIBOLD))
                .text_color(color)
                .child(line.into()),
        )
}
