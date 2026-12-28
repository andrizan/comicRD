//! The question before something that cannot be undone, and the notice when
//! something went wrong.

use std::rc::Rc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogEntrance;
use gpui_kit::prelude::*;
use gpui_kit::{App, FontWeight, SharedString, Window, div, px};

use super::{PressHandler, SoftButton};
use crate::{
    AppIcon, PaletteExt as _, TypeStyle, TypeStyled as _,
    tokens::{radius, space},
};

/// The texts of a confirmation and what happens when it is given.
#[derive(Clone)]
pub struct Confirm {
    title: SharedString,
    body: SharedString,
    cancel_label: SharedString,
    confirm_label: SharedString,
    confirm_icon: Option<AppIcon>,
    on_confirm: PressHandler,
}

impl Confirm {
    pub fn new(
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
        cancel_label: impl Into<SharedString>,
        confirm_label: impl Into<SharedString>,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            cancel_label: cancel_label.into(),
            confirm_label: confirm_label.into(),
            confirm_icon: None,
            on_confirm: Rc::new(on_confirm),
        }
    }

    pub fn icon(mut self, icon: AppIcon) -> Self {
        self.confirm_icon = Some(icon);
        self
    }
}

/// Asks in a dialog over the whole window. Escape and Cancel close it without
/// doing anything; a press beside it does nothing, so a stray click cannot
/// answer.
pub fn open_confirm(confirm: Confirm, window: &mut Window, cx: &mut App) {
    open(confirm.title, confirm.body, window, cx, move || {
        let on_confirm = confirm.on_confirm.clone();
        vec![
            SoftButton::new("cancel", confirm.cancel_label.clone())
                .on_press(|window, cx| window.close_dialog(cx)),
            SoftButton::new("confirm", confirm.confirm_label.clone())
                .primary()
                .when_some(confirm.confirm_icon, |this, icon| this.icon(icon))
                .on_press(move |window, cx| {
                    window.close_dialog(cx);
                    on_confirm(window, cx);
                }),
        ]
    });
}

/// Says something that must not be missed, in the same dialog with nothing to
/// decide.
pub fn open_notice(
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    close_label: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    let close_label = close_label.into();
    open(title.into(), body.into(), window, cx, move || {
        vec![
            SoftButton::new("close", close_label.clone())
                .primary()
                .on_press(|window, cx| window.close_dialog(cx)),
        ]
    });
}

fn open(
    title: SharedString,
    body: SharedString,
    window: &mut Window,
    cx: &mut App,
    buttons: impl Fn() -> Vec<SoftButton> + 'static,
) {
    window.open_dialog(cx, move |dialog, _, cx| {
        let palette = cx.palette();
        dialog
            .width(px(440.))
            .centered()
            .close_button(false)
            .overlay_closable(false)
            .entrance(DialogEntrance::Fade)
            .p_0()
            .rounded(radius::popup())
            .border_color(palette.border)
            .bg(palette.card)
            .shadow(Vec::new())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .pt(space::XXL)
                    .px(space::XXL)
                    .pb(space::XL)
                    .child(
                        div()
                            .type_style(TypeStyle::new(16., 20., FontWeight::SEMIBOLD))
                            .text_color(palette.foreground)
                            .child(title.clone()),
                    )
                    .child(
                        div()
                            .mt(space::SM)
                            .base_text()
                            .text_color(palette.muted_foreground)
                            .child(body.clone()),
                    )
                    .child(
                        div()
                            .mt(space::XL)
                            .flex()
                            .flex_wrap()
                            .justify_end()
                            .gap(px(10.))
                            .children(buttons()),
                    ),
            )
    });
}
