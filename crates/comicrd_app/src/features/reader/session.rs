//! One reading session: from opening a chapter until the reader closes or goes
//! to a chapter that is not chained in.
//!
//! The engine decides everything (`comicrd_reader`). The session translates:
//! window, wheel and loaded chapters in, database writes, decodes and pictures
//! out. The engine's `top` is the scroll position; nobody else keeps one.

use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};

use comicrd_reader::{
    AutoScroll, ChapterId, ChapterMeta, Command, End, Engine, Glide, Input, Item, ItemKind,
    PageJob, PageKey, PageMeta, Position, ProgressWrite, StoredProgress, Target, Tiles, ViewSpec,
    When,
};
use futures::StreamExt as _;
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Instant, RenderImage, Task};

use super::unreadable::Unreadable;
use crate::services::{
    ServicesExt as _,
    animation::frame_at,
    model::{ChapterContext, ChapterProblem, LoadedChapter, PageInfo, SaveProgressPayload},
    tiles::{Cancel, DecodedTile, PageDecoder, PageRequest},
};

/// How long reading has to pause on a page before it is stored.
const SAVE_AFTER: Duration = Duration::from_millis(450);
/// How long a jump may go on showing what was on screen before it. Decoding a
/// large page takes about half of that; past it the wait has to show.
const LINGER: Duration = Duration::from_millis(300);
/// How long a scroll started from the keyboard takes.
const GLIDE: Duration = Duration::from_millis(260);
/// How long a notch of the wheel takes. Less, because the hand that turns it
/// waits for the page.
const WHEEL_GLIDE: Duration = Duration::from_millis(180);

/// What the view around the reader has to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    /// Another chapter or page is being read, or something else the bars show
    /// changed. Scrolling within a page is not announced.
    Changed,
    /// The user scrolled, by whatever means. Jumps are not announced.
    Scrolled,
    /// Go to a chapter that is not chained in: this session is over.
    OpenChapter(ChapterId),
    /// Scrolling by itself came to the end of what there is to read.
    ReachedEnd,
}

/// What the bars show about a chapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChapterInfo {
    pub comic: String,
    pub comic_title: String,
    pub path: String,
    pub title: String,
    /// Which one it is in the comic, counted from 1, and of how many.
    pub number: i64,
    pub total: i64,
    pub pages: usize,
}

/// The pictures held of one page, all cut for the same size.
struct HeldPage {
    generation: u32,
    /// The page's size when they were cut.
    width: u32,
    height: u32,
    tiles: BTreeMap<u32, HeldTile>,
}

struct HeldTile {
    image: Arc<RenderImage>,
    /// The rows of the page it covers.
    top: u32,
    rows: u32,
    /// For a picture that keeps its own shape: its size inside the page.
    fitted: Option<(u32, u32)>,
}

struct Job {
    page: PageJob,
    cancel: Cancel,
    /// The tiles decoded so far. All of them stay until the job is done: one
    /// that scrolled out of reach can come into it again.
    tiles: Vec<DecodedTile>,
}

/// What a decode has in hand while the engine decides on it.
struct Arrived {
    job: PageJob,
    tiles: Vec<DecodedTile>,
}

/// A smooth scroll and when it began: from the keyboard, the wheel or a click
/// on the scrollbar.
struct Gliding {
    glide: Glide,
    started: Instant,
}

impl Gliding {
    fn elapsed(&self, now: Instant) -> f64 {
        (now - self.started).as_secs_f64()
    }
}

/// Scrolling by itself.
struct Auto {
    scroll: AutoScroll,
    /// Logical pixels per second.
    speed: f32,
    /// When it moved last.
    moved: Instant,
}

/// What was on screen before a jump, shown until there is something to show
/// where it led.
struct Lingering {
    scene: Scene,
    /// Ends it when that takes too long.
    _limit: Task<()>,
}

/// A picture and where it goes, in device pixels from the viewport's corner.
#[derive(Clone)]
pub struct Placed {
    pub image: Arc<RenderImage>,
    /// Which picture of an animation.
    pub frame: usize,
    pub x: i64,
    pub y: i64,
    pub width: u32,
    pub height: u32,
}

/// What is drawn in place of a page that has no picture.
#[derive(Clone)]
pub struct Blank {
    pub x: i64,
    pub y: i64,
    pub width: u32,
    pub height: u32,
    pub error: Option<String>,
}

/// The header between two chapters.
#[derive(Clone)]
pub struct Break {
    pub finished: ChapterId,
    pub next: ChapterId,
    pub y: i64,
    pub height: u32,
}

/// Where the strip ends because of a chapter that cannot be read.
#[derive(Clone)]
pub struct Stop {
    pub chapter: ChapterId,
    pub end: End,
    pub y: i64,
    pub height: u32,
}

/// Everything on screen, and the pictures just outside it.
#[derive(Clone, Default)]
pub struct Scene {
    pub pictures: Vec<Placed>,
    pub blanks: Vec<Blank>,
    pub breaks: Vec<Break>,
    pub stops: Vec<Stop>,
    /// When an animation on screen moves on.
    pub changes_in: Option<Duration>,
}

/// What the benchmark reads after every frame. Lengths in logical pixels.
#[cfg(any(test, feature = "bench"))]
#[cfg_attr(not(feature = "bench"), allow(dead_code))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Probe {
    pub top: f32,
    pub strip: f32,
    pub viewport: f32,
    /// Height of the viewport that shows a picture.
    pub covered: f32,
    pub chapters: usize,
    pub tiles: usize,
}

pub struct ReaderSession {
    engine: Engine,
    decoder: PageDecoder,
    view: Option<ViewSpec>,
    started: Instant,
    chapters: HashMap<ChapterId, ChapterInfo>,
    held: HashMap<PageKey, HeldPage>,
    errors: HashMap<PageKey, String>,
    arrived: Option<Arrived>,
    jobs: HashMap<u64, Job>,
    next_job: u64,
    loads: [Option<Task<()>>; 2],
    /// Pictures to take out of GPU memory on the next frame.
    dropped: Vec<Arc<RenderImage>>,
    lingering: Option<Lingering>,
    /// Progress waiting for reading to pause, one write per chapter.
    waiting: HashMap<ChapterId, (ProgressWrite, Task<()>)>,
    wake: Option<(u64, Task<()>)>,
    glide: Option<Gliding>,
    auto: Option<Auto>,
    /// Scrolled distance that did not amount to a whole row yet.
    remainder: f64,
    announced: Option<Position>,
    opening: Option<Task<()>>,
    error: Option<String>,
    /// The chapters met so far that cannot be read.
    unreadable: HashMap<ChapterId, Unreadable>,
    /// The chapter to open, when it is one of them: there is nothing to read.
    stuck: Option<ChapterId>,
}

impl EventEmitter<SessionEvent> for ReaderSession {}

impl ReaderSession {
    /// Opens `chapter` where it was left, or at `page`.
    pub fn new(chapter: ChapterId, page: Option<u32>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let loading = cx.backend().load_chapter(chapter, cx);
            let opening = cx.spawn(async move |this, cx| {
                let loaded = loading.await;
                this.update(cx, |this: &mut Self, cx| {
                    this.opening = None;
                    this.opened(loaded, page, cx);
                })
                .ok();
            });
            // The window closed while reading: what is still waiting is
            // written; the engine's own last write went out with `close`.
            cx.on_release(|this, cx| this.flush(cx)).detach();
            Self {
                engine: Engine::new(cx.prefs().unlimited_scroll),
                decoder: PageDecoder::new(cx),
                view: None,
                started: cx.background_executor().now(),
                chapters: HashMap::new(),
                held: HashMap::new(),
                errors: HashMap::new(),
                arrived: None,
                jobs: HashMap::new(),
                next_job: 0,
                loads: [None, None],
                dropped: Vec::new(),
                lingering: None,
                waiting: HashMap::new(),
                wake: None,
                glide: None,
                auto: None,
                remainder: 0.,
                announced: None,
                opening: Some(opening),
                error: None,
                unreadable: HashMap::new(),
                stuck: None,
            }
        })
    }

    fn opened(
        &mut self,
        loaded: Result<LoadedChapter, String>,
        page: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        match loaded {
            Ok(LoadedChapter {
                context,
                problem: Some(problem),
                ..
            }) => {
                self.stuck = Some(context.chapter_id);
                self.cannot_read(context, problem);
            }
            Ok(loaded) => {
                let (id, info) = (loaded.context.chapter_id, info_of(&loaded));
                self.remember_opened(&info, cx);
                self.chapters.insert(id, info);
                self.send(Input::Opened(meta_of(&loaded)), cx);
                if let Some(page) = page {
                    self.go(Target::Page(page), cx);
                }
            }
            Err(error) => self.error = Some(error),
        }
        cx.emit(SessionEvent::Changed);
        cx.notify();
    }

    // --- what is shown -------------------------------------------------

    /// Why there is nothing to read.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The chapter that was to be opened, when it cannot be read.
    pub fn stuck(&self) -> Option<&Unreadable> {
        self.unreadable(self.stuck?)
    }

    pub fn unreadable(&self, id: ChapterId) -> Option<&Unreadable> {
        self.unreadable.get(&id)
    }

    fn cannot_read(&mut self, context: ChapterContext, problem: ChapterProblem) {
        log::warn!("chapter {} cannot be read: {problem:?}", context.chapter_id);
        let id = context.chapter_id;
        self.unreadable.insert(id, Unreadable { context, problem });
    }

    pub fn is_opening(&self) -> bool {
        self.opening.is_some()
    }

    /// Whether reading ended here: it was closed, or went on in a chapter that
    /// was opened anew.
    pub fn is_over(&self) -> bool {
        self.engine.is_closed()
    }

    pub fn position(&self) -> Option<Position> {
        self.engine.position()
    }

    pub fn chapter(&self, id: ChapterId) -> Option<&ChapterInfo> {
        self.chapters.get(&id)
    }

    /// The chapter being read.
    pub fn current(&self) -> Option<&ChapterInfo> {
        self.chapter(self.position()?.chapter)
    }

    /// The chapter being read as the scrollbar sees it: its first and last row
    /// and the first one on screen.
    pub fn chapter_scroll(&self) -> Option<(i64, i64, i64)> {
        let (start, end) = self.engine.chapter_span()?;
        Some((start, end, self.engine.top()))
    }

    /// Rows that fit on the screen.
    pub fn screen(&self) -> i64 {
        self.view.map_or(0, |view| i64::from(view.height))
    }

    /// Pictures that left the window since the last call.
    pub fn take_dropped(&mut self) -> Vec<Arc<RenderImage>> {
        if self.lingering.is_some() {
            // Some of them are still on screen.
            return Vec::new();
        }
        std::mem::take(&mut self.dropped)
    }

    /// What to draw. Pictures up to `margin` screens outside the viewport are
    /// included, so that they are uploaded before they scroll in.
    pub fn scene(&self, margin: f64) -> Scene {
        let mut scene = Scene::default();
        let Some(view) = self.view else {
            return scene;
        };
        let (top, height) = (self.engine.top(), i64::from(view.height));
        let around = (height as f64 * margin) as i64;
        let on_screen = |y: i64, rows: u32| y < height && y + i64::from(rows) > 0;
        let layout = self.engine.layout();
        for index in layout.items_in(top - around, top + height + around) {
            let Some(Item {
                kind,
                top: item_top,
                extent,
            }) = layout.item(index)
            else {
                continue;
            };
            let y = item_top - top;
            match kind {
                ItemKind::Pad => {}
                ItemKind::Break { finished, next } => {
                    if on_screen(y, extent) {
                        scene.breaks.push(Break {
                            finished,
                            next,
                            y,
                            height: extent,
                        });
                    }
                }
                ItemKind::Stop { chapter, end } => {
                    if on_screen(y, extent) {
                        scene.stops.push(Stop {
                            chapter,
                            end,
                            y,
                            height: extent,
                        });
                    }
                }
                ItemKind::Page(key) => {
                    let Some(page) = self.engine.page_box(key) else {
                        continue;
                    };
                    let x = (i64::from(view.width) - i64::from(page.width)) / 2;
                    let shown = self.held.get(&key).is_some_and(|held| {
                        scene
                            .pictures
                            .extend(held.place(x, y, page.width, page.height));
                        held.covers(-y, height - y, page.height)
                    });
                    if !shown && on_screen(y, page.height) {
                        scene.blanks.push(Blank {
                            x,
                            y,
                            width: page.width,
                            height: page.height,
                            error: self.errors.get(&key).cloned(),
                        });
                    }
                }
            }
        }
        scene
    }

    /// The scene at this moment: animations on screen show the picture whose
    /// turn it is, and a jump shows where it came from until the pictures of
    /// where it led are there.
    pub fn scene_now(&self, margin: f64, cx: &App) -> Scene {
        let mut scene = match &self.lingering {
            Some(lingering) => lingering.scene.clone(),
            None => self.scene(margin),
        };
        if cx.reduce_motion() {
            return scene;
        }
        let elapsed = cx.background_executor().now() - self.started;
        let height = self.screen();
        for picture in &mut scene.pictures {
            if picture.y < height && picture.y + i64::from(picture.height) > 0 {
                let (frame, stays) = frame_at(&picture.image, elapsed);
                picture.frame = frame;
                scene.changes_in = match (scene.changes_in, stays) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
            }
        }
        scene
    }

    /// For the benchmark and the tests.
    #[cfg(any(test, feature = "bench"))]
    pub fn probe(&self) -> Probe {
        let Some(view) = self.view else {
            return Probe::default();
        };
        let height = i64::from(view.height);
        let covered: i64 = self
            .scene(0.)
            .pictures
            .iter()
            .map(|at| (at.y + i64::from(at.height)).min(height) - at.y.max(0))
            .filter(|rows| *rows > 0)
            .sum();
        let logical = |rows: i64| rows as f32 / view.scale;
        let stats = self.engine.stats();
        Probe {
            top: logical(self.engine.top()),
            strip: logical(self.engine.layout().total()),
            viewport: logical(height),
            covered: logical(covered),
            chapters: stats.chapters,
            tiles: stats.held_tiles,
        }
    }

    // --- what happens --------------------------------------------------

    /// The window, the screen or a display setting changed.
    pub fn set_view(&mut self, view: ViewSpec, cx: &mut Context<Self>) {
        if self.view != Some(view) {
            self.view = Some(view);
            self.lingering = None;
            self.send(Input::Viewport(view), cx);
        }
    }

    pub fn set_unlimited(&mut self, on: bool, cx: &mut Context<Self>) {
        self.send(Input::Unlimited(on), cx);
    }

    /// Scrolls at once, by logical pixels: what follows a finger.
    pub fn scroll_by(&mut self, distance: f32, cx: &mut Context<Self>) {
        self.glide = None;
        let Some(view) = self.view else { return };
        let rows = f64::from(distance) * f64::from(view.scale) + self.remainder;
        let whole = rows.trunc();
        self.remainder = rows - whole;
        self.move_to(self.engine.top() + whole as i64, cx);
        cx.emit(SessionEvent::Scrolled);
    }

    /// Scrolls smoothly by logical pixels, on from where a running scroll
    /// ends, so a key held down keeps its pace.
    pub fn glide_by(&mut self, distance: f32, cx: &mut Context<Self>) {
        self.glide_on(distance, GLIDE, cx);
    }

    /// The same for the wheel, which turns in notches.
    pub fn roll_by(&mut self, distance: f32, cx: &mut Context<Self>) {
        self.glide_on(distance, WHEEL_GLIDE, cx);
    }

    /// Scrolls smoothly by a share of the screen.
    pub fn glide_screens(&mut self, screens: f32, cx: &mut Context<Self>) {
        if let Some(view) = self.view {
            self.glide_by(view.height as f32 / view.scale * screens, cx);
        }
    }

    fn glide_on(&mut self, distance: f32, takes: Duration, cx: &mut Context<Self>) {
        let Some(view) = self.view else { return };
        let (now, top) = (cx.background_executor().now(), self.engine.top() as f64);
        let running = self.glide.take();
        let from = running.as_ref().map_or(top, |it| it.glide.target());
        let to = from + f64::from(distance) * f64::from(view.scale);
        let to = to.clamp(0., self.engine.max_top() as f64);
        let takes = takes.as_secs_f64();
        let glide = match running {
            Some(running) => running.glide.redirected(running.elapsed(now), to, takes),
            None => Glide::new(top, to, takes),
        };
        self.remainder = 0.;
        self.glide = Some(Gliding {
            glide,
            started: now,
        });
        cx.emit(SessionEvent::Scrolled);
        cx.notify();
    }

    /// Follows the scrollbar's thumb to row `top`.
    pub fn drag_to(&mut self, top: i64, cx: &mut Context<Self>) {
        self.glide = None;
        self.move_to(top, cx);
        cx.emit(SessionEvent::Scrolled);
    }

    /// Starts scrolling by itself, or changes how fast it goes (logical pixels
    /// per second); `None` stops it. The wheel, the keys and jumps work
    /// meanwhile, and it goes on from where they lead.
    pub fn set_auto_scroll(&mut self, speed: Option<f32>, cx: &mut Context<Self>) {
        self.auto = match (self.auto.take(), speed) {
            (_, None) => None,
            (Some(running), Some(speed)) => Some(Auto { speed, ..running }),
            // Nothing to scroll through yet.
            (None, Some(_)) if self.position().is_none() => return,
            (None, Some(speed)) => Some(Auto {
                scroll: AutoScroll::default(),
                speed,
                moved: cx.background_executor().now(),
            }),
        };
        cx.notify();
    }

    pub fn is_auto_scrolling(&self) -> bool {
        self.auto.is_some()
    }

    /// Whether the strip moves without anyone's hand on it, so that the next
    /// frame needs [`Self::step`].
    pub fn is_moving(&self) -> bool {
        self.glide.is_some() || self.auto.is_some()
    }

    /// Moves the strip on to where it should be by now. Called between frames,
    /// never while one is being drawn.
    pub fn step(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if self.glide.is_some() {
            self.step_glide(now, cx);
            if let Some(auto) = &mut self.auto {
                auto.moved = now;
            }
        } else {
            self.step_auto(now, cx);
        }
        // Also when it did not move a whole row: the next step hangs on it.
        cx.notify();
    }

    fn step_auto(&mut self, now: Instant, cx: &mut Context<Self>) {
        let (Some(auto), Some(view)) = (&mut self.auto, self.view) else {
            return;
        };
        let seconds = (now - auto.moved).as_secs_f64();
        auto.moved = now;
        let speed = f64::from(auto.speed) * f64::from(view.scale);
        let rows = auto.scroll.advance(speed, seconds);
        let (top, end) = (self.engine.top(), self.engine.max_top());
        if top < end {
            if rows > 0 {
                self.move_to((top + rows).min(end), cx);
            }
        } else if self.loads[End::Bottom as usize].is_none() {
            // Not on its way to a chapter that is still loading either.
            self.auto = None;
            cx.emit(SessionEvent::ReachedEnd);
        }
    }

    fn step_glide(&mut self, now: Instant, cx: &mut Context<Self>) {
        let Some(running) = &self.glide else { return };
        let elapsed = running.elapsed(now);
        let to = running.glide.at(elapsed);
        if running.glide.is_over(elapsed) {
            self.glide = None;
        }
        self.move_to(to.round() as i64, cx);
    }

    /// Puts row `top` at the top of the screen.
    fn move_to(&mut self, top: i64, cx: &mut Context<Self>) {
        self.lingering = None;
        let at_ms = self.now_ms(cx);
        self.send(Input::Scrolled { top, at_ms }, cx);
    }

    pub fn go(&mut self, target: Target, cx: &mut Context<Self>) {
        self.glide = None;
        self.remainder = 0.;
        // Nothing is open here to jump in, but there are chapters beside it.
        if let Some(stuck) = self.stuck() {
            let beside = |end| stuck.beyond(end).map(|(id, _)| id);
            let to = match target {
                Target::Chapter(id) => Some(id),
                Target::PrevChapter => beside(End::Top),
                Target::NextChapter => beside(End::Bottom),
                _ => None,
            };
            if let Some(id) = to {
                cx.emit(SessionEvent::OpenChapter(id));
            }
            return;
        }
        let before = self.scene(0.);
        self.send(Input::Jump(target), cx);
        self.linger(before, cx);
    }

    /// Whether a page on screen has no picture yet.
    fn lacks_pictures(&self) -> bool {
        let scene = self.scene(0.);
        scene.blanks.iter().any(|blank| blank.error.is_none())
    }

    /// After a jump: goes on showing `before` while the pages it led to have no
    /// pictures. For the few frames that takes they would flash up as empty
    /// boxes.
    fn linger(&mut self, before: Scene, cx: &mut Context<Self>) {
        // Another jump meanwhile changes nothing: neither what is still on
        // screen nor how long it may stay.
        let jumped = self.lingering.is_none() && !self.is_over();
        if jumped && !before.pictures.is_empty() && self.lacks_pictures() {
            let limit = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LINGER).await;
                this.update(cx, |this, cx| {
                    this.lingering = None;
                    cx.notify();
                })
                .ok();
            });
            self.lingering = Some(Lingering {
                scene: before,
                _limit: limit,
            });
        }
    }

    /// Ends the session: the last page read is written, pictures and archives
    /// are let go. Nothing waits for any of it.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.send(Input::Close, cx);
        self.let_go(cx);
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        self.flush(cx);
        self.lingering = None;
        self.wake = None;
        self.glide = None;
        self.auto = None;
        self.loads = [None, None];
        for job in self.jobs.values() {
            job.cancel.set();
        }
        for page in std::mem::take(&mut self.held).into_values() {
            self.dropped.extend(page.into_images());
        }
        for chapter in std::mem::take(&mut self.chapters).into_keys() {
            self.decoder.release_chapter(chapter);
        }
    }

    // --- the engine ----------------------------------------------------

    fn now_ms(&self, cx: &App) -> u64 {
        let elapsed = cx.background_executor().now() - self.started;
        u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
    }

    /// Tells the engine what happened and does what it says.
    fn send(&mut self, input: Input, cx: &mut Context<Self>) {
        let mut inputs = VecDeque::from([input]);
        while let Some(input) = inputs.pop_front() {
            for command in self.engine.handle(input) {
                self.carry_out(command, &mut inputs, cx);
            }
        }
        self.start_decodes(cx);
        self.plan_wake(cx);
        if self.lingering.is_some() && !self.lacks_pictures() {
            self.lingering = None;
        }
        if self.announced != self.engine.position() {
            self.announced = self.engine.position();
            cx.emit(SessionEvent::Changed);
        }
        cx.notify();
    }

    fn carry_out(
        &mut self,
        command: Command,
        inputs: &mut VecDeque<Input>,
        cx: &mut Context<Self>,
    ) {
        match command {
            Command::Relayout { top, shift, .. } => {
                if let Some(running) = &mut self.glide {
                    running.glide.shift(shift as f64);
                }
                self.release_trimmed();
                // The engine expects to hear that the list went there.
                inputs.push_back(Input::Scrolled {
                    top,
                    at_ms: self.now_ms(cx),
                });
            }
            Command::ScrollTo { top } => {
                self.glide = None;
                inputs.push_back(Input::Scrolled {
                    top,
                    at_ms: self.now_ms(cx),
                });
            }
            Command::LoadChapter { end, id } => self.load_neighbour(end, id, cx),
            // The app never jumps to a page of a chapter that is not chained
            // in, so the page plays no part.
            Command::OpenChapter { id, .. } => {
                self.let_go(cx);
                cx.emit(SessionEvent::OpenChapter(id));
            }
            Command::SaveProgress { write, when } => self.save(write, when, cx),
            Command::ChapterEntered { chapter } => {
                if let Some(info) = self.chapters.get(&chapter).cloned() {
                    self.remember_opened(&info, cx);
                }
            }
            Command::Cancel { key } => {
                for job in self.jobs.values().filter(|job| job.page.key == key) {
                    job.cancel.set();
                }
            }
            Command::Keep {
                key,
                generation,
                tiles,
            } => self.keep(key, generation, &tiles),
            Command::Discard { .. } => self.arrived = None,
            Command::Drop { key, tiles } => self.drop_tiles(key, tiles),
        }
    }

    fn load_neighbour(&mut self, end: End, id: ChapterId, cx: &mut Context<Self>) {
        let loading = cx.backend().load_chapter(id, cx);
        self.loads[end as usize] = Some(cx.spawn(async move |this, cx| {
            let loaded = loading.await;
            this.update(cx, |this, cx| {
                this.loads[end as usize] = None;
                match loaded {
                    Ok(LoadedChapter {
                        context,
                        problem: Some(problem),
                        ..
                    }) => {
                        this.cannot_read(context, problem);
                        this.send(Input::ChapterFailed { id }, cx);
                    }
                    Ok(loaded) => {
                        this.chapters.insert(id, info_of(&loaded));
                        this.send(Input::ChapterLoaded(meta_of(&loaded)), cx);
                    }
                    Err(error) => {
                        log::warn!("loading chapter {id}: {error}");
                        this.send(Input::ChapterFailed { id }, cx);
                    }
                }
            })
            .ok();
        }));
    }

    /// Closes the archives of chapters that are not in the strip any more.
    fn release_trimmed(&mut self) {
        let chained: HashSet<ChapterId> = self.engine.chapters().map(|meta| meta.id).collect();
        let decoder = &self.decoder;
        self.chapters.retain(|id, _| {
            let kept = chained.contains(id);
            if !kept {
                decoder.release_chapter(*id);
            }
            kept
        });
    }

    /// Asks for a tick at the time the engine wants one.
    fn plan_wake(&mut self, cx: &mut Context<Self>) {
        let wanted = self.engine.next_wake();
        if wanted == self.wake.as_ref().map(|(at, _)| *at) {
            return;
        }
        self.wake = wanted.map(|at_ms| {
            let delay = Duration::from_millis(at_ms.saturating_sub(self.now_ms(cx)));
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(delay).await;
                this.update(cx, |this, cx| {
                    this.wake = None;
                    let at_ms = this.now_ms(cx).max(at_ms);
                    this.send(Input::Tick { at_ms }, cx);
                })
                .ok();
            });
            (at_ms, task)
        });
    }

    // --- pictures ------------------------------------------------------

    /// Hands every free decode slot the page that is most urgent right now.
    fn start_decodes(&mut self, cx: &mut Context<Self>) {
        while let Some(slot) = self.decoder.slot() {
            // A slot that is not used goes back when it is dropped.
            let Some(job) = self.engine.next_job() else {
                return;
            };
            let number = self.next_job;
            self.next_job += 1;
            let cancel = Cancel::default();
            let mut decoding = self.decoder.decode(
                slot,
                PageRequest {
                    chapter: job.key.chapter,
                    page: job.key.page as usize,
                    width: job.width,
                    height: job.height,
                    tile_heights: job.tile_heights.clone(),
                    contain: job.contain,
                    animated: self.is_animated(job.key),
                },
                cancel.clone(),
            );
            self.jobs.insert(
                number,
                Job {
                    page: job,
                    cancel,
                    tiles: Vec::new(),
                },
            );
            cx.spawn(async move |this, cx| {
                while let Some(tile) = decoding.tiles.next().await {
                    this.update(cx, |this, cx| this.tile_decoded(number, tile, cx))
                        .ok();
                }
                let done = decoding.done.await;
                this.update(cx, |this, cx| this.decoded(number, done, cx))
                    .ok();
            })
            .detach();
        }
    }

    fn is_animated(&self, key: PageKey) -> bool {
        self.engine
            .chapters()
            .find(|chapter| chapter.id == key.chapter)
            .and_then(|chapter| chapter.pages.get(key.page as usize))
            .is_some_and(|page| page.animated)
    }

    /// One more tile of a page is there, and the rest is on its way.
    fn tile_decoded(&mut self, number: u64, tile: DecodedTile, cx: &mut Context<Self>) {
        let Some(job) = self.jobs.get_mut(&number) else {
            return;
        };
        job.tiles.push(tile);
        let input = Input::TilesReady {
            key: job.page.key,
            generation: job.page.generation,
            tiles: u32::try_from(job.tiles.len()).unwrap_or(u32::MAX),
        };
        self.arrived = Some(Arrived {
            job: job.page.clone(),
            tiles: job.tiles.clone(),
        });
        self.send(input, cx);
        self.arrived = None;
    }

    /// A decode ended; `false` when it was cancelled.
    fn decoded(&mut self, number: u64, done: Result<bool, String>, cx: &mut Context<Self>) {
        let Some(Job { page, tiles, .. }) = self.jobs.remove(&number) else {
            return;
        };
        let (key, generation) = (page.key, page.generation);
        match done {
            Ok(true) => {
                self.errors.remove(&key);
                self.arrived = Some(Arrived { job: page, tiles });
                self.send(Input::PageReady { key, generation }, cx);
                self.arrived = None;
            }
            // Cancelled: the engine knows, but a slot is free again.
            Ok(false) => self.start_decodes(cx),
            Err(error) => {
                log::warn!("page {} of chapter {}: {error}", key.page, key.chapter);
                self.errors.insert(key, error);
                self.send(Input::PageFailed { key, generation }, cx);
            }
        }
    }

    fn keep(&mut self, key: PageKey, generation: u32, tiles: &[u32]) {
        let Some(Arrived {
            job,
            tiles: decoded,
        }) = self
            .arrived
            .take_if(|arrived| arrived.job.key == key && arrived.job.generation == generation)
        else {
            return;
        };
        let held = self.held.entry(key).or_insert_with(|| HeldPage::of(&job));
        if held.generation != generation {
            // Pictures cut for another size did until now.
            let old = std::mem::replace(held, HeldPage::of(&job));
            self.dropped.extend(old.into_images());
        }
        let mut top = 0;
        for (index, (tile, &rows)) in (0..).zip(decoded.into_iter().zip(&job.tile_heights)) {
            if tiles.contains(&index) {
                let old = held.tiles.insert(
                    index,
                    HeldTile {
                        image: tile.image,
                        top,
                        rows,
                        fitted: tile.fitted,
                    },
                );
                self.dropped.extend(old.map(|tile| tile.image));
            }
            top += rows;
        }
    }

    fn drop_tiles(&mut self, key: PageKey, tiles: Tiles) {
        match tiles {
            Tiles::All => {
                if let Some(page) = self.held.remove(&key) {
                    self.dropped.extend(page.into_images());
                }
            }
            Tiles::Only(tiles) => {
                if let Some(page) = self.held.get_mut(&key) {
                    for index in tiles {
                        self.dropped
                            .extend(page.tiles.remove(&index).map(|tile| tile.image));
                    }
                    if page.tiles.is_empty() {
                        self.held.remove(&key);
                    }
                }
            }
        }
    }

    // --- progress ------------------------------------------------------

    /// The chapter "Continue" goes to from now on.
    fn remember_opened(&self, info: &ChapterInfo, cx: &mut Context<Self>) {
        let session = cx.services().session.clone();
        session.update(cx, |session, cx| {
            session.remember_opened(&info.comic, &info.path, cx);
        });
    }

    fn save(&mut self, write: ProgressWrite, when: When, cx: &mut Context<Self>) {
        // Either way it replaces a write still waiting for this chapter.
        self.waiting.remove(&write.chapter);
        match when {
            When::Now => self.store(write, cx),
            When::Coalesced => {
                let task = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SAVE_AFTER).await;
                    this.update(cx, |this, cx| {
                        if let Some((write, _)) = this.waiting.remove(&write.chapter) {
                            this.store(write, cx);
                        }
                    })
                    .ok();
                });
                self.waiting.insert(write.chapter, (write, task));
            }
        }
    }

    fn store(&self, write: ProgressWrite, cx: &mut App) {
        let comic = self
            .chapters
            .get(&write.chapter)
            .map_or_else(String::new, |info| info.comic.clone());
        cx.backend()
            .save_progress(
                comic,
                SaveProgressPayload {
                    chapter_id: write.chapter,
                    last_page: i64::from(write.last_page),
                    total_pages: i64::from(write.total_pages),
                    is_read: write.is_read,
                },
                cx,
            )
            .detach();
    }

    /// Writes what was waiting for a pause.
    fn flush(&mut self, cx: &mut App) {
        for (write, _) in std::mem::take(&mut self.waiting).into_values() {
            self.store(write, cx);
        }
    }
}

impl HeldPage {
    fn of(job: &PageJob) -> Self {
        Self {
            generation: job.generation,
            width: job.width,
            height: job.height,
            tiles: BTreeMap::new(),
        }
    }

    fn into_images(self) -> impl Iterator<Item = Arc<RenderImage>> {
        self.tiles.into_values().map(|tile| tile.image)
    }

    /// Where the pictures go when the page is drawn at `width` x `height` with
    /// its corner at `x`, `y`. That is the size they were cut for, except for
    /// the moment between zooming and the new pictures.
    fn place(&self, x: i64, y: i64, width: u32, height: u32) -> impl Iterator<Item = Placed> + '_ {
        let across = Ratio(width, self.width);
        let down = Ratio(height, self.height);
        self.tiles.values().map(move |tile| match tile.fitted {
            Some((own_width, own_height)) => {
                let (own_width, own_height) = (across.of(own_width), down.of(own_height));
                Placed {
                    image: Arc::clone(&tile.image),
                    frame: 0,
                    x: x + (i64::from(width) - i64::from(own_width)) / 2,
                    y: y + (i64::from(height) - i64::from(own_height)) / 2,
                    width: own_width,
                    height: own_height,
                }
            }
            None => {
                // From edge to edge, so that neighbours always meet.
                let (top, bottom) = (down.of(tile.top), down.of(tile.top + tile.rows));
                Placed {
                    image: Arc::clone(&tile.image),
                    frame: 0,
                    x,
                    y: y + i64::from(top),
                    width,
                    height: bottom - top,
                }
            }
        })
    }

    /// Whether pictures cover all of the page between the rows `from` and `to`
    /// (of a page drawn `height` rows tall).
    fn covers(&self, from: i64, to: i64, height: u32) -> bool {
        let down = Ratio(height, self.height);
        let to = to.min(i64::from(height));
        let mut covered = from.max(0);
        for tile in self.tiles.values() {
            if tile.fitted.is_some() {
                return true;
            }
            if i64::from(down.of(tile.top)) > covered {
                break;
            }
            covered = covered.max(i64::from(down.of(tile.top + tile.rows)));
        }
        covered >= to
    }
}

/// Scales whole pixels from one size to another.
#[derive(Clone, Copy)]
struct Ratio(u32, u32);

impl Ratio {
    fn of(self, value: u32) -> u32 {
        if self.0 == self.1 || self.1 == 0 {
            return value;
        }
        let scaled = u64::from(value) * u64::from(self.0) + u64::from(self.1) / 2;
        u32::try_from(scaled / u64::from(self.1)).unwrap_or(u32::MAX)
    }
}

fn info_of(loaded: &LoadedChapter) -> ChapterInfo {
    let context = &loaded.context;
    ChapterInfo {
        comic: context.comic_source_path.clone(),
        comic_title: context.comic_title.clone(),
        path: context.chapter_source_path.clone(),
        title: context.title.clone(),
        number: context.chapter_position,
        total: context.chapter_total,
        pages: loaded.pages.len(),
    }
}

fn meta_of(loaded: &LoadedChapter) -> ChapterMeta {
    ChapterMeta {
        id: loaded.context.chapter_id,
        prev: loaded.context.prev_chapter_id,
        next: loaded.context.next_chapter_id,
        pages: loaded.pages.iter().map(page_meta).collect(),
        progress: loaded.progress.as_ref().map(|progress| StoredProgress {
            last_page: progress.last_page,
            is_read: progress.is_read,
        }),
    }
}

fn page_meta(page: &PageInfo) -> PageMeta {
    PageMeta {
        size: page.width.zip(page.height),
        // GIF is the only animated format told by its name. An animated WebP
        // shows its first picture.
        animated: page
            .name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("gif")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_edges_meet_and_end_at_the_page() {
        let down = Ratio(2625, 3000);
        assert_eq!(down.of(3000), 2625);
        assert_eq!(down.of(0), 0);
        // One tile's bottom is the next one's top by construction.
        assert_eq!(down.of(1024), 896);
        assert_eq!(Ratio(7, 7).of(5), 5);
    }
}
