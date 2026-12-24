//! What the scrolling pages share: a virtual list that keeps its place, smooth
//! scrolling from the keyboard, and the width the content has.
//!
//! A page is a list of items: a few of any height at the top (headers,
//! filters), then rows that are all equally tall, then some free room. Only
//! the items on screen are built.

use std::time::Duration;

use comicrd_ui::BackToTopButton;
use gpui_kit::{base::ElementExt as _, component::scroll::ScrollableElement as _, prelude::*, *};

actions!(page, [LineUp, LineDown, Back, ToggleFullscreen]);

/// How far an arrow key scrolls.
const LINE: f32 = 300.;
const GLIDE: Duration = Duration::from_millis(200);
/// Past this the button that leads back to the top shows.
const FAR_DOWN: f32 = 320.;
/// Free room at the left of a list's items. The list itself reaches to the
/// sidebar, so that the soft shadows of its cards are not cut off.
pub const BLEED: f32 = 24.;
/// Free room at their right, where the scrollbar runs.
pub const PAD_RIGHT: f32 = 40.;
/// Built above and below the screen, so that rows are there when they scroll
/// in.
const OVERDRAW: f32 = 400.;

/// Keys every page understands. A text field on the page keeps its own.
pub fn bind_keys(cx: &mut App) {
    let page = Some("Page");
    cx.bind_keys([
        KeyBinding::new("up", LineUp, page),
        KeyBinding::new("down", LineDown, page),
        KeyBinding::new("escape", Back, page),
    ]);
}

/// The shape of the rows below the head.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rows {
    pub count: usize,
    pub height: f32,
    /// Things shown side by side in one row, so that the same ones stay on
    /// screen when a window made wider fits more of them.
    pub per_row: usize,
}

struct Glide {
    from: f32,
    to: f32,
    started: Instant,
}

pub struct PageList {
    state: ListState,
    head: usize,
    rows: Rows,
    width: Option<f32>,
    glide: Option<Glide>,
}

impl PageList {
    /// A page with `head` items above its rows.
    pub fn new(head: usize) -> Self {
        Self {
            state: ListState::new(head + 1, ListAlignment::Top, px(OVERDRAW)),
            head,
            rows: Rows {
                count: 0,
                height: 0.,
                per_row: 1,
            },
            width: None,
            glide: None,
        }
    }

    /// The width the content had when it was last drawn; before that, what
    /// the window leaves beside the sidebar.
    pub fn width(&self, window: &Window) -> f32 {
        self.width
            .unwrap_or_else(|| (window.viewport_size().width.as_f32() - 264.).max(1.))
    }

    /// The row an item is, or `None` for the head and the room at the end.
    pub fn row_of(&self, item: usize) -> Option<usize> {
        item.checked_sub(self.head)
            .filter(|row| *row < self.rows.count)
    }

    /// Tells the list what it shows now. What is on screen stays there.
    pub fn sync(&mut self, rows: Rows) {
        let old = std::mem::replace(&mut self.rows, rows);
        if old == rows {
            return;
        }
        if old.height != rows.height || old.per_row != rows.per_row {
            let at = self.state.logical_scroll_top();
            self.state
                .reset_with_uniform_height(self.items(), px(rows.height));
            let item = match at.item_ix.checked_sub(self.head) {
                Some(row) => self.head + (row * old.per_row / rows.per_row).min(rows.count),
                None => at.item_ix,
            };
            self.state.scroll_to(ListOffset {
                item_ix: item,
                offset_in_item: at.offset_in_item,
            });
        } else {
            // Rows come and go at the end; the place in the list is kept.
            let kept = old.count.min(rows.count);
            self.state
                .splice(self.head + kept..self.head + old.count, rows.count - kept);
        }
    }

    fn items(&self) -> usize {
        self.head + self.rows.count + 1
    }

    /// The head changed its height while it may be out of sight.
    pub fn head_changed(&self) {
        self.state.remeasure_items(0..self.head);
    }

    fn offset(&self) -> f32 {
        -self.state.scroll_px_offset_for_scrollbar().y.as_f32()
    }

    pub fn is_far_down(&self) -> bool {
        self.offset() > FAR_DOWN
    }

    pub fn scroll_to_top(&mut self, cx: &App) {
        self.glide_to(0., cx);
    }

    /// Scrolls smoothly by a distance, on from where a running scroll ends.
    pub fn glide_by(&mut self, distance: f32, cx: &App) {
        let from = self.glide.as_ref().map_or(self.offset(), |glide| glide.to);
        self.glide_to(from + distance, cx);
    }

    fn glide_to(&mut self, to: f32, cx: &App) {
        let end = self.state.max_offset_for_scrollbar().y.as_f32();
        self.glide = Some(Glide {
            from: self.offset(),
            to: to.clamp(0., end),
            started: cx.background_executor().now(),
        });
    }

    /// Whether any of a row is on screen.
    pub fn is_row_visible(&self, row: usize) -> bool {
        let item = self.head + row;
        self.state.item_is_above_viewport(item) == Some(false)
            && self.state.item_is_below_viewport(item) == Some(false)
    }

    /// Puts a row at the top of the screen.
    pub fn show_row(&mut self, row: usize) {
        self.glide = None;
        self.state.scroll_to(ListOffset {
            item_ix: self.head + row,
            offset_in_item: px(0.),
        });
    }

    /// Moves a smooth scroll on. Answers whether it goes on.
    fn step(&mut self, cx: &App) -> bool {
        let Some(glide) = &self.glide else {
            return false;
        };
        let elapsed = cx.background_executor().now() - glide.started;
        let part = (elapsed.as_secs_f32() / GLIDE.as_secs_f32()).min(1.);
        let eased = 1. - (1. - part).powi(3);
        let to = glide.from + (glide.to - glide.from) * eased;
        self.state.scroll_by(px(to - self.offset()));
        if part >= 1. {
            self.glide = None;
        }
        true
    }
}

/// Notes the width of `element` in a field of the view every time it is
/// drawn, and draws the view again when it changed.
pub fn track_width<V: Render>(
    element: Div,
    cx: &Context<V>,
    field: fn(&mut V) -> &mut Option<f32>,
) -> Div {
    let view = cx.weak_entity();
    element.on_prepaint(move |bounds, window, cx| {
        let width = bounds.size.width.as_f32();
        let known = view
            .update(cx, |view, _| field(view).replace(width))
            .ok()
            .flatten();
        if known != Some(width) {
            window.on_next_frame(move |_, cx| {
                view.update(cx, |_, cx| cx.notify()).ok();
            });
        }
    })
}

/// A view that is a page.
pub trait Page: Render + Sized {
    fn page_list(&mut self) -> &mut PageList;

    /// Draws an item of the list, by its index in it.
    fn draw_item(&mut self, item: usize, window: &mut Window, cx: &mut Context<Self>)
    -> AnyElement;

    /// Escape was pressed.
    fn back(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    /// The scrolling part of the page, with its scrollbar and the way back to
    /// the top.
    fn draw_list(
        &mut self,
        back_to_top: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if self.page_list().glide.is_some() {
            // The position moves between frames, not while drawing one.
            cx.on_next_frame(window, |this, _, cx| {
                if this.page_list().step(cx) {
                    cx.notify();
                }
            });
        }
        let state = self.page_list().state.clone();
        let far_down = self.page_list().is_far_down();
        track_width(div(), cx, |this: &mut Self| &mut this.page_list().width)
            .id("page-list")
            .relative()
            .size_full()
            .child(
                list(
                    state.clone(),
                    cx.processor(|this, item, window, cx| this.draw_item(item, window, cx)),
                )
                .size_full(),
            )
            .vertical_scrollbar(&state)
            .child(div().absolute().right(px(24.)).bottom(px(24.)).child(
                BackToTopButton::new("back-to-top", back_to_top, far_down).on_press(cx.press(
                    |this, _, cx| {
                        this.page_list().scroll_to_top(cx);
                        cx.notify();
                    },
                )),
            ))
    }

    /// Wires the keys every page has to its outermost element.
    fn page_keys(root: Div, focus: &FocusHandle, cx: &mut Context<Self>) -> Div {
        let scroll = |distance: f32| {
            move |this: &mut Self, cx: &mut Context<Self>| {
                this.page_list().glide_by(distance, cx);
                cx.notify();
            }
        };
        let (up, down) = (scroll(-LINE), scroll(LINE));
        root.key_context("Page")
            .track_focus(focus)
            .on_action(cx.listener(move |this, _: &LineUp, _, cx| up(this, cx)))
            .on_action(cx.listener(move |this, _: &LineDown, _, cx| down(this, cx)))
            .on_action(cx.listener(|this, _: &Back, window, cx| this.back(window, cx)))
    }
}

/// Handlers for the design system's controls, which call back without an
/// event.
pub trait PressExt<T: 'static> {
    fn press(
        &self,
        handler: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> impl Fn(&mut Window, &mut App) + 'static;

    /// The same for controls that report a value.
    fn change<V: 'static>(
        &self,
        handler: impl Fn(&mut T, V, &mut Window, &mut Context<T>) + 'static,
    ) -> impl Fn(V, &mut Window, &mut App) + 'static;
}

impl<T: 'static> PressExt<T> for Context<'_, T> {
    fn press(
        &self,
        handler: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let this = self.weak_entity();
        move |window, cx| {
            this.update(cx, |this, cx| handler(this, window, cx)).ok();
        }
    }

    fn change<V: 'static>(
        &self,
        handler: impl Fn(&mut T, V, &mut Window, &mut Context<T>) + 'static,
    ) -> impl Fn(V, &mut Window, &mut App) + 'static {
        let this = self.weak_entity();
        move |value, window, cx| {
            this.update(cx, |this, cx| handler(this, value, window, cx))
                .ok();
        }
    }
}
