//! The reader as a state machine: what happened goes in, what to do comes
//! out.
//!
//! The engine does nothing by itself. The app feeds it [`Input`]s and carries
//! out the [`Command`]s it answers with: it scrolls the list, loads
//! chapters, decodes pages and writes progress. Everything the reader has to
//! get right (which chapter is being read, what is written when, which
//! neighbour to chain in, which pictures to keep) is decided here, where it
//! can be tested without a window.

use crate::anchor::Anchor;
use crate::layout::{Item, PageBox, StripLayout};
use crate::model::{ChapterId, ChapterMeta, End, PageKey, TileKey, ViewSpec};
use crate::progress::{Progress, ProgressWrite, When, initial_page};
use crate::schedule::{PageJob, Schedule};
use crate::strip::{Chained, Strip};
use crate::window::{self, Motion};

/// Something that happened.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// The chapter the reader was opened at, with its stored progress. Once
    /// per engine.
    Opened(ChapterMeta),
    /// The viewport, the screen or a display setting changed (also the first
    /// time they are known).
    Viewport(ViewSpec),
    /// Unlimited scroll was switched on or off.
    Unlimited(bool),
    /// The list scrolled: `top` is the first strip row on screen.
    Scrolled { top: i64, at_ms: u64 },
    /// Time passed without a scroll. Send it when [`Engine::next_wake`] says
    /// so.
    Tick { at_ms: u64 },
    /// A chapter asked for with [`Command::LoadChapter`] arrived.
    ChapterLoaded(ChapterMeta),
    /// A chapter asked for with [`Command::LoadChapter`] could not be
    /// loaded.
    ChapterFailed { id: ChapterId },
    /// A [`PageJob`] still at work has the first `tiles` tiles of its page in
    /// hand.
    TilesReady {
        key: PageKey,
        generation: u32,
        tiles: u32,
    },
    /// A [`PageJob`] finished and has all of the page's tiles in hand.
    PageReady { key: PageKey, generation: u32 },
    /// A [`PageJob`] failed for good. Not for one that was cancelled.
    PageFailed { key: PageKey, generation: u32 },
    /// The user asked to go somewhere.
    Jump(Target),
    /// The reader is closing.
    Close,
}

/// Where a jump goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// A page of the chapter being read.
    Page(u32),
    /// So many pages on (or back) from the current one, rolling over into a
    /// neighbouring chapter that is chained in.
    PageBy(i32),
    /// The first page of the chapter being read.
    ChapterStart,
    /// The last rows of the chapter being read.
    ChapterEnd,
    PrevChapter,
    NextChapter,
    /// Any chapter, where it was left. One that is not chained in is opened.
    Chapter(ChapterId),
    /// A page of any chapter. A chapter that is not chained in is opened.
    ChapterPage {
        chapter: ChapterId,
        page: u32,
    },
}

/// Which tiles of a page a command is about.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Tiles {
    All,
    Only(Vec<u32>),
}

/// Something for the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// The list's items or their heights changed. Read them again
    /// ([`Engine::extents`]) and, in the same frame, put the list at `top`.
    /// `shift` is how far what was on screen moved: add it to a scroll
    /// animation that is running. At most one per [`Engine::handle`].
    Relayout { version: u64, top: i64, shift: i64 },
    /// Put the list at `top` at once and stop any scroll animation.
    ScrollTo { top: i64 },
    /// Load this chapter's pages and stored progress, then answer with
    /// [`Input::ChapterLoaded`] or [`Input::ChapterFailed`].
    LoadChapter { end: End, id: ChapterId },
    /// The jump's target is not chained in: open it in a new reader, at
    /// `page` when one is given. This engine has closed.
    OpenChapter { id: ChapterId, page: Option<u32> },
    /// Store this progress. Writes are to land in the order given.
    SaveProgress { write: ProgressWrite, when: When },
    /// Reading moved on into this chapter: it is the comic's last opened one
    /// from now on.
    ChapterEntered { chapter: ChapterId },
    /// Stop this page's job if it is still running. Its result is refused.
    Cancel { key: PageKey },
    /// Show these tiles of the job that just reported back. Once it has
    /// finished, let go of the others it made; until then they may still be
    /// asked for. Pictures of the page cut for an older generation go as well.
    Keep {
        key: PageKey,
        generation: u32,
        tiles: Vec<u32>,
    },
    /// Throw away everything the job that just reported back made.
    Discard { key: PageKey, generation: u32 },
    /// Free pictures held for this page.
    Drop { key: PageKey, tiles: Tiles },
}

/// Where reading is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Position {
    pub chapter: ChapterId,
    pub page: u32,
    /// Pages in the chapter.
    pub pages: u32,
    /// The chapters before and after it in the comic, chained in or not.
    pub prev: Option<ChapterId>,
    pub next: Option<ChapterId>,
}

/// Counts for tests and the benchmark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub chapters: usize,
    pub held_tiles: usize,
    pub held_rows: i64,
    pub jobs_in_flight: usize,
    /// Rows of every tile the window wants right now.
    pub wanted_rows: i64,
    /// The most rows of tiles the window may want.
    pub cap_rows: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Until both the chapter and the view are known.
    Waiting,
    Reading,
    /// Closed, or left for another chapter. Nothing is answered any more.
    Closed,
}

/// How the chapter being read changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Crossing {
    /// Scrolled on into a later chapter: what was passed is read to the end.
    ReadOn,
    /// Scrolled back, or jumped: the chapter left stays where it was.
    Moved,
    /// The layout moved under the viewport. Nobody read anything.
    Silent,
}

/// What one call to [`Engine::handle`] gathers.
#[derive(Default)]
struct Turn {
    out: Vec<Command>,
    /// The scroll position before the first layout change of this call.
    relaid_from: Option<i64>,
}

fn page_number(page: usize) -> u32 {
    u32::try_from(page).unwrap_or(u32::MAX)
}

/// The reader's rules. See the module's notes.
#[derive(Clone, Debug)]
pub struct Engine {
    unlimited: bool,
    view: Option<ViewSpec>,
    /// The chapter to open, until the view is known too.
    waiting: Option<ChapterMeta>,
    strip: Strip,
    /// Counts layout changes, for the app to know when to read the items
    /// again.
    version: u64,
    /// The first strip row on screen.
    top: i64,
    /// The list was just told where to go. Its report of having arrived is
    /// not a scroll.
    echo: bool,
    motion: Motion,
    /// Slot of the chapter being read, and the page within it.
    active: usize,
    page: u32,
    progress: Progress,
    schedule: Schedule,
    stage: Stage,
}

impl Engine {
    /// A reader that has not been given its chapter yet. With `unlimited`
    /// the neighbouring chapters are chained in as reading nears them.
    #[must_use]
    pub fn new(unlimited: bool) -> Self {
        Self {
            unlimited,
            view: None,
            waiting: None,
            strip: Strip::default(),
            version: 0,
            top: 0,
            echo: false,
            motion: Motion::default(),
            active: 0,
            page: 0,
            progress: Progress::default(),
            schedule: Schedule::default(),
            stage: Stage::Waiting,
        }
    }

    /// Takes in what happened and says what to do about it.
    #[must_use = "the commands are all the engine does: carry them out"]
    pub fn handle(&mut self, input: Input) -> Vec<Command> {
        if self.stage == Stage::Closed {
            return Vec::new();
        }
        let mut turn = Turn::default();
        match input {
            Input::Opened(chapter) => self.opened(chapter, &mut turn),
            Input::Viewport(view) => self.viewport(view, &mut turn),
            Input::Unlimited(on) => {
                self.unlimited = on;
                if self.is_reading() {
                    self.settle(&mut turn);
                }
            }
            Input::Scrolled { top, at_ms } => self.scrolled(top, at_ms, &mut turn),
            Input::Tick { at_ms } => {
                if self.motion.tick(at_ms) && self.is_reading() {
                    self.replan(&mut turn);
                }
            }
            Input::ChapterLoaded(chapter) if chapter.pages.is_empty() => {
                self.chapter_failed(chapter.id, &mut turn);
            }
            Input::ChapterLoaded(chapter) => self.chapter_loaded(chapter, &mut turn),
            Input::ChapterFailed { id } => self.chapter_failed(id, &mut turn),
            Input::TilesReady {
                key,
                generation,
                tiles,
            } => {
                self.schedule
                    .tiles_ready(key, generation, tiles, &mut turn.out);
            }
            Input::PageReady { key, generation } => {
                self.schedule.page_ready(key, generation, &mut turn.out);
            }
            Input::PageFailed { key, generation } => self.schedule.page_failed(key, generation),
            Input::Jump(target) => self.jump(target, &mut turn),
            Input::Close => self.leave(None, &mut turn),
        }
        if let Some(from) = turn.relaid_from {
            turn.out.push(Command::Relayout {
                version: self.version,
                top: self.top,
                shift: self.top - from,
            });
        }
        turn.out
    }

    // --- queries -----------------------------------------------------------

    /// The next page to decode, most urgent first, or nothing when no page
    /// is missing. Ask whenever a worker is free; a page handed out is not
    /// handed out again until it reports back.
    #[must_use = "a job handed out counts as running until it reports back"]
    pub fn next_job(&mut self) -> Option<PageJob> {
        if !self.is_reading() {
            return None;
        }
        self.schedule.next_job(self.strip.layout())
    }

    /// When to send an [`Input::Tick`], if anything waits for time to pass.
    #[must_use]
    pub fn next_wake(&self) -> Option<u64> {
        self.motion.rests_at().filter(|_| self.is_reading())
    }

    /// Changes whenever the list's items or their heights do.
    #[must_use]
    pub const fn layout_version(&self) -> u64 {
        self.version
    }

    /// Changes whenever pages change size: pictures cut before no longer
    /// fit.
    #[must_use]
    pub const fn generation(&self) -> u32 {
        self.schedule.generation()
    }

    /// The first strip row on screen, as the engine knows it.
    #[must_use]
    pub const fn top(&self) -> i64 {
        self.top
    }

    /// The furthest the list can scroll.
    #[must_use]
    pub fn max_top(&self) -> i64 {
        self.strip.layout().max_top(self.screen())
    }

    /// Where everything sits.
    #[must_use]
    pub const fn layout(&self) -> &StripLayout {
        self.strip.layout()
    }

    #[must_use]
    pub const fn item_count(&self) -> usize {
        self.strip.layout().item_count()
    }

    /// List item `index`: what it is, where it starts, how many rows it
    /// takes.
    #[must_use]
    pub fn item(&self, index: usize) -> Option<Item> {
        self.strip.layout().item(index)
    }

    /// The rows of every list item, in order.
    pub fn extents(&self) -> impl Iterator<Item = u32> + '_ {
        self.strip.layout().extents()
    }

    /// The size a page is drawn at and how it is cut into tiles.
    #[must_use]
    pub fn page_box(&self, key: PageKey) -> Option<PageBox> {
        self.strip.layout().box_of(key)
    }

    /// The chapter and page being read.
    #[must_use]
    pub fn position(&self) -> Option<Position> {
        let entry = self.strip.entry(self.active)?;
        Some(Position {
            chapter: entry.meta.id,
            page: self.page,
            pages: page_number(entry.meta.pages.len()),
            prev: entry.meta.prev,
            next: entry.meta.next,
        })
    }

    /// The strip rows a scrollbar over the chapter being read spans.
    #[must_use]
    pub fn chapter_span(&self) -> Option<(i64, i64)> {
        self.is_reading()
            .then(|| self.strip.layout().chapter_span(self.active))
    }

    /// The chapters chained in, in reading order.
    pub fn chapters(&self) -> impl Iterator<Item = &ChapterMeta> + '_ {
        self.strip.entries().iter().map(|entry| &entry.meta)
    }

    /// Whether the app holds this tile, cut for the current generation.
    #[must_use]
    pub fn is_held(&self, key: TileKey) -> bool {
        self.schedule.is_held(key)
    }

    /// Whether decoding this page failed.
    #[must_use]
    pub fn is_failed(&self, key: PageKey) -> bool {
        self.schedule.is_failed(key)
    }

    /// Whether the chapter being loaded for `end` is still on its way.
    #[must_use]
    pub const fn is_loading(&self, end: End) -> bool {
        self.strip.loading(end).is_some()
    }

    /// Whether the reader has closed or left for another chapter.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.stage == Stage::Closed
    }

    #[must_use]
    pub fn stats(&self) -> Stats {
        let layout = self.strip.layout();
        let held: Vec<TileKey> = self.schedule.held().collect();
        Stats {
            chapters: self.strip.len(),
            held_tiles: held.len(),
            held_rows: held
                .iter()
                .filter_map(|&key| layout.place(key))
                .map(|tile| i64::from(tile.rows))
                .sum(),
            jobs_in_flight: self.schedule.in_flight().count(),
            wanted_rows: self.schedule.plan().rows(),
            cap_rows: window::cap_rows(self.screen()),
        }
    }

    // --- helpers -------------------------------------------------------------

    fn is_reading(&self) -> bool {
        self.stage == Stage::Reading && !self.strip.is_empty()
    }

    /// Rows of one screen.
    fn screen(&self) -> i64 {
        self.view.map_or(0, |view| i64::from(view.height))
    }

    /// The row under the middle of the viewport: the reading point.
    fn centre(&self) -> i64 {
        self.top + self.screen() / 2
    }

    fn anchor(&self) -> Option<Anchor> {
        Anchor::capture(self.strip.layout(), self.centre())
    }

    /// Puts the viewport back so that `anchor` is under its centre again.
    fn restore(&mut self, anchor: Option<Anchor>) {
        if let Some(point) = anchor.and_then(|anchor| anchor.resolve(self.strip.layout())) {
            self.top = point - self.screen() / 2;
        }
        self.top = self.top.clamp(0, self.max_top());
        self.echo = true;
    }

    // --- inputs --------------------------------------------------------------

    fn opened(&mut self, chapter: ChapterMeta, turn: &mut Turn) {
        if self.stage != Stage::Waiting {
            return;
        }
        match self.view {
            Some(view) => self.start(chapter, &view, turn),
            None => self.waiting = Some(chapter),
        }
    }

    fn start(&mut self, chapter: ChapterMeta, view: &ViewSpec, turn: &mut Turn) {
        self.stage = Stage::Reading;
        if chapter.pages.is_empty() {
            return;
        }
        let initial = initial_page(chapter.progress, chapter.pages.len());
        if let Some(write) = self.progress.opened(&chapter, initial) {
            turn.out.push(Command::SaveProgress {
                write,
                when: When::Now,
            });
        }
        self.strip.open(chapter, view);
        self.version += 1;
        self.active = 0;
        self.page = initial;
        // The page opens with its top at the top of the viewport.
        let top = self.strip.layout().image_top(0, initial as usize);
        self.top = top.clamp(0, self.max_top());
        self.echo = true;
        turn.relaid_from = Some(self.top);
        // From here on the page being read is the one under the viewport's
        // centre, as after any other move.
        self.track(false, turn);
        self.settle(turn);
    }

    fn viewport(&mut self, view: ViewSpec, turn: &mut Turn) {
        let Some(old) = self.view.replace(view) else {
            if let Some(chapter) = self.waiting.take() {
                self.start(chapter, &view, turn);
            }
            return;
        };
        if old == view || !self.is_reading() {
            return;
        }
        if old.same_layout(&view) {
            // Only the height changed: nothing moved, more or less of it
            // shows. The reading point moved with the window's middle,
            // which is the user's doing, like a scroll.
            self.top = self.top.clamp(0, self.max_top());
            self.track(true, turn);
        } else {
            // The spot under the old viewport's centre goes under the new
            // one's.
            let centre = self.top + i64::from(old.height) / 2;
            let anchor = Anchor::capture(self.strip.layout(), centre);
            turn.relaid_from.get_or_insert(self.top);
            let resized = self.strip.relayout(&view);
            self.version += 1;
            self.restore(anchor);
            if resized {
                self.schedule.new_generation(&mut turn.out);
            }
            // The layout moved under the viewport: nobody read on.
            self.track(false, turn);
        }
        self.settle(turn);
    }

    fn scrolled(&mut self, top: i64, at_ms: u64, turn: &mut Turn) {
        if !self.is_reading() {
            return;
        }
        let top = top.clamp(0, self.max_top());
        let delta = top - self.top;
        // The list reporting that it went where it was told is not a
        // scroll: after a jump the page stays the one jumped to, even when
        // another one is under the centre.
        let echo = std::mem::take(&mut self.echo) && delta.abs() <= 1;
        self.top = top;
        if !echo {
            self.motion.moved(delta, at_ms);
            if delta != 0 {
                self.track(true, turn);
            }
        }
        self.settle(turn);
    }

    fn chapter_loaded(&mut self, chapter: ChapterMeta, turn: &mut Turn) {
        let Some(view) = self.view.filter(|_| self.is_reading()) else {
            return;
        };
        let (id, stored) = (chapter.id, chapter.progress);
        let anchor = self.anchor();
        let from = self.top;
        match self.strip.loaded(chapter, &view) {
            Chained::Refused => return,
            Chained::Appended => {}
            Chained::Prepended => {
                // What is on screen stays where it is: the offset grows by
                // exactly what was put above it.
                self.active += 1;
                self.restore(anchor);
            }
        }
        self.progress.chained(id, stored);
        self.version += 1;
        turn.relaid_from.get_or_insert(from);
        self.track(false, turn);
        self.settle(turn);
    }

    /// The strip ends at a chapter that cannot be read, and says so there.
    fn chapter_failed(&mut self, id: ChapterId, turn: &mut Turn) {
        let anchor = self.anchor();
        let from = self.top;
        if !self.strip.load_failed(id) {
            return;
        }
        // Said above the first page, it pushes down what is on screen.
        self.restore(anchor);
        self.version += 1;
        turn.relaid_from.get_or_insert(from);
        self.settle(turn);
    }

    fn jump(&mut self, target: Target, turn: &mut Turn) {
        if !self.is_reading() {
            return;
        }
        match target {
            Target::Page(page) => self.go(self.active, page, turn),
            Target::ChapterStart => self.go(self.active, 0, turn),
            Target::ChapterEnd => {
                let layout = self.strip.layout();
                let top = (layout.content_bottom(self.active) - self.screen())
                    .max(layout.content_top(self.active));
                self.scroll_to(top, turn);
                self.track(true, turn);
            }
            Target::PageBy(delta) => self.step(delta, turn),
            Target::PrevChapter | Target::NextChapter => {
                let Some(entry) = self.strip.entry(self.active) else {
                    return;
                };
                let neighbour = if target == Target::PrevChapter {
                    entry.meta.prev
                } else {
                    entry.meta.next
                };
                let Some(id) = neighbour else {
                    return;
                };
                return self.jump(Target::Chapter(id), turn);
            }
            Target::Chapter(id) => {
                let chained = self
                    .strip
                    .slot_of(id)
                    .and_then(|slot| Some((slot, self.strip.entry(slot)?.initial_page)));
                let Some((slot, page)) = chained else {
                    return self.leave(Some(Command::OpenChapter { id, page: None }), turn);
                };
                // Already chained in: go there without reloading, to where
                // that chapter was left.
                self.go(slot, page, turn);
            }
            Target::ChapterPage { chapter, page } => {
                let Some(slot) = self.strip.slot_of(chapter) else {
                    let open = Command::OpenChapter {
                        id: chapter,
                        page: Some(page),
                    };
                    return self.leave(Some(open), turn);
                };
                self.go(slot, page, turn);
            }
        }
        self.settle(turn);
    }

    /// Steps `delta` pages within the chapter being read, rolling over into
    /// a neighbouring chapter that is chained in.
    fn step(&mut self, delta: i32, turn: &mut Turn) {
        let Some(pages) = self
            .strip
            .entry(self.active)
            .map(|entry| entry.meta.pages.len())
        else {
            return;
        };
        let target = i64::from(self.page) + i64::from(delta);
        let last = pages.saturating_sub(1);
        if target > i64::from(page_number(last)) && self.active + 1 < self.strip.len() {
            self.go(self.active + 1, 0, turn);
        } else if target < 0
            && let Some(before) = self.active.checked_sub(1)
        {
            // `go` stops at the chapter's last page.
            self.go(before, u32::MAX, turn);
        } else {
            let page = u32::try_from(target.max(0)).unwrap_or(u32::MAX);
            self.go(self.active, page, turn);
        }
    }

    /// Jumps to a page of a chained chapter: the page is the one being read
    /// from now on, and its top goes to the top of the viewport.
    fn go(&mut self, slot: usize, page: u32, turn: &mut Turn) {
        let Some(entry) = self.strip.entry(slot) else {
            return;
        };
        let (id, pages) = (entry.meta.id, entry.meta.pages.len());
        let Some(last) = pages.checked_sub(1) else {
            return;
        };
        let page = page.min(page_number(last));
        if slot != self.active {
            self.change_active(slot, page, Crossing::Moved, turn);
        } else if page != self.page {
            self.page = page;
            if let Some(write) = self.progress.page_changed(id, page, pages) {
                turn.out.push(Command::SaveProgress {
                    write,
                    when: When::Coalesced,
                });
            }
        }
        let top = self.strip.layout().image_top(slot, page as usize);
        self.scroll_to(top, turn);
    }

    fn scroll_to(&mut self, top: i64, turn: &mut Turn) {
        let top = top.clamp(0, self.max_top());
        if top == self.top {
            return;
        }
        self.top = top;
        self.motion.stop();
        self.echo = true;
        turn.out.push(Command::ScrollTo { top });
    }

    /// Leaves the reader: the chapter being read is written, whatever was
    /// written before, so that it is the most recent one. Exactly once.
    fn leave(&mut self, then: Option<Command>, turn: &mut Turn) {
        if let Some(entry) = self.strip.entry(self.active)
            && let Some(write) =
                self.progress
                    .leaving(entry.meta.id, self.page, entry.meta.pages.len())
        {
            turn.out.push(Command::SaveProgress {
                write,
                when: When::Now,
            });
        }
        self.schedule.clear(&mut turn.out);
        turn.out.extend(then);
        turn.relaid_from = None;
        self.stage = Stage::Closed;
    }

    // --- following the viewport ---------------------------------------------

    /// Finds the chapter and page under the viewport's centre. With
    /// `persist` the user read on, and progress follows; without it the
    /// layout moved by itself.
    fn track(&mut self, persist: bool, turn: &mut Turn) {
        let Some((slot, page)) = self.strip.layout().page_at(self.centre()) else {
            return;
        };
        let page = page_number(page);
        if slot != self.active {
            let how = match (persist, slot > self.active) {
                (false, _) => Crossing::Silent,
                (true, true) => Crossing::ReadOn,
                (true, false) => Crossing::Moved,
            };
            self.change_active(slot, page, how, turn);
        } else if page != self.page {
            self.page = page;
            if persist
                && let Some(entry) = self.strip.entry(slot)
                && let Some(write) =
                    self.progress
                        .page_changed(entry.meta.id, page, entry.meta.pages.len())
            {
                turn.out.push(Command::SaveProgress {
                    write,
                    when: When::Coalesced,
                });
            }
        }
    }

    /// Makes `slot` the chapter being read, at `page`.
    ///
    /// Both chapters are written at once and in order: the one left, then
    /// the one entered. Both rows carry the same second, so the order is
    /// what makes the chapter being read the most recent one.
    fn change_active(&mut self, slot: usize, page: u32, how: Crossing, turn: &mut Turn) {
        let (left, left_page) = (self.active, self.page);
        self.active = slot;
        self.page = page;
        let Some(entered) = self.strip.entry(slot) else {
            return;
        };
        let (entered_id, entered_pages) = (entered.meta.id, entered.meta.pages.len());
        let mut written = Vec::new();
        match how {
            Crossing::Silent => {
                self.progress.assume(entered_id, page);
                return;
            }
            Crossing::ReadOn => {
                // Scrolling on into a later chapter means everything before
                // it was read to the end, even if a fast scroll skipped the
                // last page.
                for passed in self.strip.entries().iter().take(slot).skip(left) {
                    let pages = passed.meta.pages.len();
                    let last = page_number(pages.saturating_sub(1));
                    written.extend(self.progress.crossed(passed.meta.id, last, pages));
                }
            }
            Crossing::Moved => {
                if let Some(entry) = self.strip.entry(left) {
                    let pages = entry.meta.pages.len();
                    written.extend(self.progress.crossed(entry.meta.id, left_page, pages));
                }
            }
        }
        written.extend(self.progress.crossed(entered_id, page, entered_pages));
        turn.out
            .extend(written.into_iter().map(|write| Command::SaveProgress {
                write,
                when: When::Now,
            }));
        turn.out.push(Command::ChapterEntered {
            chapter: entered_id,
        });
    }

    /// After anything moved: chain what is near, drop what is far, and
    /// choose the pictures to keep.
    fn settle(&mut self, turn: &mut Turn) {
        // A window with no height shows nothing (minimised): its pictures
        // go, but "near the end" means nothing there, so the strip stays.
        if self.screen() > 0 {
            self.chain(turn);
            self.trim(turn);
        }
        self.replan(turn);
    }

    fn chain(&mut self, turn: &mut Turn) {
        if !self.unlimited {
            return;
        }
        for end in [End::Bottom, End::Top] {
            if let Some(id) = self.strip.wants(end, self.top, self.screen()) {
                self.strip.mark_loading(end, id);
                turn.out.push(Command::LoadChapter { end, id });
            }
        }
    }

    fn trim(&mut self, turn: &mut Turn) {
        if !self.unlimited {
            return;
        }
        while let Some(end) = self
            .strip
            .trim_candidate(self.top, self.screen(), self.active)
        {
            let anchor = self.anchor();
            let from = self.top;
            let Some(id) = self.strip.trim(end) else {
                break;
            };
            if end == End::Top {
                self.active = self.active.saturating_sub(1);
            }
            self.schedule.forget_chapter(id, &mut turn.out);
            self.version += 1;
            turn.relaid_from.get_or_insert(from);
            self.restore(anchor);
        }
    }

    fn replan(&mut self, turn: &mut Turn) {
        let plan = window::plan(
            self.strip.layout(),
            self.screen(),
            self.top,
            &self.motion,
            |key| self.schedule.is_held(key),
        );
        self.schedule.replan(plan, &mut turn.out);
    }
}
