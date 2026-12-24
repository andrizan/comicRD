//! Which page pictures are held, which are on their way, and which page to
//! fetch next.
//!
//! The unit of work is a page: one decode yields every tile of it, top to
//! bottom. The engine therefore never has two jobs for one page at a time, and
//! decides which tiles to keep as they come, by what the window wants then: a
//! page many screens tall shows its beginning long before its end is decoded. A
//! page that scrolled further into the window meanwhile keeps the tiles that
//! came into reach.

use std::collections::{BTreeMap, BTreeSet};

use crate::engine::{Command, Tiles};
use crate::layout::StripLayout;
use crate::model::{ChapterId, PageKey, TileKey};
use crate::window::Plan;

/// One page to decode and cut into tiles.
///
/// The job should produce every tile of the page: which of them are kept is
/// decided as it reports them ([`Command::Keep`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PageJob {
    pub key: PageKey,
    /// The view the sizes below belong to; goes back with the result.
    pub generation: u32,
    /// The page's size on screen, in device pixels.
    pub width: u32,
    pub height: u32,
    /// The height of every tile, top to bottom. They add up to `height`.
    pub tile_heights: Vec<u32>,
    /// One picture that keeps its own shape inside `width` x `height`,
    /// instead of being resized to exactly that.
    pub contain: bool,
    /// The tiles that made the page worth decoding now.
    pub keep: Vec<u32>,
}

#[derive(Clone, Debug, Default)]
struct PageState {
    /// Tiles the app holds, cut for the current generation.
    held: BTreeSet<u32>,
    /// A job for this page is on its way.
    flying: bool,
    /// The app still shows pictures of this page from an older generation.
    stale: bool,
    /// Decoding failed. Not asked for again: a broken file stays broken.
    failed: bool,
}

impl PageState {
    fn is_idle(&self) -> bool {
        self.held.is_empty() && !self.flying && !self.stale && !self.failed
    }
}

/// The book-keeping of page pictures.
#[derive(Clone, Debug, Default)]
pub struct Schedule {
    /// Counts the views that changed the size of a page. Pictures cut for
    /// an older one no longer fit.
    generation: u32,
    pages: BTreeMap<PageKey, PageState>,
    plan: Plan,
}

impl Schedule {
    #[must_use]
    pub const fn generation(&self) -> u32 {
        self.generation
    }

    #[must_use]
    pub const fn plan(&self) -> &Plan {
        &self.plan
    }

    /// Whether the app holds this tile, cut for the current generation.
    #[must_use]
    pub fn is_held(&self, key: TileKey) -> bool {
        self.pages
            .get(&key.page_key())
            .is_some_and(|state| state.held.contains(&key.tile))
    }

    /// Every tile held, by key.
    pub fn held(&self) -> impl Iterator<Item = TileKey> + '_ {
        self.pages
            .iter()
            .flat_map(|(&key, state)| state.held.iter().map(move |&tile| key.tile(tile)))
    }

    /// The pages with a job on its way.
    pub fn in_flight(&self) -> impl Iterator<Item = PageKey> + '_ {
        self.pages
            .iter()
            .filter_map(|(&key, state)| state.flying.then_some(key))
    }

    #[must_use]
    pub fn is_failed(&self, key: PageKey) -> bool {
        self.pages.get(&key).is_some_and(|state| state.failed)
    }

    /// Whether the app still shows this page through pictures of an older
    /// generation.
    #[must_use]
    pub fn is_stale(&self, key: PageKey) -> bool {
        self.pages.get(&key).is_some_and(|state| state.stale)
    }

    /// Takes a new plan: lets go of what it no longer wants.
    pub fn replan(&mut self, plan: Plan, out: &mut Vec<Command>) {
        self.plan = plan;
        let plan = &self.plan;
        self.pages.retain(|&key, state| {
            let wanted = plan.has_page(key);
            let dropped: Vec<u32> = state
                .held
                .extract_if(.., |&tile| !plan.contains(key.tile(tile)))
                .collect();
            if state.stale && !wanted {
                state.stale = false;
                out.push(Command::Drop {
                    key,
                    tiles: Tiles::All,
                });
            } else if !dropped.is_empty() {
                let tiles = if state.held.is_empty() && !state.stale {
                    Tiles::All
                } else {
                    Tiles::Only(dropped)
                };
                out.push(Command::Drop { key, tiles });
            }
            // A job whose page left the window altogether is wasted work.
            // One whose page is still wanted runs on: what it keeps is
            // decided when it lands.
            if state.flying && !wanted {
                state.flying = false;
                out.push(Command::Cancel { key });
            }
            !state.is_idle()
        });
    }

    /// The most urgent page with a tile missing from the window and no job
    /// on its way: what is on screen first (nearest the centre), then where
    /// reading is heading (nearest first), then what lies behind.
    pub fn next_job(&mut self, layout: &StripLayout) -> Option<PageJob> {
        let (first, _) = self
            .plan
            .iter()
            .filter(|(key, planned)| {
                planned.needed
                    && self.pages.get(&key.page_key()).is_none_or(|state| {
                        !state.failed && !state.flying && !state.held.contains(&key.tile)
                    })
            })
            .min_by_key(|&(key, planned)| (planned.zone, planned.distance, key))?;
        let key = first.page_key();
        let page_box = layout.box_of(key)?;
        let state = self.pages.entry(key).or_default();
        let keep = self
            .plan
            .tiles_of(key)
            .map(|(tile, _)| tile.tile)
            .filter(|tile| !state.held.contains(tile))
            .collect();
        state.flying = true;
        Some(PageJob {
            key,
            generation: self.generation,
            width: page_box.width,
            height: page_box.height,
            tile_heights: page_box.tile_heights(),
            contain: page_box.contain,
            keep,
        })
    }

    /// A job still at work has the first `tiles` tiles of its page. Says which
    /// of them to show already: the ones the window wants now. About the others
    /// there is nothing to say yet.
    ///
    /// While the page is shown through pictures of an older generation they
    /// stay until the job is done: they cover all of it, the first tiles do not.
    pub fn tiles_ready(
        &mut self,
        key: PageKey,
        generation: u32,
        tiles: u32,
        out: &mut Vec<Command>,
    ) {
        let Some(state) = self
            .pages
            .get_mut(&key)
            .filter(|state| generation == self.generation && state.flying && !state.stale)
        else {
            return;
        };
        let keep: Vec<u32> = self
            .plan
            .tiles_of(key)
            .map(|(tile, _)| tile.tile)
            .filter(|tile| *tile < tiles && !state.held.contains(tile))
            .collect();
        if !keep.is_empty() {
            state.held.extend(keep.iter().copied());
            out.push(Command::Keep {
                key,
                generation,
                tiles: keep,
            });
        }
    }

    /// A job came back with the page's tiles. Says which of them to keep:
    /// the ones the window wants now.
    pub fn page_ready(&mut self, key: PageKey, generation: u32, out: &mut Vec<Command>) {
        let landed = generation == self.generation
            && self
                .pages
                .get_mut(&key)
                .is_some_and(|state| std::mem::take(&mut state.flying));
        let keep: Vec<u32> = if landed {
            let state = self.pages.entry(key).or_default();
            self.plan
                .tiles_of(key)
                .map(|(tile, _)| tile.tile)
                .filter(|tile| !state.held.contains(tile))
                .collect()
        } else {
            Vec::new()
        };
        if keep.is_empty() {
            // Cut for another view, cancelled, or scrolled out of reach
            // while it was decoded.
            out.push(Command::Discard { key, generation });
            self.pages.retain(|_, state| !state.is_idle());
            return;
        }
        let state = self.pages.entry(key).or_default();
        state.held.extend(keep.iter().copied());
        state.stale = false;
        out.push(Command::Keep {
            key,
            generation,
            tiles: keep,
        });
    }

    /// A job failed for good (not merely cancelled).
    pub fn page_failed(&mut self, key: PageKey, generation: u32) {
        if generation == self.generation
            && let Some(state) = self.pages.get_mut(&key)
            && std::mem::take(&mut state.flying)
        {
            state.failed = true;
        }
    }

    /// Pages changed size: nothing held fits any more. The app goes on
    /// showing what it has until the new pictures land.
    pub fn new_generation(&mut self, out: &mut Vec<Command>) {
        self.generation = self.generation.wrapping_add(1);
        for (&key, state) in &mut self.pages {
            if std::mem::take(&mut state.flying) {
                out.push(Command::Cancel { key });
            }
            if !state.held.is_empty() {
                state.held.clear();
                state.stale = true;
            }
        }
    }

    /// A chapter left the strip: everything of it goes.
    pub fn forget_chapter(&mut self, chapter: ChapterId, out: &mut Vec<Command>) {
        self.release(out, |key| key.chapter == chapter);
    }

    /// The reader is closing: everything goes.
    pub fn clear(&mut self, out: &mut Vec<Command>) {
        self.release(out, |_| true);
        self.plan = Plan::default();
    }

    fn release(&mut self, out: &mut Vec<Command>, gone: impl Fn(PageKey) -> bool) {
        self.pages.retain(|&key, state| {
            if !gone(key) {
                return true;
            }
            if state.flying {
                out.push(Command::Cancel { key });
            }
            if !state.held.is_empty() || state.stale {
                out.push(Command::Drop {
                    key,
                    tiles: Tiles::All,
                });
            }
            false
        });
    }
}
