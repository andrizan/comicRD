//! The menu that drops from a button.
//!
//! The Kit has one too (`PopupMenu`), but its outline, row height and check
//! mark are fixed, and none of them can be brought to the design through the
//! theme. This one keeps the Kit's popup placement and draws its own surface.

use std::{cell::Cell, rc::Rc};

use gpui_kit::base::{Popup, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Bounds, Context, ElementId, Entity, FocusHandle, KeyDownEvent,
    MouseButton, Pixels, Role, SharedString, Toggled, Window, div, px,
};

use super::{PressHandler, Pressable, SoftButton, SoftIconButton};
use crate::{
    AppIcon, PaletteExt as _, TypeStyled as _, shadow,
    tokens::{radius, size, space},
};

/// One entry of a [`SoftMenu`].
pub struct MenuItem(Entry);

enum Entry {
    Separator,
    Action(Action),
}

struct Action {
    label: SharedString,
    icon: Option<AppIcon>,
    checked: Option<bool>,
    disabled: bool,
    on_press: PressHandler,
}

impl MenuItem {
    pub fn new(
        label: impl Into<SharedString>,
        on_press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self(Entry::Action(Action {
            label: label.into(),
            icon: None,
            checked: None,
            disabled: false,
            on_press: Rc::new(on_press),
        }))
    }

    /// A line between groups of entries.
    pub fn separator() -> Self {
        Self(Entry::Separator)
    }

    pub fn icon(mut self, icon: AppIcon) -> Self {
        if let Entry::Action(action) = &mut self.0 {
            action.icon = Some(icon);
        }
        self
    }

    /// Makes the entry one of several choices, and says whether it is the
    /// current one. The menu opens with the current choice highlighted.
    pub fn checked(mut self, checked: bool) -> Self {
        if let Entry::Action(action) = &mut self.0 {
            action.checked = Some(checked);
        }
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        if let Entry::Action(action) = &mut self.0 {
            action.disabled = disabled;
        }
        self
    }

    /// Whether the pointer or the keyboard can land on it.
    fn is_target(&self) -> bool {
        matches!(&self.0, Entry::Action(action) if !action.disabled)
    }

    fn is_current(&self) -> bool {
        matches!(&self.0, Entry::Action(action) if action.checked == Some(true))
    }
}

/// Whether a menu is open, and the entry the keyboard is on.
///
/// A menu keeps its own unless it is given one with [`SoftMenu::state`],
/// which lets something else open it too, such as a right click on the row
/// the menu's button sits in.
pub struct MenuState {
    open: bool,
    /// `None` until the first render after opening, which knows the entries.
    highlighted: Option<Option<usize>>,
    focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
}

impl MenuState {
    pub fn new(cx: &mut App) -> Self {
        Self {
            open: false,
            highlighted: None,
            focus: cx.focus_handle(),
            previous_focus: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open {
            self.close(window, cx);
        } else {
            self.open(window, cx);
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open {
            return;
        }
        self.open = true;
        self.highlighted = None;
        self.previous_focus = window.focused(cx);
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        // Whoever took the focus in the meantime keeps it.
        if self.focus.contains_focused(window, cx) {
            match self.previous_focus.take() {
                Some(previous) => previous.focus(window, cx),
                None => window.blur(cx),
            }
        }
        cx.notify();
    }

    fn highlight(&mut self, entry: Option<usize>, cx: &mut Context<Self>) {
        if self.highlighted != Some(entry) {
            self.highlighted = Some(entry);
            cx.notify();
        }
    }
}

/// Where the highlight goes for a key, `None` for a key that does not move it.
/// `targets` says for each entry whether it can be highlighted.
fn moved_highlight(key: &str, from: Option<usize>, targets: &[bool]) -> Option<usize> {
    let next = |start: usize| (start..targets.len()).find(|&ix| targets[ix]);
    let previous = |end: usize| (0..end).rev().find(|&ix| targets[ix]);
    match key {
        "down" => next(from.map_or(0, |ix| ix + 1)).or_else(|| next(0)),
        "up" => previous(from.unwrap_or(0)).or_else(|| previous(targets.len())),
        "home" => next(0),
        "end" => previous(targets.len()),
        _ => None,
    }
}

/// A control that can open a [`SoftMenu`].
pub trait MenuTrigger: IntoElement + 'static {
    /// Shows whether the menu is open and calls `toggle` when pressed.
    fn opens(self, open: bool, toggle: PressHandler) -> Self;
}

impl MenuTrigger for Pressable {
    fn opens(self, open: bool, toggle: PressHandler) -> Self {
        self.expanded(open).on_press_rc(toggle)
    }
}

impl MenuTrigger for SoftButton {
    fn opens(self, open: bool, toggle: PressHandler) -> Self {
        SoftButton::opens(self, open, toggle)
    }
}

impl MenuTrigger for SoftIconButton {
    fn opens(self, open: bool, toggle: PressHandler) -> Self {
        SoftIconButton::opens(self, open, toggle)
    }
}

type Trigger = Box<dyn FnOnce(bool, PressHandler) -> AnyElement>;
type Items = Box<dyn FnOnce(&mut Window, &mut App) -> Vec<MenuItem>>;

/// A control with a menu that drops from its right edge.
///
/// Up, Down, Home and End move, Enter and Space choose, Escape and a press
/// elsewhere close. Choosing an entry closes the menu first and then runs it.
#[derive(IntoElement)]
pub struct SoftMenu {
    id: ElementId,
    anchor: Anchor,
    state: Option<Entity<MenuState>>,
    trigger: Trigger,
    items: Option<Items>,
}

impl SoftMenu {
    pub fn new(id: impl Into<ElementId>, trigger: impl MenuTrigger) -> Self {
        Self {
            id: id.into(),
            anchor: Anchor::TopRight,
            state: None,
            trigger: Box::new(|open, toggle| trigger.opens(open, toggle).into_any_element()),
            items: None,
        }
    }

    /// The corner of the menu that meets the control, top right by default.
    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }

    /// Uses a state the caller holds, so other events can open the menu.
    pub fn state(mut self, state: &Entity<MenuState>) -> Self {
        self.state = Some(state.clone());
        self
    }

    /// The entries. Asked for only while the menu is open.
    pub fn items(
        mut self,
        items: impl FnOnce(&mut Window, &mut App) -> Vec<MenuItem> + 'static,
    ) -> Self {
        self.items = Some(Box::new(items));
        self
    }
}

impl RenderOnce for SoftMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = match self.state {
            Some(state) => state,
            None => {
                window.use_keyed_state((self.id.clone(), "menu"), cx, |_, cx| MenuState::new(cx))
            }
        };
        let open = state.read(cx).open;
        let toggle: PressHandler = Rc::new({
            let state = state.clone();
            move |window, cx| state.update(cx, |state, cx| state.toggle(window, cx))
        });
        let popup = Popup::new(self.id, (self.trigger)(open, toggle))
            .anchor(self.anchor)
            .offset(space::XS);
        if !open {
            return popup;
        }
        let items = self
            .items
            .map(|items| items(window, cx))
            .unwrap_or_default();
        let trigger = Rc::new(Cell::new(Bounds::default()));
        popup
            .on_position({
                let trigger = trigger.clone();
                move |_, bounds| trigger.set(bounds)
            })
            .content(surface(state, items, trigger, cx))
    }
}

fn surface(
    state: Entity<MenuState>,
    items: Vec<MenuItem>,
    trigger: Rc<Cell<Bounds<Pixels>>>,
    cx: &mut App,
) -> impl IntoElement {
    let palette = cx.palette();
    // The first render after opening is the first to know the entries.
    let highlighted = state
        .read(cx)
        .highlighted
        .unwrap_or_else(|| items.iter().position(MenuItem::is_current));
    let focus = state.read(cx).focus.clone();
    let targets: Vec<bool> = items.iter().map(MenuItem::is_target).collect();
    let handlers: Vec<Option<PressHandler>> = items
        .iter()
        .map(|item| match &item.0 {
            Entry::Action(action) => Some(action.on_press.clone()),
            Entry::Separator => None,
        })
        .collect();

    let on_key = {
        let state = state.clone();
        move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            if event.keystroke.modifiers.modified() {
                return;
            }
            let key = event.keystroke.key.as_str();
            match key {
                "escape" => state.update(cx, |state, cx| state.close(window, cx)),
                "enter" | "space" => {
                    let chosen = highlighted.filter(|&ix| targets[ix]);
                    if let Some(on_press) = chosen.and_then(|ix| handlers[ix].clone()) {
                        state.update(cx, |state, cx| state.close(window, cx));
                        on_press(window, cx);
                    }
                }
                _ => match moved_highlight(key, highlighted, &targets) {
                    Some(ix) => state.update(cx, |state, cx| state.highlight(Some(ix), cx)),
                    None => return,
                },
            }
            cx.stop_propagation();
        }
    };

    let has_icons = items
        .iter()
        .any(|item| matches!(&item.0, Entry::Action(Action { icon: Some(_), .. })));
    div()
        .id("menu")
        .test_support()
        .role(Role::Menu)
        .occlude()
        .track_focus(&focus)
        .on_key_down(on_key)
        .on_mouse_down_out({
            let state = state.clone();
            move |event, window, cx| {
                // A press on the menu's own button is a click in the making,
                // and that click closes the menu. Closing it here already
                // would make the click open it again.
                if !trigger.get().contains(&event.position) {
                    state.update(cx, |state, cx| state.close(window, cx));
                }
            }
        })
        .min_w(px(150.))
        .max_w(px(250.))
        .py(px(3.))
        .px(space::XS)
        .rounded(radius::popup())
        .border_1()
        .border_color(palette.border)
        .bg(palette.card)
        .shadow(shadow::control(palette))
        .base_text()
        .text_color(palette.foreground)
        .children(items.into_iter().enumerate().map(|(ix, item)| {
            match item.0 {
                Entry::Separator => div()
                    .my(px(3.))
                    .mx(-space::XS)
                    .h(px(1.))
                    .bg(palette.line)
                    .into_any_element(),
                Entry::Action(action) => {
                    row(ix, action, highlighted == Some(ix), has_icons, &state, cx)
                        .into_any_element()
                }
            }
        }))
}

fn row(
    ix: usize,
    action: Action,
    highlighted: bool,
    has_icons: bool,
    state: &Entity<MenuState>,
    cx: &App,
) -> impl IntoElement {
    let palette = cx.palette();
    let ink = if action.disabled {
        palette.disabled(palette.foreground)
    } else {
        palette.foreground
    };
    div()
        .id(ix)
        .test_support()
        .role(if action.checked.is_some() {
            Role::MenuItemRadio
        } else {
            Role::MenuItem
        })
        .aria_label(action.label.clone())
        .aria_selected(highlighted)
        .when_some(action.checked, |this, checked| {
            this.aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
        })
        .flex()
        .items_center()
        .gap(space::SM)
        .h(px(31.))
        .pl(px(10.))
        .pr(px(5.))
        .rounded(radius::item())
        .text_color(ink)
        .when(highlighted, |this| this.bg(palette.secondary))
        .when(!action.disabled, |this| {
            let on_press = action.on_press;
            this.cursor_pointer()
                .on_mouse_move({
                    let state = state.clone();
                    move |_, _, cx| state.update(cx, |state, cx| state.highlight(Some(ix), cx))
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click({
                    let state = state.clone();
                    move |_, window, cx| {
                        state.update(cx, |state, cx| state.close(window, cx));
                        on_press(window, cx);
                    }
                })
        })
        .when(has_icons, |this| {
            this.child(
                div()
                    .flex_none()
                    .size(size::ICON_SMALL)
                    .children(action.icon.map(|icon| icon.draw(size::ICON_SMALL, ink))),
            )
        })
        .child(div().flex_1().min_w_0().truncate().child(action.label))
        .when(action.checked == Some(true), |this| {
            this.child(AppIcon::Check.draw(size::ICON_SMALL, palette.primary))
        })
}

#[cfg(test)]
mod tests {
    use super::moved_highlight;

    #[test]
    fn keys_skip_what_cannot_be_chosen_and_wrap() {
        // Entry 0 is disabled, entry 2 is a separator.
        let targets = [false, true, false, true];
        assert_eq!(moved_highlight("down", None, &targets), Some(1));
        assert_eq!(moved_highlight("down", Some(1), &targets), Some(3));
        assert_eq!(moved_highlight("down", Some(3), &targets), Some(1));
        assert_eq!(moved_highlight("up", None, &targets), Some(3));
        assert_eq!(moved_highlight("up", Some(1), &targets), Some(3));
        assert_eq!(moved_highlight("home", Some(3), &targets), Some(1));
        assert_eq!(moved_highlight("end", Some(1), &targets), Some(3));
        assert_eq!(moved_highlight("a", Some(1), &targets), None);
        assert_eq!(moved_highlight("down", None, &[]), None);
    }
}
