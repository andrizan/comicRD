//! The reader's window: the pages, and over them the bars that show when the
//! pointer comes near an edge and step back while reading.

use std::{collections::HashSet, time::Duration};

use comicrd_reader::{Target, ViewSpec};
use comicrd_ui::{AppIcon, EmptyState, GlassIconButton, GlassPanel, READER, motion};
use gpui_kit::{component::spinner::Spinner, prelude::*, *};

use super::{
    marks::{MarkLevel, Marks},
    page_bar::{PageBar, PageBarState},
    panels,
    scrollbar::{PAGE, ReaderScrollbar},
    session::{ReaderSession, SessionEvent},
    strip::StripView,
    top_bar::TopBar,
};
use crate::{
    nav::{Navigate as _, Route},
    page::PressExt as _,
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
        ToggleFullscreen,
        Back,
    ]
);

/// How far an arrow key scrolls.
const LINE: f32 = 520.;
/// The bars sliding in and out.
const SLIDE: Duration = Duration::from_millis(300);
/// How near the top or bottom edge the pointer brings the bars back.
const EDGE_TOP: f32 = 22.;
const EDGE_BOTTOM: f32 = 48.;
/// Free room over the first page and under the last, for the bars.
const PAD_TOP: f32 = 78.;
const PAD_BOTTOM: f32 = 80.;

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
        KeyBinding::new("f11", ToggleFullscreen, reader),
        KeyBinding::new("escape", Back, reader),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Display,
    Mark,
}

pub struct ReaderView {
    session: Entity<ReaderSession>,
    strip: Entity<StripView>,
    scrollbar: Entity<ReaderScrollbar>,
    /// Marks of the chapter being read, with its id.
    marks: Option<(i64, Entity<Marks>)>,
    bars: bool,
    panel: Option<Panel>,
    pub(super) page_bar: PageBarState,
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
            let unlimited = prefs.read(cx).get().unlimited_scroll;
            this.session
                .update(cx, |session, cx| session.set_unlimited(unlimited, cx));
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
            panel: None,
            page_bar: PageBarState::default(),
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

    /// Tells the session how large the window is and how pages are shown.
    fn sync_view(&self, window: &Window, cx: &mut Context<Self>) {
        let (size, scale) = (window.viewport_size(), window.scale_factor());
        let device = |length: Pixels| (length.as_f32() * scale).round().max(0.) as u32;
        let prefs = cx.prefs();
        let view = ViewSpec {
            width: device(size.width),
            height: device(size.height),
            scale,
            zoom: prefs.zoom,
            page_gap: prefs.page_gap,
            force_portrait: prefs.force_portrait,
            pad_top: PAD_TOP,
            pad_bottom: PAD_BOTTOM + prefs.page_gap,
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
        }
    }

    fn show_bars(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.bars != show {
            self.bars = show;
            if !show {
                self.panel = None;
            }
            cx.notify();
        }
    }

    pub fn toggle_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.panel = (self.panel != Some(panel)).then_some(panel);
        cx.notify();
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
        } else if window.is_fullscreen() {
            window.toggle_fullscreen();
        } else {
            self.close(window, cx);
        }
    }

    /// Back to the comic being read. The page changes at once; what is left to
    /// store lands afterwards.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let comic = self
            .session
            .read(cx)
            .current()
            .map(|chapter| chapter.comic.clone());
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

    /// A strip along an edge that brings the bars back.
    fn edge(id: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id(id)
            .absolute()
            .left_0()
            .right_0()
            .on_hover(cx.listener(|this, entered: &bool, _, cx| {
                if *entered {
                    this.show_bars(true, cx);
                }
            }))
    }

    fn draw_bars(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shown = motion::progress("reader-bars", self.bars, SLIDE, window, cx);
        let folded = motion::progress("page-bar", self.bars, motion::PANEL, window, cx);
        let width = window.viewport_size().width.as_f32();
        let session = self.session.read(cx);
        let at = session.position();
        let page = at.map_or(0, |at| at.page);
        let marks = self.marks.as_ref().map(|(_, marks)| marks);
        let mut drawn = Vec::new();

        // A press beside an open panel closes it.
        if self.panel.is_some() {
            drawn.push(
                div()
                    .id("panel-backdrop")
                    .absolute()
                    .size_full()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.panel = None;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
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
        let session = self.session.read(cx);
        let error = session.error().map(str::to_string);
        let opening = session.is_opening();
        let bars = self.draw_bars(window, cx);
        div()
            .id("reader")
            .key_context("Reader")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(READER.canvas)
            .text_color(READER.text)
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
            .on_action(|_: &ToggleFullscreen, window, _| window.toggle_fullscreen())
            .on_action(cx.listener(|this, _: &Back, window, cx| this.back(window, cx)))
            .child(self.strip.clone())
            .child(self.scrollbar.clone())
            .child(Self::edge("edge-top", cx).top_0().h(px(EDGE_TOP)))
            .child(Self::edge("edge-bottom", cx).bottom_0().h(px(EDGE_BOTTOM)))
            .children(error.map(|error| {
                div()
                    .absolute()
                    .size_full()
                    .child(EmptyState::new(error).error())
            }))
            .when(opening, |this| {
                this.child(
                    div()
                        .absolute()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Spinner::new().color(READER.muted)),
                )
            })
            .children(bars)
    }
}
