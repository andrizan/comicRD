//! Comic covers: loaded when a card on screen asks for one, kept up to a
//! budget, and let go in the order they were last shown.

use std::{collections::HashMap, sync::Arc};

use comicrd_core::ComicRdCore;
use gpui_kit::{App, AppContext as _, Context, Entity, RenderImage, Subscription, Window};
use image::Frame;

use super::{
    events::{AppEvent, EventBus},
    lanes::{Slots, decode},
};

/// Pictures kept, in bytes: about a hundred covers of the library grid, which
/// is several screens to scroll back through without loading anything.
const BUDGET: usize = 48 * 1024 * 1024;
/// Covers loaded at once. Few, because on a hard disk they compete for the
/// same head.
const AT_ONCE: usize = 2;
/// Covers waiting to load. A fast scroll passes hundreds of cards; the oldest
/// requests are dropped, and a card still on screen simply asks again.
const WAITING: usize = 48;
/// Sizes are rounded up to this, so that a window dragged wider does not load
/// every cover again at each step.
const STEP: u32 = 100;

/// A cover at a size, in device pixels.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    comic: String,
    width: u32,
}

enum State {
    Waiting,
    Loading,
    /// The comic has no picture, or it cannot be read.
    Missing,
    Ready(Arc<RenderImage>, usize),
}

struct Entry {
    state: State,
    /// When it was last asked for, on the counter below.
    asked: u64,
}

pub struct Covers {
    core: Arc<ComicRdCore>,
    slots: Slots,
    entries: HashMap<Key, Entry>,
    /// Most recent last: that is the one loaded next.
    waiting: Vec<Key>,
    held: usize,
    budget: usize,
    clock: u64,
    /// Pictures to take out of GPU memory on the next frame.
    dropped: Vec<Arc<RenderImage>>,
    _events: Subscription,
}

impl Covers {
    pub fn new(core: Arc<ComicRdCore>, events: &EventBus, cx: &mut App) -> Entity<Self> {
        let events = events.clone();
        cx.new(|cx| Self {
            core,
            slots: Slots::new(AT_ONCE),
            entries: HashMap::new(),
            waiting: Vec::new(),
            held: 0,
            budget: BUDGET,
            clock: 0,
            dropped: Vec::new(),
            _events: events.subscribe(cx, Self::on_event),
        })
    }

    /// The cover of `comic` for a card `width` device pixels wide. Asking is
    /// what loads it: call this while drawing, and draw a placeholder for
    /// `None`. The view draws again when it arrives.
    pub fn get(
        &mut self,
        comic: &str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        self.clock += 1;
        let key = Key {
            comic: comic.to_string(),
            width: (width.max(1.) as u32).div_ceil(STEP) * STEP,
        };
        let entry = self.entries.entry(key.clone()).or_insert(Entry {
            state: State::Waiting,
            asked: 0,
        });
        entry.asked = self.clock;
        match &entry.state {
            State::Ready(image, _) => Some(Arc::clone(image)),
            State::Loading | State::Missing => None,
            State::Waiting => {
                self.waiting.retain(|other| *other != key);
                self.waiting.push(key);
                self.forget_oldest_waiting();
                self.load_next(cx);
                None
            }
        }
    }

    /// Frees covers that were dropped since the last frame. For the view that
    /// owns the window's content.
    pub fn free_dropped(&mut self, window: &mut Window) {
        for image in self.dropped.drain(..) {
            window.drop_image(image).ok();
        }
    }

    fn forget_oldest_waiting(&mut self) {
        let extra = self.waiting.len().saturating_sub(WAITING);
        for key in self.waiting.drain(..extra) {
            self.entries.remove(&key);
        }
    }

    fn load_next(&mut self, cx: &mut Context<Self>) {
        while let Some(slot) = self.slots.take() {
            let Some(key) = self.waiting.pop() else {
                return;
            };
            if let Some(entry) = self.entries.get_mut(&key) {
                entry.state = State::Loading;
            }
            let (core, wanted) = (Arc::clone(&self.core), key.clone());
            let loading = decode(cx.background_executor(), slot, move || {
                // Covers are two units wide and three high.
                let bytes =
                    core.get_comic_thumbnail(&wanted.comic, wanted.width, wanted.width * 3 / 2)?;
                if bytes.is_empty() {
                    return Ok(None);
                }
                let picture = image::load_from_memory(&bytes)
                    .map_err(|error| error.to_string())?
                    .into_rgba8();
                Ok(Some(to_render_image(picture)))
            });
            cx.spawn(async move |this, cx| {
                let loaded = loading.await;
                this.update(cx, |this, cx| this.loaded(&key, loaded, cx))
                    .ok();
            })
            .detach();
        }
    }

    fn loaded(
        &mut self,
        key: &Key,
        loaded: Result<Option<(Arc<RenderImage>, usize)>, String>,
        cx: &mut Context<Self>,
    ) {
        // Forgotten meanwhile: the comic changed on disk.
        if let Some(entry) = self.entries.get_mut(key) {
            entry.state = match loaded {
                Ok(Some((image, bytes))) => {
                    self.held += bytes;
                    State::Ready(image, bytes)
                }
                Ok(None) => State::Missing,
                Err(error) => {
                    log::debug!("no cover for {}: {error}", key.comic);
                    State::Missing
                }
            };
            self.keep_to_budget();
            cx.notify();
        }
        self.load_next(cx);
    }

    /// Drops the covers shown longest ago until the rest fits.
    fn keep_to_budget(&mut self) {
        while self.held > self.budget {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, entry)| matches!(entry.state, State::Ready(..)))
                .min_by_key(|(_, entry)| entry.asked)
                .map(|(key, _)| key.clone());
            let Some(key) = oldest else { return };
            self.forget(&key);
        }
    }

    fn forget(&mut self, key: &Key) {
        if let Some(entry) = self.entries.remove(key)
            && let State::Ready(image, bytes) = entry.state
        {
            self.held -= bytes;
            self.dropped.push(image);
        }
        self.waiting.retain(|other| other != key);
    }

    fn on_event(&mut self, event: &AppEvent, cx: &mut Context<Self>) {
        let AppEvent::LibraryChanged { listing, comics } = event else {
            return;
        };
        let stale: Vec<Key> = self
            .entries
            .iter()
            .filter(|(key, entry)| {
                comics.contains(&key.comic)
                    // A comic without a cover may have got one.
                    || (*listing && matches!(entry.state, State::Missing))
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in &stale {
            self.forget(key);
        }
        if !stale.is_empty() {
            cx.notify();
        }
    }
}

/// GPUI takes its pictures as BGRA.
fn to_render_image(mut picture: image::RgbaImage) -> (Arc<RenderImage>, usize) {
    for pixel in picture.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let bytes = picture.as_raw().len();
    (Arc::new(RenderImage::new(vec![Frame::new(picture)])), bytes)
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::tests::support::Library;

    fn covers(library: &Library, budget: usize, cx: &mut TestAppContext) -> Entity<Covers> {
        let core = library.core();
        cx.update(|cx| {
            let events = EventBus::new(cx);
            let covers = Covers::new(core, &events, cx);
            covers.update(cx, |covers, _| covers.budget = budget);
            covers
        })
    }

    fn shelf(count: usize) -> (Library, Vec<String>) {
        let library = Library::new();
        let comics = (0..count)
            .map(|at| library.comic_of(&format!("Comic {at:03}"), &[("Chapter 1", 1)], (40, 60)))
            .collect();
        (library, comics)
    }

    #[gpui_kit::test]
    fn a_cover_arrives_after_it_was_asked_for(cx: &mut TestAppContext) {
        let (library, comics) = shelf(1);
        let covers = covers(&library, BUDGET, cx);
        let ask = |cx: &mut TestAppContext| {
            covers.update(cx, |covers, cx| covers.get(&comics[0], 180., cx).is_some())
        };
        assert!(!ask(cx));
        cx.run_until_parked();
        assert!(ask(cx));
    }

    #[gpui_kit::test]
    fn the_budget_holds_and_what_was_shown_last_stays(cx: &mut TestAppContext) {
        let (library, comics) = shelf(12);
        // One of these covers is 40 x 60 pixels, 9,600 bytes.
        let covers = covers(&library, 30_000, cx);
        for comic in &comics {
            covers.update(cx, |covers, cx| covers.get(comic, 40., cx));
            cx.run_until_parked();
            covers.read_with(cx, |covers, _| assert!(covers.held <= covers.budget));
        }
        covers.update(cx, |covers, cx| {
            assert!(covers.get(&comics[11], 40., cx).is_some());
            assert!(covers.get(&comics[0], 40., cx).is_none());
            assert!(!covers.dropped.is_empty());
        });
    }

    #[gpui_kit::test]
    fn a_fast_scroll_does_not_pile_up_work(cx: &mut TestAppContext) {
        let (library, comics) = shelf(120);
        let covers = covers(&library, BUDGET, cx);
        covers.update(cx, |covers, cx| {
            for comic in &comics {
                assert!(covers.get(comic, 40., cx).is_none());
            }
            assert!(covers.waiting.len() <= WAITING);
        });
        cx.run_until_parked();
        covers.update(cx, |covers, cx| {
            // The last ones asked for are the ones on screen now.
            assert!(covers.get(&comics[119], 40., cx).is_some());
            assert!(covers.get(&comics[10], 40., cx).is_none());
        });
    }
}
