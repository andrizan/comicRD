//! The reader's window: the pages, and over them the controls that show when
//! the pointer comes near an edge and step back while reading. The controls of
//! the Soft style are drawn here, those of Graphite in [`super::graphite`].

use std::{collections::HashSet, time::Duration};

use comicrd_reader::{End, Target, ViewSpec};
use comicrd_ui::{
    AppIcon, EmptyState, GlassIconButton, GlassPanel, Style, motion, pick, reader_palette, style,
};
use gpui_kit::{component::spinner::Spinner, prelude::*, *};

use super::{
    graphite::{self, chapter_list::ChapterList, rail::RailState},
    marks::{MarkLevel, Marks},
    page_bar::{PageBar, PageBarState},
    panels,
    scrollbar::{PAGE, ReaderScrollbar},
    session::{ReaderSession, SessionEvent},
    strip::StripView,
    top_bar::TopBar,
    unreadable,
};
use crate::{
    nav::{Navigate as _, Route},
    page::{PressExt as _, ToggleFullscreen},
    prefs::{AUTO_SCROLL_RANGE, PAGE_GAP_RANGE, ZOOM_RANGE},
    services::ServicesExt as _,
};

actions!(
    reader,
    [
        LineUp,
        LineDown,
        PageUp,
        PageDown,
        ChapterStart,
        ChapterEnd,
        PreviousChapter,
        NextChapter,
        ZoomIn,
        ZoomOut,
        NarrowGap,
        WidenGap,
        Back,
        ToggleAutoScroll,
        ToggleChapterList,
        ToggleControls,
        ToggleShortcuts,
    ]
);

/// How far an arrow key scrolls.
const LINE: f32 = 520.;
/// The bars sliding in and out.
const SLIDE: Duration = Duration::from_millis(300);
/// How near the top or bottom edge the pointer brings the bars back.
const EDGE_TOP: f32 = 22.;
const EDGE_BOTTOM: f32 = 48.;
/// The same for the right edge, where Graphite has its tools.
const EDGE_RIGHT: f32 = 48.;
/// How far the pointer has moved since the controls went when it brings them
/// back in Graphite. Less is a hand on the wheel.
const STIR: f64 = 8.;
/// How much one press makes scrolling by itself faster or slower.
const AUTO_STEP: f32 = 30.;
/// How much one press zooms.
const ZOOM_STEP: f32 = 0.1;
/// How much one press changes the gap between pages, as the slider does.
const GAP_STEP: f32 = 5.;

/// Free room over the first page and under the last, for the bars.
fn padding() -> (f32, f32) {
    pick((78., 80.), (64., 64.))
}

pub fn bind_keys(cx: &mut App) {
    let reader = Some("Reader");
    cx.bind_keys([
        KeyBinding::new("up", LineUp, reader),
        KeyBinding::new("down", LineDown, reader),
        KeyBinding::new("pageup", PageUp, reader),
        KeyBinding::new("pagedown", PageDown, reader),
        KeyBinding::new("space", PageDown, reader),
        KeyBinding::new("shift-space", PageUp, reader),
        KeyBinding::new("home", ChapterStart, reader),
        KeyBinding::new("0", ChapterStart, reader),
        KeyBinding::new("end", ChapterEnd, reader),
        KeyBinding::new("left", PreviousChapter, reader),
        KeyBinding::new("right", NextChapter, reader),
        KeyBinding::new("+", ZoomIn, reader),
        KeyBinding::new("-", ZoomOut, reader),
        KeyBinding::new("<", NarrowGap, reader),
        KeyBinding::new(">", WidenGap, reader),
        // The same keys without Shift.
        KeyBinding::new("=", ZoomIn, reader),
        KeyBinding::new(",", NarrowGap, reader),
        KeyBinding::new(".", WidenGap, reader),
        KeyBinding::new("escape", Back, reader),
    ]);
    // Listed in the panel of shortcuts, which only this style has.
    let graphite = Some("Reader && Graphite");
    cx.bind_keys([
        KeyBinding::new("w", LineUp, graphite),
        KeyBinding::new("s", LineDown, graphite),
        KeyBinding::new("[", PreviousChapter, graphite),
        KeyBinding::new("]", NextChapter, graphite),
        KeyBinding::new("p", ToggleAutoScroll, graphite),
        KeyBinding::new("l", ToggleChapterList, graphite),
        KeyBinding::new("x", ToggleControls, graphite),
        KeyBinding::new("f", ToggleFullscreen, graphite),
        KeyBinding::new("h", ToggleShortcuts, graphite),
        KeyBinding::new("?", ToggleShortcuts, graphite),
        KeyBinding::new("shift-/", ToggleShortcuts, graphite),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Display,
    Mark,
    /// The chapters of the comic; in Graphite only, like the next one.
    Chapters,
    Shortcuts,
}

pub struct ReaderView {
    pub(super) session: Entity<ReaderSession>,
    strip: Entity<StripView>,
    scrollbar: Entity<ReaderScrollbar>,
    /// Marks of the chapter being read, with its id.
    pub(super) marks: Option<(i64, Entity<Marks>)>,
    /// Whether the controls show.
    pub(super) bars: bool,
    /// Where the pointer was as they went; `None` while they show.
    pointer: Option<Point<Pixels>>,
    pub(super) panel: Option<Panel>,
    pub(super) page_bar: PageBarState,
    pub(super) rail: RailState,
    /// The list in its panel, kept once it was opened.
    pub(super) chapters: Option<Entity<ChapterList>>,
    focus: FocusHandle,
}

impl ReaderView {
    pub fn new(
        chapter: i64,
        page: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let session = ReaderSession::new(chapter, page, cx);
        cx.subscribe(&session, Self::on_session_event).detach();
        cx.observe_window_bounds(window, |this, window, cx| this.sync_view(window, cx))
            .detach();
        let prefs = cx.services().prefs.clone();
        cx.observe_in(&prefs, window, |this, prefs, window, cx| {
            let prefs = prefs.read(cx).get();
            let (unlimited, speed) = (prefs.unlimited_scroll, prefs.auto_scroll_speed);
            this.session.update(cx, |session, cx| {
                session.set_unlimited(unlimited, cx);
                if session.is_auto_scrolling() {
                    session.set_auto_scroll(Some(speed), cx);
                }
            });
            this.sync_view(window, cx);
            cx.notify();
        })
        .detach();
        let this = Self {
            strip: cx.new(|cx| StripView::new(session.clone(), cx)),
            scrollbar: cx.new(|cx| ReaderScrollbar::new(session.clone(), cx)),
            session,
            marks: None,
            bars: true,
            pointer: None,
            panel: None,
            page_bar: PageBarState::default(),
            rail: RailState::default(),
            chapters: None,
            focus: cx.focus_handle(),
        };
        this.sync_view(window, cx);
        this
    }

    /// For the benchmark and the tests.
    #[cfg(any(test, feature = "bench"))]
    pub fn session(&self) -> &Entity<ReaderSession> {
        &self.session
    }

    /// Whether reading went on in another chapter, which needs a new view.
    pub fn is_over(&self, cx: &App) -> bool {
        self.session.read(cx).is_over()
    }

    /// Tells the session how large the window is and how pages are shown.
    fn sync_view(&self, window: &Window, cx: &mut Context<Self>) {
        let (size, scale) = (window.viewport_size(), window.scale_factor());
        let device = |length: Pixels| (length.as_f32() * scale).round().max(0.) as u32;
        let prefs = cx.prefs();
        let (pad_top, pad_bottom) = padding();
        let view = ViewSpec {
            width: device(size.width),
            height: device(size.height),
            scale,
            zoom: prefs.zoom,
            page_gap: prefs.page_gap,
            force_portrait: prefs.force_portrait,
            pad_top,
            pad_bottom: pad_bottom + prefs.page_gap,
        };
        self.session
            .update(cx, |session, cx| session.set_view(view, cx));
    }

    fn on_session_event(
        &mut self,
        session: Entity<ReaderSession>,
        event: &SessionEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            SessionEvent::Changed => {
                let session = session.read(cx);
                let at = session.position();
                let chapter = session.current().cloned();
                if let (Some(at), Some(chapter)) = (at, chapter)
                    && self.marks.as_ref().is_none_or(|(id, _)| *id != at.chapter)
                {
                    let marks = Marks::new(chapter.comic, at.chapter, chapter.path, cx);
                    cx.observe(&marks, |_, _, cx| cx.notify()).detach();
                    self.marks = Some((at.chapter, marks));
                }
                cx.notify();
            }
            // Reading: the bars step back.
            SessionEvent::Scrolled => self.show_bars(false, cx),
            SessionEvent::OpenChapter(id) => {
                let id = *id;
                cx.go(Route::Reader(id));
            }
            // Nothing left to scroll through: what to do next is up to the
            // reader again.
            SessionEvent::ReachedEnd => self.show_bars(true, cx),
        }
    }

    fn show_bars(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.bars != show {
            self.bars = show;
            self.pointer = None;
            if !show {
                self.panel = None;
            }
            cx.notify();
        }
    }

    pub fn toggle_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if self.panel == Some(panel) {
            self.panel = None;
        } else {
            self.panel = Some(panel);
            // Opened by a key, too, while the controls were away.
            self.stop_auto_scroll(cx);
            self.bars = true;
            if panel == Panel::Chapters {
                self.show_chapters(cx);
            }
        }
        cx.notify();
    }

    fn show_chapters(&mut self, cx: &mut Context<Self>) {
        let Some(chapter) = self.session.read(cx).current().cloned() else {
            return;
        };
        let list = self.chapters.get_or_insert_with(|| {
            let list = ChapterList::new(chapter.comic, cx);
            cx.observe(&list, |_, _, cx| cx.notify()).detach();
            list
        });
        list.update(cx, |list, cx| list.enter(&chapter.path, cx));
    }

    /// Goes to a chapter picked from the list.
    pub(super) fn read_chapter(&mut self, path: String, cx: &mut Context<Self>) {
        self.panel = None;
        cx.notify();
        let current = self.session.read(cx).current();
        let Some(comic) = current
            .filter(|chapter| chapter.path != path)
            .map(|chapter| chapter.comic.clone())
        else {
            return;
        };
        let opening = cx.backend().open_chapter(comic, path, cx);
        cx.spawn(async move |this, cx| match opening.await {
            Ok(id) => {
                this.update(cx, |this, cx| this.go(Target::Chapter(id), cx))
                    .ok();
            }
            Err(error) => log::warn!("opening a chapter: {error}"),
        })
        .detach();
    }

    pub(super) fn is_auto_scrolling(&self, cx: &App) -> bool {
        self.session.read(cx).is_auto_scrolling()
    }

    /// Answers whether it was scrolling by itself.
    fn stop_auto_scroll(&mut self, cx: &mut Context<Self>) -> bool {
        let running = self.is_auto_scrolling(cx);
        if running {
            self.session
                .update(cx, |session, cx| session.set_auto_scroll(None, cx));
        }
        running
    }

    pub(super) fn toggle_auto_scroll(&mut self, cx: &mut Context<Self>) {
        if self.stop_auto_scroll(cx) {
            self.show_bars(true, cx);
        } else {
            let speed = cx.prefs().auto_scroll_speed;
            self.session
                .update(cx, |session, cx| session.set_auto_scroll(Some(speed), cx));
            // While the chapter is still opening there is nothing to scroll.
            if self.is_auto_scrolling(cx) {
                self.show_bars(false, cx);
            }
        }
        cx.notify();
    }

    /// Zooms one step in (`1.`) or out (`-1.`).
    pub(super) fn zoom(steps: f32, cx: &mut App) {
        let (min, max) = ZOOM_RANGE;
        cx.update_prefs(|prefs| {
            // Whole percents, wherever the slider had left it.
            let percent = ((prefs.zoom + steps * ZOOM_STEP) * 100.).round();
            prefs.zoom = (percent / 100.).clamp(min, max);
        });
    }

    /// Moves the pages one step apart (`1.`) or together (`-1.`).
    fn widen_gap(steps: f32, cx: &mut App) {
        let (min, max) = PAGE_GAP_RANGE;
        cx.update_prefs(|prefs| {
            prefs.page_gap = (prefs.page_gap + steps * GAP_STEP).clamp(min, max);
        });
    }

    /// Makes scrolling by itself one step faster (`1.`) or slower (`-1.`).
    pub(super) fn change_speed(steps: f32, cx: &mut App) {
        let (min, max) = AUTO_SCROLL_RANGE;
        cx.update_prefs(|prefs| {
            let speed = prefs.auto_scroll_speed + steps * AUTO_STEP;
            prefs.auto_scroll_speed = speed.clamp(min, max);
        });
    }

    pub fn go(&mut self, target: Target, cx: &mut Context<Self>) {
        self.session
            .update(cx, |session, cx| session.go(target, cx));
    }

    fn glide(&mut self, distance: f32, cx: &mut Context<Self>) {
        self.session
            .update(cx, |session, cx| session.glide_by(distance, cx));
    }

    fn glide_screens(&mut self, screens: f32, cx: &mut Context<Self>) {
        self.session
            .update(cx, |session, cx| session.glide_screens(screens, cx));
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel.take().is_some() {
            cx.notify();
        } else if self.is_auto_scrolling(cx) {
            self.toggle_auto_scroll(cx);
        } else if window.is_fullscreen() {
            window.toggle_fullscreen();
        } else {
            self.close(window, cx);
        }
    }

    /// Back to the comic being read. The page changes at once; what is left to
    /// store lands afterwards.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let comic = match session.stuck() {
            Some(chapter) => Some(chapter.context.comic_source_path.clone()),
            None => session.current().map(|chapter| chapter.comic.clone()),
        };
        self.end(window, cx);
        cx.go(comic.map_or(Route::Library, Route::Comic));
    }

    /// Ends the session: stores the last page and frees every picture.
    pub fn end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dropped = self.session.update(cx, |session, cx| {
            session.close(cx);
            session.take_dropped()
        });
        for image in dropped {
            window.drop_image(image).ok();
        }
    }

    // --- drawing -------------------------------------------------------

    /// A strip along an edge that brings the bars back, unless the pages
    /// scroll by themselves: then the pointer is somewhere by chance.
    pub(super) fn edge(id: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        let edge = div().id(id).absolute().right_0();
        if style() == Style::Soft {
            return edge.on_hover(cx.listener(|this, entered: &bool, _, cx| {
                if *entered && !this.is_auto_scrolling(cx) {
                    this.show_bars(true, cx);
                }
            }));
        }
        // Scrolling sends the controls away from under a pointer that then has
        // nothing to enter. Soft leaves a button to press instead.
        edge.on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
            let stirred = this
                .pointer
                .is_some_and(|from| (event.position - from).magnitude() >= STIR);
            if stirred && !this.is_auto_scrolling(cx) {
                this.show_bars(true, cx);
            }
        }))
    }

    /// Under an open panel: a press beside it closes it.
    fn draw_backdrop(&self, cx: &Context<Self>) -> Option<AnyElement> {
        self.panel?;
        let backdrop = div()
            .id("panel-backdrop")
            .absolute()
            .size_full()
            .on_click(cx.listener(|this, _, _, cx| {
                this.panel = None;
                cx.notify();
            }));
        Some(backdrop.into_any_element())
    }

    /// How far the controls came in, from away (`0.`) to there (`1.`).
    pub(super) fn shown(&self, window: &mut Window, cx: &mut App) -> f32 {
        motion::progress("reader-bars", self.bars, SLIDE, window, cx)
    }

    fn draw_bars(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shown = self.shown(window, cx);
        let folded = motion::progress("page-bar", self.bars, motion::PANEL, window, cx);
        let width = window.viewport_size().width.as_f32();
        let session = self.session.read(cx);
        let at = session.position();
        let page = at.map_or(0, |at| at.page);
        let marks = self.marks.as_ref().map(|(_, marks)| marks);
        let mut drawn = Vec::from_iter(self.draw_backdrop(cx));

        if shown > 0. {
            let bar = TopBar {
                chapter: session.current(),
                panel: self.panel,
                marks: marks.map_or(MarkLevel::None, |marks| marks.read(cx).level(page)),
                fullscreen: window.is_fullscreen(),
                width,
            }
            .draw(cx);
            drawn.push(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(-76. * (1. - shown)))
                    .opacity(shown)
                    .child(bar)
                    .into_any_element(),
            );
        }
        let panel = self.panel.filter(|_| self.bars).and_then(|panel| {
            Some(match panel {
                Panel::Display => panels::display_panel(width, cx).into_any_element(),
                Panel::Mark => panels::mark_panel(marks?, session.current()?, page, width, cx)
                    .into_any_element(),
                Panel::Chapters | Panel::Shortcuts => return None,
            })
        });
        drawn.extend(panel.map(|panel| {
            div()
                .absolute()
                .top(px(92.))
                .right_6()
                .occlude()
                .child(panel)
                .into_any_element()
        }));
        if shown < 1. && !self.bars {
            drawn.push(
                div()
                    .absolute()
                    .top_5()
                    .right_6()
                    .opacity(1. - shown)
                    .child(
                        GlassPanel::pill().rounded_full().child(
                            GlassIconButton::new(
                                "controls",
                                AppIcon::Sliders,
                                cx.strings().reader_controls,
                            )
                            .on_press(cx.press(|this, _, cx| this.show_bars(true, cx))),
                        ),
                    )
                    .into_any_element(),
            );
        }
        drawn.extend(at.map(|at| {
            let marked: HashSet<u32> = marks
                .map(|marks| marks.read(cx).marked_pages().collect())
                .unwrap_or_default();
            Self::edge("page-bar", cx)
                .left_0()
                .bottom_0()
                .child(
                    PageBar {
                        at,
                        marked,
                        open: self.bars,
                    }
                    .draw(folded, &self.page_bar, cx),
                )
                .into_any_element()
        }));
        drawn
    }
}

impl Focusable for ReaderView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ReaderView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.bars && self.pointer.is_none() {
            self.pointer = Some(window.mouse_position());
        }
        let session = self.session.read(cx);
        let error = session.error().map(str::to_string);
        let stuck = session.stuck().map(|chapter| {
            unreadable::draw(chapter, &[End::Top, End::Bottom], &self.session, cx)
                .absolute()
                .inset_0()
        });
        let opening = session.is_opening();
        let soft = style() == Style::Soft;
        let bars = if soft {
            self.draw_bars(window, cx)
        } else {
            let mut drawn = Vec::from_iter(self.draw_backdrop(cx));
            drawn.extend(graphite::draw(self, window, cx));
            drawn
        };
        div()
            .id("reader")
            .key_context(pick("Reader", "Reader Graphite"))
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(reader_palette().canvas)
            .text_color(reader_palette().text)
            .on_action(cx.listener(|this, _: &LineUp, _, cx| this.glide(-LINE, cx)))
            .on_action(cx.listener(|this, _: &LineDown, _, cx| this.glide(LINE, cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.glide_screens(-PAGE, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.glide_screens(PAGE, cx)))
            .on_action(cx.listener(|this, _: &ChapterStart, _, cx| {
                this.go(Target::ChapterStart, cx);
            }))
            .on_action(cx.listener(|this, _: &ChapterEnd, _, cx| {
                this.go(Target::ChapterEnd, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousChapter, _, cx| {
                this.go(Target::PrevChapter, cx);
            }))
            .on_action(cx.listener(|this, _: &NextChapter, _, cx| {
                this.go(Target::NextChapter, cx);
            }))
            .on_action(cx.listener(|_, _: &ZoomIn, _, cx| Self::zoom(1., cx)))
            .on_action(cx.listener(|_, _: &ZoomOut, _, cx| Self::zoom(-1., cx)))
            .on_action(cx.listener(|_, _: &NarrowGap, _, cx| Self::widen_gap(-1., cx)))
            .on_action(cx.listener(|_, _: &WidenGap, _, cx| Self::widen_gap(1., cx)))
            // The buttons on the side of the mouse.
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, _, cx| this.go(Target::PrevChapter, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, _, cx| this.go(Target::NextChapter, cx)),
            )
            .on_action(cx.listener(|this, _: &ToggleAutoScroll, _, cx| {
                this.toggle_auto_scroll(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleChapterList, _, cx| {
                this.toggle_panel(Panel::Chapters, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleShortcuts, _, cx| {
                this.toggle_panel(Panel::Shortcuts, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleControls, _, cx| {
                this.stop_auto_scroll(cx);
                this.show_bars(!this.bars, cx);
            }))
            .on_action(cx.listener(|this, _: &Back, window, cx| this.back(window, cx)))
            .child(self.strip.clone())
            .when(soft, |this| this.child(self.scrollbar.clone()))
            .child(Self::edge("edge-top", cx).left_0().top_0().h(px(EDGE_TOP)))
            .child(
                Self::edge("edge-bottom", cx)
                    .left_0()
                    .bottom_0()
                    .h(px(EDGE_BOTTOM)),
            )
            .when(!soft, |this| {
                this.child(
                    Self::edge("edge-right", cx)
                        .top_0()
                        .bottom_0()
                        .w(px(EDGE_RIGHT)),
                )
                .children(graphite::near_controls(cx))
            })
            .children(error.map(|error| {
                div()
                    .absolute()
                    .inset_0()
                    .child(EmptyState::new(error).error())
            }))
            .children(stuck)
            .when(opening, |this| {
                this.child(
                    div()
                        .absolute()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Spinner::new().color(reader_palette().muted)),
                )
            })
            .children(bars)
    }
}
