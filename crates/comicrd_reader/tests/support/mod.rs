//! A stand-in for the app: it carries out what the engine says the way the
//! real reader would, and keeps a record of it.

// Each test file uses its own part of this.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use comicrd_reader::{
    ChapterId, ChapterMeta, Command, Engine, Input, PageJob, PageKey, PageMeta, ProgressWrite,
    StoredProgress, Tiles, ViewSpec, When,
};

/// The window of the Flutter reader's tests: 1200x800 at 100%, pages 10 px
/// apart, 78 px free above the first page and 90 below the last.
pub const VIEW: ViewSpec = ViewSpec {
    width: 1200,
    height: 800,
    scale: 1.0,
    zoom: 1.0,
    page_gap: 10.0,
    force_portrait: false,
    pad_top: 78.0,
    pad_bottom: 90.0,
};

/// A small seeded generator (xorshift64*), so a failing case can be run
/// again.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number in `0..bound`.
    pub fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound.max(1)
    }

    /// A number in `low..=high`.
    pub fn between(&mut self, low: i64, high: i64) -> i64 {
        low + self.below(u64::try_from(high - low + 1).unwrap_or(1)) as i64
    }

    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u64) as usize]
    }

    pub fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

/// A chapter with `pages` and no neighbours.
pub fn chapter(id: ChapterId, pages: Vec<PageMeta>) -> ChapterMeta {
    ChapterMeta {
        id,
        prev: None,
        next: None,
        pages,
        progress: None,
    }
}

/// Progress stored for a chapter that was left unfinished at `last_page`.
pub fn in_progress(last_page: i64) -> Option<StoredProgress> {
    Some(StoredProgress {
        last_page,
        is_read: false,
    })
}

/// A run of chapters `first..=last`, each knowing its neighbours, all with
/// the same pages and progress.
pub fn series(
    first: ChapterId,
    last: ChapterId,
    pages: &[PageMeta],
    progress: Option<StoredProgress>,
) -> BTreeMap<ChapterId, ChapterMeta> {
    (first..=last)
        .map(|id| {
            let meta = ChapterMeta {
                id,
                prev: (id > first).then_some(id - 1),
                next: (id < last).then_some(id + 1),
                pages: pages.to_vec(),
                progress,
            };
            (id, meta)
        })
        .collect()
}

/// The pictures the app holds for a page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pictures {
    pub generation: u32,
    pub tiles: BTreeSet<u32>,
}

pub struct Reader {
    pub engine: Engine,
    /// The view last given to the engine.
    pub view: ViewSpec,
    /// The list's scroll offset, as the app holds it.
    pub top: i64,
    pub now: u64,
    /// The chapters that can be loaded.
    pub library: BTreeMap<ChapterId, ChapterMeta>,
    /// Chapters whose load fails.
    pub failing: BTreeSet<ChapterId>,
    /// Answer `LoadChapter` at once. Off to answer by hand.
    pub auto_load: bool,
    /// Report back to the engine where the list went after it was moved.
    pub echo: bool,
    /// Rows the list lands off the row it was sent to (a list that rounds
    /// its offset differently).
    pub echo_error: i64,
    pub writes: Vec<(ProgressWrite, When)>,
    pub loads: Vec<ChapterId>,
    pub entered: Vec<ChapterId>,
    pub opened: Vec<(ChapterId, Option<u32>)>,
    pub relayouts: Vec<(u64, i64, i64)>,
    pub jumps: Vec<i64>,
    /// Every job handed out, in order.
    pub requested: Vec<PageJob>,
    /// Jobs on their way, oldest first.
    pub flying: VecDeque<PageJob>,
    pub cancelled: Vec<PageKey>,
    pub store: BTreeMap<PageKey, Pictures>,
}

impl Reader {
    /// A reader over `library`, not opened yet.
    pub fn new(library: BTreeMap<ChapterId, ChapterMeta>, unlimited: bool) -> Self {
        Self {
            engine: Engine::new(unlimited),
            view: VIEW,
            top: 0,
            now: 1_000,
            library,
            failing: BTreeSet::new(),
            auto_load: true,
            echo: true,
            echo_error: 0,
            writes: Vec::new(),
            loads: Vec::new(),
            entered: Vec::new(),
            opened: Vec::new(),
            relayouts: Vec::new(),
            jumps: Vec::new(),
            requested: Vec::new(),
            flying: VecDeque::new(),
            cancelled: Vec::new(),
            store: BTreeMap::new(),
        }
    }

    /// A reader opened at `chapter` in `view`.
    pub fn open(
        library: BTreeMap<ChapterId, ChapterMeta>,
        chapter: ChapterId,
        view: ViewSpec,
        unlimited: bool,
    ) -> Self {
        let mut reader = Self::new(library, unlimited);
        reader.send(Input::Viewport(view));
        let meta = reader.library[&chapter].clone();
        reader.send(Input::Opened(meta));
        reader
    }

    /// Gives the engine an input and carries out everything that follows
    /// from it. Returns every command it answered with.
    pub fn send(&mut self, input: Input) -> Vec<Command> {
        if let Input::Viewport(view) = &input {
            self.view = *view;
        }
        let mut all = Vec::new();
        let mut queue = VecDeque::from([Some(input)]);
        while let Some(next) = queue.pop_front() {
            // `None` stands for the list reporting where it is now, after
            // the engine moved it.
            let input = next.unwrap_or(Input::Scrolled {
                top: self.top + self.echo_error,
                at_ms: self.now,
            });
            let commands = self.engine.handle(input);
            let relayouts = commands
                .iter()
                .filter(|command| matches!(command, Command::Relayout { .. }))
                .count();
            assert!(
                relayouts <= 1,
                "more than one relayout in a turn: {commands:?}"
            );
            for command in &commands {
                self.carry_out(command, &mut queue);
            }
            all.extend(commands);
        }
        all
    }

    fn carry_out(&mut self, command: &Command, queue: &mut VecDeque<Option<Input>>) {
        match command {
            Command::Relayout {
                version,
                top,
                shift,
            } => {
                assert_eq!(*version, self.engine.layout_version());
                self.relayouts.push((*version, *top, *shift));
                self.moved_to(*top, queue);
            }
            Command::ScrollTo { top } => {
                self.jumps.push(*top);
                self.moved_to(*top, queue);
            }
            Command::LoadChapter { id, .. } => {
                self.loads.push(*id);
                if self.auto_load {
                    queue.push_back(Some(self.answer(*id)));
                }
            }
            Command::OpenChapter { id, page } => self.opened.push((*id, *page)),
            Command::SaveProgress { write, when } => self.writes.push((*write, *when)),
            Command::ChapterEntered { chapter } => self.entered.push(*chapter),
            Command::Cancel { key } => {
                self.flying.retain(|job| job.key != *key);
                self.cancelled.push(*key);
            }
            Command::Keep {
                key,
                generation,
                tiles,
            } => {
                assert!(!tiles.is_empty(), "an empty keep for {key:?}");
                let pictures = self.store.entry(*key).or_default();
                if pictures.generation != *generation {
                    *pictures = Pictures {
                        generation: *generation,
                        tiles: BTreeSet::new(),
                    };
                }
                for tile in tiles {
                    assert!(
                        pictures.tiles.insert(*tile),
                        "tile {tile} of {key:?} kept twice"
                    );
                }
            }
            Command::Discard { .. } => {}
            Command::Drop { key, tiles } => match tiles {
                Tiles::All => {
                    assert!(
                        self.store.remove(key).is_some(),
                        "dropped {key:?}, never held"
                    );
                }
                Tiles::Only(tiles) => {
                    let pictures = self
                        .store
                        .get_mut(key)
                        .expect("pictures to drop tiles from");
                    for tile in tiles {
                        assert!(
                            pictures.tiles.remove(tile),
                            "tile {tile} of {key:?} not held"
                        );
                    }
                    assert!(
                        !pictures.tiles.is_empty(),
                        "the last tile goes with Tiles::All"
                    );
                }
            },
        }
    }

    fn moved_to(&mut self, top: i64, queue: &mut VecDeque<Option<Input>>) {
        self.top = top;
        if self.echo {
            queue.push_back(None);
        }
    }

    /// What loading `id` comes back with.
    pub fn answer(&self, id: ChapterId) -> Input {
        match self.library.get(&id) {
            Some(meta) if !self.failing.contains(&id) => Input::ChapterLoaded(meta.clone()),
            _ => Input::ChapterFailed { id },
        }
    }

    /// The user scrolls the list to `top`, 16 ms after the last event.
    pub fn scroll_to(&mut self, top: i64) -> Vec<Command> {
        self.now += 16;
        self.top = top.clamp(0, self.engine.max_top());
        self.send(Input::Scrolled {
            top: self.top,
            at_ms: self.now,
        })
    }

    pub fn scroll_by(&mut self, rows: i64) -> Vec<Command> {
        self.scroll_to(self.top + rows)
    }

    /// Scrolls so that strip row `row` is under the middle of the viewport.
    pub fn centre_on(&mut self, row: i64) -> Vec<Command> {
        self.scroll_to(row - self.screen() / 2)
    }

    /// Time passes with nothing happening.
    pub fn wait(&mut self, ms: u64) -> Vec<Command> {
        self.now += ms;
        self.send(Input::Tick { at_ms: self.now })
    }

    /// Rows of one screen.
    pub fn screen(&self) -> i64 {
        i64::from(self.view.height)
    }

    /// Hands out every job the engine has, without finishing any.
    pub fn take_jobs(&mut self) {
        while let Some(job) = self.engine.next_job() {
            assert!(
                self.flying.iter().all(|flying| flying.key != job.key),
                "two jobs at once for {:?}",
                job.key
            );
            assert_eq!(job.generation, self.engine.generation());
            assert_eq!(job.tile_heights.iter().sum::<u32>(), job.height);
            assert!(!job.keep.is_empty(), "a job nobody wants: {job:?}");
            assert!(
                job.keep
                    .iter()
                    .all(|&tile| (tile as usize) < job.tile_heights.len())
            );
            assert!(
                job.keep
                    .iter()
                    .all(|&tile| !self.engine.is_held(job.key.tile(tile))),
                "asked for a tile already held: {job:?}"
            );
            self.requested.push(job.clone());
            self.flying.push_back(job);
        }
    }

    /// The oldest job on its way finishes.
    pub fn finish_one(&mut self) -> bool {
        let Some(job) = self.flying.pop_front() else {
            return false;
        };
        self.send(Input::PageReady {
            key: job.key,
            generation: job.generation,
        });
        true
    }

    /// Decodes until no page is missing.
    pub fn pump(&mut self) {
        loop {
            self.take_jobs();
            if !self.finish_one() {
                break;
            }
        }
    }

    /// How often a page was asked for.
    pub fn requests_of(&self, key: PageKey) -> usize {
        self.requested.iter().filter(|job| job.key == key).count()
    }

    /// The ids of the chained chapters, in order.
    pub fn chapters(&self) -> Vec<ChapterId> {
        self.engine.chapters().map(|chapter| chapter.id).collect()
    }

    /// The chapter and page being read.
    pub fn at(&self) -> (ChapterId, u32) {
        let position = self.engine.position().expect("a position");
        (position.chapter, position.page)
    }

    /// The writes as (chapter, page, read), in order.
    pub fn written(&self) -> Vec<(ChapterId, u32, bool)> {
        self.writes
            .iter()
            .map(|(write, _)| (write.chapter, write.last_page, write.is_read))
            .collect()
    }

    /// What the app holds must be exactly what the engine believes it holds.
    pub fn assert_store_matches(&self) {
        let generation = self.engine.generation();
        for (key, pictures) in &self.store {
            if pictures.generation != generation {
                continue;
            }
            for &tile in &pictures.tiles {
                assert!(
                    self.engine.is_held(key.tile(tile)),
                    "{key:?} tile {tile} held unknown to the engine"
                );
            }
        }
        let held: usize = self
            .store
            .values()
            .filter(|pictures| pictures.generation == generation)
            .map(|pictures| pictures.tiles.len())
            .sum();
        assert_eq!(held, self.engine.stats().held_tiles);
    }
}
