//! Pages as pictures: decoded in the decode lane, ready to paint.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use comicrd_core::{ComicRdCore, PagePixelsRequest};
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

/// A decoded page. Its pictures may have fewer pixels than were asked for: a
/// small page is not scaled up here, the GPU does that.
pub struct DecodedPage {
    pub tiles: Vec<Arc<RenderImage>>,
    /// For a picture that keeps its own shape: the size to show it at.
    pub fitted: Option<(u32, u32)>,
}

/// Tells a decode that is running, or waiting to run, to stop.
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// All pictures of a GIF page, as one tile.
fn decode_animated(
    core: &ComicRdCore,
    request: &PageRequest,
    cancel: &AtomicBool,
) -> Result<Option<DecodedPage>, String> {
    let file = core.read_page(request.chapter, request.page)?;
    let animation = decode_gif(&file, (request.width, request.height), cancel)?;
    Ok(animation.map(|animation| DecodedPage {
        tiles: vec![Arc::new(RenderImage::new(animation.frames))],
        fitted: Some(animation.shown),
    }))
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

    /// Decodes a page. `None` when `cancel` was set before it was done.
    pub fn decode(
        &self,
        slot: Slot,
        request: PageRequest,
        cancel: Cancel,
    ) -> Reply<Option<DecodedPage>> {
        let core = Arc::clone(&self.core);
        decode(&self.executor, slot, move || {
            if request.animated {
                return decode_animated(&core, &request, &cancel.0);
            }
            let contain = request.contain;
            let pixels = core.render_page_pixels(
                PagePixelsRequest {
                    chapter_id: request.chapter,
                    page_index: request.page,
                    width: request.width,
                    height: request.height,
                    tile_heights: request.tile_heights,
                    contain: request.contain,
                },
                &cancel.0,
            )?;
            let Some(pixels) = pixels else {
                return Ok(None);
            };
            let tiles = pixels
                .tiles
                .into_iter()
                .map(|tile| {
                    // GPUI takes its pictures as BGRA, which is what the core
                    // hands out; the type's name does not matter to it.
                    RgbaImage::from_raw(tile.width, tile.height, tile.bgra)
                        .map(|buffer| Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
                        .ok_or_else(|| "a tile has the wrong size".to_string())
                })
                .collect::<Result<_, _>>()?;
            Ok(Some(DecodedPage {
                tiles,
                fitted: contain.then_some((pixels.width, pixels.height)),
            }))
        })
    }

    /// Lets go of what the core keeps open for a chapter: its archive, or the
    /// files extracted from it.
    pub fn release_chapter(&self, chapter: i64) {
        let core = Arc::clone(&self.core);
        self.executor
            .spawn(async move { core.evict_chapter_pages(chapter, Vec::new()) })
            .detach();
    }
}
