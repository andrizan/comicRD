//! The search input.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, ElementId, Entity, FontWeight, SharedString, StyleRefinement, Subscription,
    Window, div, px, relative,
};

use gpui_kit::base::StyledExt as _;

use super::{ChangeHandler, SoftIconButton};
use crate::{
    AppIcon, PaletteExt as _, shadow,
    tokens::{radius, size, space},
    weight,
};

/// An input with a leading glass and a button that clears it.
///
/// The text lives in the Kit's `InputState`, which the page creates with its
/// placeholder and keeps. Give the field a width like any element; it is
/// 320 px wide unless told otherwise.
#[derive(IntoElement)]
pub struct SearchField {
    id: ElementId,
    style: StyleRefinement,
    state: Entity<InputState>,
    filled: bool,
    clear_label: SharedString,
    on_change: Option<ChangeHandler<SharedString>>,
}

impl SearchField {
    /// `clear_label` is the tooltip and spoken name of the clear button.
    pub fn new(
        id: impl Into<ElementId>,
        state: &Entity<InputState>,
        clear_label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            style: StyleRefinement::default(),
            state: state.clone(),
            filled: false,
            clear_label: clear_label.into(),
            on_change: None,
        }
    }

    /// A filled box without an outline, for use on a card.
    pub fn filled(mut self) -> Self {
        self.filled = true;
        self
    }

    /// Reports the text after every edit, and an empty one when cleared.
    /// Waiting for a pause in the typing is up to the page.
    pub fn on_change(
        mut self,
        handler: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Styled for SearchField {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Forwards the input's edits to the handler of the latest render.
struct Listener {
    on_change: Rc<RefCell<Option<ChangeHandler<SharedString>>>>,
    _changes: Subscription,
}

impl Listener {
    fn new(state: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let on_change: Rc<RefCell<Option<ChangeHandler<SharedString>>>> = Rc::default();
        let changes = window.subscribe(state, cx, {
            let on_change = on_change.clone();
            move |state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    let handler = on_change.borrow().clone();
                    if let Some(handler) = handler {
                        handler(state.read(cx).value(), window, cx);
                    }
                }
            }
        });
        Self {
            on_change,
            _changes: changes,
        }
    }
}

impl RenderOnce for SearchField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let state = self.state;
        // Keyed by the state as well: another state needs another listener.
        let key = (self.id.clone(), format!("changes-{}", state.entity_id()));
        let listener =
            window.use_keyed_state(key, cx, |window, cx| Listener::new(&state, window, cx));
        *listener.read(cx).on_change.borrow_mut() = self.on_change;

        let empty = state.read(cx).value().is_empty();
        let muted = palette.muted_foreground;
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .w(px(320.))
            .h(size::control())
            .pl(space::LG)
            .rounded(radius::control())
            .map(|this| {
                if self.filled {
                    this.bg(palette.muted)
                } else {
                    this.bg(palette.card)
                        .border_1()
                        .border_color(palette.border)
                        .shadow(shadow::control(palette))
                }
            })
            .refine_style(&self.style)
            // Pressing the glass or the padding is meant for the input.
            .cursor_text()
            .on_click({
                let state = state.clone();
                move |_, window, cx| state.update(cx, |state, cx| state.focus(window, cx))
            })
            .child(AppIcon::Search.draw(size::ICON, muted))
            .child(
                Input::new(&state)
                    .id("input")
                    .appearance(false)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pt_0()
                    // The design's text sits a pixel above the middle.
                    .pb(px(2.))
                    .pl(px(14.))
                    .pr(if empty { space::LG } else { space::XS })
                    .text_size(px(14.))
                    .line_height(relative(1.26))
                    .font_weight(weight(FontWeight::MEDIUM))
                    .text_color(palette.foreground),
            )
            .when(!empty, |this| {
                this.child(
                    div().flex_none().mr(space::XS).child(
                        SoftIconButton::new("clear", AppIcon::Close, self.clear_label)
                            .size(size::CONTROL_SMALL)
                            .icon_size(size::ICON_SMALL)
                            .ghost()
                            .on_press(move |window, cx| {
                                // An edit like any other, so it is reported.
                                state.update(cx, |state, cx| {
                                    state.clean(window, cx);
                                    state.focus(window, cx);
                                });
                            }),
                    ),
                )
            })
    }
}
