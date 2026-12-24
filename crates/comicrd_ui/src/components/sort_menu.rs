//! The sort control: a field picked from a menu and a direction beside it.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    App, ElementId, FontWeight, HighlightStyle, SharedString, StyledText, Window, div, px,
};

use super::{ChangeHandler, MenuItem, Pressable, SoftIconButton, SoftMenu};
use crate::{
    AppIcon, PaletteExt as _, TypeStyle, TypeStyled as _,
    tokens::{radius, size, space},
};

/// One field a [`SoftSortMenu`] can sort by.
#[derive(Clone, Debug)]
pub struct SortOption<T> {
    value: T,
    label: SharedString,
}

impl<T> SortOption<T> {
    pub fn new(value: T, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
        }
    }
}

/// "Sort: Name", a 44 px outline button opening the fields to sort by, and a
/// separate button flipping ascending and descending.
#[derive(IntoElement)]
pub struct SoftSortMenu<T: Clone + PartialEq + 'static> {
    id: ElementId,
    prefix: SharedString,
    show_prefix: bool,
    options: Vec<SortOption<T>>,
    value: T,
    descending: bool,
    ascending_label: SharedString,
    descending_label: SharedString,
    on_change: Option<ChangeHandler<T>>,
    on_descending_change: Option<ChangeHandler<bool>>,
}

impl<T: Clone + PartialEq + 'static> SoftSortMenu<T> {
    /// `prefix` is the lead-in, such as "Sort"; it is always part of the
    /// spoken name, even when [`Self::hide_prefix`] leaves it out of sight.
    pub fn new(id: impl Into<ElementId>, prefix: impl Into<SharedString>, value: T) -> Self {
        Self {
            id: id.into(),
            prefix: prefix.into(),
            show_prefix: true,
            options: Vec::new(),
            value,
            descending: false,
            ascending_label: SharedString::default(),
            descending_label: SharedString::default(),
            on_change: None,
            on_descending_change: None,
        }
    }

    /// Shows only the current field.
    pub fn hide_prefix(mut self) -> Self {
        self.show_prefix = false;
        self
    }

    pub fn option(mut self, value: T, label: impl Into<SharedString>) -> Self {
        self.options.push(SortOption::new(value, label));
        self
    }

    pub fn options(mut self, options: impl IntoIterator<Item = SortOption<T>>) -> Self {
        self.options.extend(options);
        self
    }

    pub fn descending(mut self, descending: bool) -> Self {
        self.descending = descending;
        self
    }

    /// What the direction button says in each state.
    pub fn direction_labels(
        mut self,
        ascending: impl Into<SharedString>,
        descending: impl Into<SharedString>,
    ) -> Self {
        self.ascending_label = ascending.into();
        self.descending_label = descending.into();
        self
    }

    /// Reports the field that was picked. The direction stays as it is.
    pub fn on_change(mut self, handler: impl Fn(T, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// Reports whether the order should be descending from now on.
    pub fn on_descending_change(
        mut self,
        handler: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_descending_change = Some(Rc::new(handler));
        self
    }
}

impl<T: Clone + PartialEq + 'static> RenderOnce for SoftSortMenu<T> {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = cx.palette();
        let muted = palette.muted_foreground;
        let current = self
            .options
            .iter()
            .find(|option| option.value == self.value)
            .or(self.options.first())
            .map(|option| option.label.clone())
            .unwrap_or_default();

        let name = format!("{}: {current}", self.prefix);
        let lead_in = HighlightStyle {
            color: Some(muted),
            font_weight: Some(FontWeight::MEDIUM),
            ..Default::default()
        };
        let field_label = if self.show_prefix {
            let lead_in_len = name.len() - current.len();
            StyledText::new(name.clone()).with_highlights([(0..lead_in_len, lead_in)])
        } else {
            StyledText::new(current)
        };

        let field = Pressable::new("field")
            .label(name)
            .flex()
            .items_center()
            .gap(px(10.))
            .h(size::control())
            .pl(space::LG)
            .pr(px(14.))
            .rounded(radius::control())
            .bg(palette.card)
            .border_1()
            .border_color(palette.line)
            .type_style(TypeStyle::LABEL)
            .whitespace_nowrap()
            .text_color(palette.foreground)
            .child(AppIcon::Sort.draw(size::ICON_SMALL, muted))
            .child(field_label)
            .child(AppIcon::ChevronDown.draw(size::ICON_SMALL, muted));

        let menu = SoftMenu::new("options", field).items({
            let (options, value, on_change) = (self.options, self.value, self.on_change);
            move |_, _| {
                options
                    .into_iter()
                    .map(|option| {
                        let checked = option.value == value;
                        let on_change = on_change.clone();
                        MenuItem::new(option.label, move |window, cx| {
                            if let Some(on_change) = &on_change {
                                on_change(option.value.clone(), window, cx);
                            }
                        })
                        .checked(checked)
                    })
                    .collect()
            }
        });

        let descending = self.descending;
        let (icon, tooltip) = if descending {
            (AppIcon::ArrowDown, self.descending_label)
        } else {
            (AppIcon::ArrowUp, self.ascending_label)
        };
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .gap(space::SM)
            .child(menu)
            .child(SoftIconButton::new("direction", icon, tooltip).when_some(
                self.on_descending_change,
                |this, on_change| {
                    this.on_press(move |window, cx| on_change(!descending, window, cx))
                },
            ))
    }
}
