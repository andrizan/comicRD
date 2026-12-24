//! Pages as pictures: decoded in the decode lane, ready to paint.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use comicrd_core::{ComicRdCore, PagePixelsRequest, TilePixels};
use futures::channel::mpsc;
use gpui_kit::{App, BackgroundExecutor, RenderImage};
use image::{Frame, RgbaImage};

use super::{
    ServicesExt as _,
    animation::decode_gif,
    lanes::{Reply, Slot, Slots, decode, decode_slots},
};

/// One page to decode, at its size on screen in device pixels.
#[derive(Clone, Debug)]
pub struct PageRequest {
    pub chapter: i64,
    pub page: usize,
    pub width: u32,
    pub height: u32,
    /// Heights of the tiles, top to bottom; they add up to `height`.
    pub tile_heights: Vec<u32>,
    /// Keep the picture's own shape inside `width` x `height`.
    pub contain: bool,
    /// A GIF, to be shown moving.
    pub animated: bool,
}

/// A piece of a page. It may have fewer pixels than were asked for: a small
/// page is not scaled up here, the GPU does that.
#[derive(Clone)]
pub struct DecodedTile {
    pub image: Arc<RenderImage>,
    /// For a picture that keeps its own shape: the size to show it at.
    pub fitted: Option<(u32, u32)>,
}

/// A page being decoded.
pub struct Decoding {
    /// Its tiles, top to bottom, as they get done. Ends when the decode does.
    pub tiles: mpsc::UnboundedReceiver<DecodedTile>,
    /// How it ended; `false` when it was cancelled.
    pub done: Reply<bool>,
}

/// Tells a decode that is running, or waiting to run, to stop.
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// All pictures of a GIF page, as one tile. `None` when cancelled.
fn decode_animated(
    core: &ComicRdCore,
    request: &PageRequest,
    cancel: &AtomicBool,
) -> Result<Option<DecodedTile>, String> {
    let file = core.read_page(request.chapter, request.page)?;
    let animation = decode_gif(&file, (request.width, request.height), cancel)?;
    Ok(animation.map(|animation| DecodedTile {
        image: Arc::new(RenderImage::new(animation.frames)),
        fitted: Some(animation.shown),
    }))
}

/// A tile as GPUI takes it. Its pictures are BGRA, which is what the core
/// hands out; the type's name does not matter to it.
fn decoded(tile: TilePixels, contain: bool) -> Option<DecodedTile> {
    let fitted = contain.then_some((tile.width, tile.height));
    let buffer = RgbaImage::from_raw(tile.width, tile.height, tile.bgra)?;
    Some(DecodedTile {
        image: Arc::new(RenderImage::new(vec![Frame::new(buffer)])),
        fitted,
    })
}

/// Decodes pages, at most a few at a time.
#[derive(Clone)]
pub struct PageDecoder {
    core: Arc<ComicRdCore>,
    slots: Slots,
    executor: BackgroundExecutor,
}

impl PageDecoder {
    pub fn new(cx: &App) -> Self {
        Self {
            core: Arc::clone(cx.services().backend.core()),
            slots: Slots::new(decode_slots()),
            executor: cx.background_executor().clone(),
        }
    }

    /// A place to decode in, if one is free. Take it first and choose the page
    /// then: what is most urgent changes while a decode waits its turn.
    pub fn slot(&self) -> Option<Slot> {
        self.slots.take()
    }

    /// Decodes a page until it is done or `cancel` is set.
    pub fn decode(&self, slot: Slot, request: PageRequest, cancel: Cancel) -> Decoding {
        let core = Arc::clone(&self.core);
        let (ready, tiles) = mpsc::unbounded();
        // The reader may have closed meanwhile; then nobody takes the tiles.
        let send = move |tile| {
            let _ = ready.unbounded_send(tile);
        };
        let done = decode(&self.executor, slot, move || {
            if request.animated {
                let page = decode_animated(&core, &request, &cancel.0)?;
                return Ok(page.map(send).is_some());
            }
            let contain = request.contain;
            let mut broken = false;
            let size = core.render_page_pixels(
                PagePixelsRequest {
                    chapter_id: request.chapter,
                    page_index: request.page,
                    width: request.width,
                    height: request.height,
                    tile_heights: request.tile_heights,
                    contain,
                },
                &cancel.0,
                &mut |tile| match decoded(tile, contain) {
                    Some(tile) => send(tile),
                    None => broken = true,
                },
            )?;
            if broken {
                return Err("a tile has the wrong size".to_string());
            }
            Ok(size.is_some())
        });
        Decoding { tiles, done }
    }

    /// Lets go of what the core keeps open for a chapter: its archive, or the
    /// files extracted from it.
    pub fn release_chapter(&self, chapter: i64) {
        let core = Arc::clone(&self.core);
        self.executor
            .spawn(async move { core.release_chapter(chapter) })
            .detach();
    }
}
