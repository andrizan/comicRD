//! The reader: one virtual list over the whole strip of chained chapters.

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use comicrd_core::{ComicRdCore, RenderPageTilePayload, SaveProgressPayload};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _, VirtualListScrollHandle,
    button::{Button, ButtonVariants as _},
    scroll::{Scrollbar, ScrollbarHandle},
    v_virtual_list,
};
use gpui_kit::{prelude::*, *};

use crate::strip::{Chapter, Item, Layout, View, tiles_of};

/// Tiles kept decoded on each side of the ones on screen.
const KEEP_AROUND: usize = 2;
/// A neighbour chapter is chained in this many screens before its edge.
const PRELOAD_VIEWPORTS: f32 = 3.;
const ZOOM_RANGE: (f32, f32) = (0.2, 1.5);
const SAVE_DELAY: Duration = Duration::from_millis(500);
const SCROLL_TIME: Duration = Duration::from_millis(180);
const BAR_HEIGHT: f32 = 44.;

pub enum ReaderEvent {
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct TileKey {
    chapter: i64,
    page: usize,
    index: usize,
}

/// A tile inside the kept window. Dropping it cancels a decode that has not
/// started yet.
#[derive(Default)]
struct TileSlot {
    image: Option<Arc<RenderImage>>,
    /// Device pixels the image was (or is being) decoded for.
    size: (u32, u32),
    task: Option<Task<()>>,
    error: Option<SharedString>,
}

/// Which end of the strip a chapter is chained to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Top,
    Bottom,
}

struct ScrollAnimation {
    from: f32,
    to: f32,
    started: Instant,
}

/// What the benchmark reads after every frame.
#[derive(Clone, Copy, Debug, Default)]
#[cfg_attr(not(feature = "bench"), allow(dead_code))]
pub struct Probe {
    /// Position of the viewport's top in the strip.
    pub top: f32,
    /// Height of the strip.
    pub strip: f32,
    pub viewport: f32,
    /// Part of the viewport showing a decoded picture, in logical pixels.
    pub covered: f32,
    pub renders: u64,
    pub chapters: usize,
    pub tiles: usize,
}

pub struct Reader {
    core: Arc<ComicRdCore>,
    focus: FocusHandle,
    scroll: VirtualListScrollHandle,
    chapters: Vec<Chapter>,
    layout: Rc<Layout>,
    sizes: Rc<Vec<Size<Pixels>>>,
    view: Option<View>,
    /// Chapters were appended since the last layout.
    stale: bool,
    zoom: f32,
    tiles: HashMap<TileKey, TileSlot>,
    /// Images to take out of GPU memory on the next frame.
    dropped: Vec<Arc<RenderImage>>,
    active: usize,
    page: usize,
    /// Span of the active chapter, for the scrollbar.
    span: Rc<Cell<(f32, f32)>>,
    /// Page to show once the first layout exists.
    start_page: Option<usize>,
    loading: [Option<Task<()>>; 2],
    /// Chapters that failed to load or have no pages; not tried again.
    failed: HashSet<i64>,
    error: Option<SharedString>,
    save: Option<Task<()>>,
    saved: Option<(i64, usize)>,
    animation: Option<ScrollAnimation>,
    pub probe: Probe,
}

impl EventEmitter<ReaderEvent> for Reader {}

impl Focusable for Reader {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Reads one chapter's page list. Blocking; runs on a background thread.
fn load_chapter(core: &ComicRdCore, id: i64) -> Result<Chapter, String> {
    let context = core
        .get_chapter_context(id)?
        .ok_or_else(|| "chapter not found".to_string())?;
    let pages = core.get_chapter_pages(id)?;
    Ok(Chapter {
        id,
        title: context.title,
        comic_title: context.comic_title,
        position: context.chapter_position,
        total: context.chapter_total,
        prev: context.prev_chapter_id,
        next: context.next_chapter_id,
        tiles: tiles_of(&pages),
        pages,
    })
}

fn save_progress(core: &ComicRdCore, id: i64, page: usize, pages: usize) {
    let saved = core.save_progress(SaveProgressPayload {
        chapter_id: id,
        last_page: page as i64,
        total_pages: pages as i64,
        is_read: page + 1 >= pages,
    });
    if let Err(error) = saved {
        log::warn!("saving progress: {error}");
    }
}

impl Reader {
    pub fn new(core: Arc<ComicRdCore>, chapter: i64, zoom: f32, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            core,
            focus: cx.focus_handle(),
            scroll: VirtualListScrollHandle::new(),
            chapters: Vec::new(),
            layout: Rc::default(),
            sizes: Rc::default(),
            view: None,
            stale: false,
            zoom,
            tiles: HashMap::new(),
            dropped: Vec::new(),
            active: 0,
            page: 0,
            span: Rc::default(),
            start_page: None,
            loading: [None, None],
            failed: HashSet::new(),
            error: None,
            save: None,
            saved: None,
            animation: None,
            probe: Probe::default(),
        };
        // Also covers the window being closed while reading.
        cx.on_release(|this, _| this.save_blocking()).detach();
        this.open(chapter, None, cx);
        this
    }

    /// Starts a new strip at `chapter`, at `page` or where it was left.
    fn open(&mut self, chapter: i64, page: Option<usize>, cx: &mut Context<Self>) {
        self.release();
        self.core.set_reader_chapters(vec![chapter]);
        let core = self.core.clone();
        let load = cx.background_executor().spawn(async move {
            let loaded = load_chapter(&core, chapter)?;
            let left_at = match core.get_progress(chapter)? {
                Some(progress) if !progress.is_read => progress.last_page.max(0) as usize,
                _ => 0,
            };
            Ok::<_, String>((loaded, left_at))
        });
        self.loading[End::Bottom as usize] = Some(cx.spawn(async move |this, cx| {
            let result = load.await;
            this.update(cx, |this, cx| {
                this.loading[End::Bottom as usize] = None;
                match result {
                    Ok((chapter, _)) if chapter.tiles.is_empty() => {
                        this.error = Some("This chapter has no pages".into());
                    }
                    Ok((chapter, left_at)) => {
                        let last = chapter.pages.len() - 1;
                        this.start_page = Some(page.unwrap_or(left_at).min(last));
                        this.chapters.push(chapter);
                        this.strip_changed();
                    }
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Lets go of the strip: queued decodes, pictures and page sources.
    fn release(&mut self) {
        self.core.set_reader_chapters(Vec::new());
        for slot in std::mem::take(&mut self.tiles).into_values() {
            self.dropped.extend(slot.image);
        }
        for chapter in std::mem::take(&mut self.chapters) {
            self.core.evict_chapter_pages(chapter.id, Vec::new());
        }
        self.loading = [None, None];
        self.failed.clear();
        self.error = None;
        self.layout = Rc::default();
        self.sizes = Rc::default();
        self.view = None;
        self.stale = false;
        self.animation = None;
        self.active = 0;
        self.page = 0;
        self.saved = None;
    }

    /// Saves where the reader is and lets go of everything.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Written before the chapter list behind the reader is read again.
        self.save_blocking();
        self.release();
        self.drop_images(window);
        cx.emit(ReaderEvent::Close);
    }

    fn drop_images(&mut self, window: &mut Window) {
        for image in self.dropped.drain(..) {
            window.drop_image(image).ok();
        }
    }

    // --- strip ---------------------------------------------------------

    fn strip_changed(&mut self) {
        self.stale = true;
        self.core
            .set_reader_chapters(self.chapters.iter().map(|chapter| chapter.id).collect());
    }

    /// Chains the chapter before or after the strip into it.
    fn load_neighbour(&mut self, end: End, cx: &mut Context<Self>) {
        if self.loading[end as usize].is_some() {
            return;
        }
        let neighbour = match end {
            End::Top => self.chapters.first().and_then(|chapter| chapter.prev),
            End::Bottom => self.chapters.last().and_then(|chapter| chapter.next),
        };
        let Some(id) = neighbour.filter(|id| !self.failed.contains(id)) else {
            return;
        };
        let core = self.core.clone();
        let load = cx
            .background_executor()
            .spawn(async move { load_chapter(&core, id) });
        self.loading[end as usize] = Some(cx.spawn(async move |this, cx| {
            let result = load.await;
            this.update(cx, |this, cx| {
                this.loading[end as usize] = None;
                match result {
                    Ok(chapter) if !chapter.tiles.is_empty() => this.chain(chapter, end),
                    _ => {
                        this.failed.insert(id);
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn chain(&mut self, chapter: Chapter, end: End) {
        match end {
            End::Bottom => self.chapters.push(chapter),
            End::Top => {
                self.chapters.insert(0, chapter);
                self.active += 1;
                // Everything on screen moves down by the new chapter plus the
                // header the old first chapter now carries. Move the offset by
                // exactly as much, in the same frame.
                if let Some(view) = self.view {
                    let layout = Layout::new(&self.chapters, view);
                    let shift = layout.height() - self.layout.height();
                    if let Some(animation) = &mut self.animation {
                        animation.from += shift;
                        animation.to += shift;
                    }
                    self.set_top(self.top() + shift);
                    self.set_layout(layout, view);
                }
            }
        }
        self.strip_changed();
    }

    // --- layout and scrolling --------------------------------------------

    fn top(&self) -> f32 {
        -self.scroll.offset().y.as_f32()
    }

    fn set_top(&self, top: f32) {
        self.scroll.set_offset(point(px(0.), px(-top.max(0.))));
    }

    fn viewport(&self, window: &Window) -> f32 {
        let measured = self.scroll.bounds().size.height.as_f32();
        if measured > 0. {
            measured
        } else {
            window.viewport_size().height.as_f32() - self.bar_height(window)
        }
    }

    fn bar_height(&self, window: &Window) -> f32 {
        if window.is_fullscreen() {
            0.
        } else {
            BAR_HEIGHT
        }
    }

    fn set_layout(&mut self, layout: Layout, view: View) {
        self.sizes = Rc::new(
            layout
                .items
                .iter()
                .map(|item| size(px(view.width), px(item.extent())))
                .collect(),
        );
        self.layout = Rc::new(layout);
        self.view = Some(view);
        self.stale = false;
    }

    /// Lays the strip out again when the window, the zoom or the chapters
    /// changed, keeping what is under the viewport centre in place.
    fn update_layout(&mut self, window: &Window) {
        let view = View {
            width: window.viewport_size().width.as_f32(),
            zoom: self.zoom,
            scale: window.scale_factor(),
        };
        let resized = self.view != Some(view);
        if (!resized && !self.stale) || self.chapters.is_empty() {
            return;
        }
        let layout = Layout::new(&self.chapters, view);
        let half = self.viewport(window) / 2.;
        if let Some(page) = self.start_page.take() {
            let at = layout.page_item(self.active, page).unwrap_or(0);
            // The first page opens at its header-less top.
            self.set_top(layout.items[at].picture_top());
        } else if let Some(at) = self.layout.item_at(self.top() + half).filter(|_| resized) {
            let old = self.layout.items[at];
            // Chapters are only ever appended between two layouts here, so
            // the item index still names the same tile.
            let new = layout.items[at];
            let into = (self.top() + half - old.picture_top()) / old.height;
            self.set_top(new.picture_top() + into * new.height - half);
        }
        self.set_layout(layout, view);
    }

    fn step_animation(&mut self, window: &Window) {
        let Some(animation) = &self.animation else {
            return;
        };
        let part = animation.started.elapsed().as_secs_f32() / SCROLL_TIME.as_secs_f32();
        let eased = 1. - (1. - part.min(1.)).powi(3);
        self.set_top(animation.from + (animation.to - animation.from) * eased);
        if part >= 1. {
            self.animation = None;
        } else {
            window.request_animation_frame();
        }
    }

    fn scroll_to(&mut self, to: f32, window: &Window, cx: &mut Context<Self>) {
        let last = (self.layout.height() - self.viewport(window)).max(0.);
        self.animation = Some(ScrollAnimation {
            from: self.top(),
            to: to.clamp(0., last),
            started: Instant::now(),
        });
        cx.notify();
    }

    fn scroll_by(&mut self, by: f32, window: &Window, cx: &mut Context<Self>) {
        // A key held down keeps adding to the running animation's target.
        let from = self
            .animation
            .as_ref()
            .map_or(self.top(), |running| running.to);
        self.scroll_to(from + by, window, cx);
    }

    fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.zoom = ((zoom * 10.).round() / 10.).clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
        self.animation = None;
        cx.notify();
    }

    /// Goes to the chapter before or after the one being read.
    fn go_chapter(&mut self, end: End, cx: &mut Context<Self>) {
        let Some(active) = self.chapters.get(self.active) else {
            return;
        };
        let (target, chained) = match end {
            End::Top => (active.prev, self.active.checked_sub(1)),
            End::Bottom => (active.next, Some(self.active + 1)),
        };
        let Some(target) = target else { return };
        self.animation = None;
        match chained.filter(|&slot| slot < self.chapters.len()) {
            Some(slot) => {
                if let Some(first) = self.layout.page_item(slot, 0) {
                    self.set_top(self.layout.items[first].picture_top());
                }
            }
            None => {
                self.save_now(cx);
                self.open(target, None, cx);
            }
        }
        cx.notify();
    }

    // --- per frame -------------------------------------------------------

    /// Follows the scroll position: the chapter and page being read, the
    /// neighbours to chain in and the tiles to keep decoded.
    fn follow_scroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let layout = self.layout.clone();
        let height = self.viewport(window);
        let top = self.top().min(layout.height() - height).max(0.);
        let centre = top + height / 2.;
        let Some(at) = layout.item_at(centre) else {
            return;
        };

        let item = layout.items[at];
        if item.chapter != self.active {
            // Scrolled past: read to the end, even if a fast scroll skipped
            // their last page.
            for passed in self.chapters.iter().take(item.chapter).skip(self.active) {
                let pages = passed.pages.len();
                self.write_progress(passed.id, pages - 1, pages, cx);
            }
            self.active = item.chapter;
            self.page = item.tile.page;
            self.save_now(cx);
        } else if item.tile.page != self.page || self.saved.is_none() {
            self.page = item.tile.page;
            self.save_soon(cx);
        }
        self.span.set(layout.chapter_span(self.active));

        let ahead = PRELOAD_VIEWPORTS * height;
        let (last_top, strip_end) = layout.chapter_span(self.chapters.len() - 1);
        if strip_end - (top + height) < ahead || centre > (last_top + strip_end) / 2. {
            self.load_neighbour(End::Bottom, cx);
        }
        if top < ahead {
            self.load_neighbour(End::Top, cx);
        }

        let visible = layout.visible(top, top + height);
        self.keep_tiles(&layout, visible.clone(), window, cx);

        self.probe = Probe {
            top,
            strip: layout.height(),
            viewport: height,
            covered: layout.items[visible]
                .iter()
                .filter(|item| self.picture(item).is_some())
                .map(|item| item.bottom().min(top + height) - item.picture_top().max(top))
                .filter(|shown| *shown > 0.)
                .sum(),
            renders: self.probe.renders + 1,
            chapters: self.chapters.len(),
            tiles: self.tiles.len(),
        };
    }

    fn key(&self, item: &Item) -> TileKey {
        TileKey {
            chapter: self.chapters[item.chapter].id,
            page: item.tile.page,
            index: item.tile.index,
        }
    }

    fn picture(&self, item: &Item) -> Option<&Arc<RenderImage>> {
        self.tiles.get(&self.key(item))?.image.as_ref()
    }

    /// Decodes the tiles on screen and `KEEP_AROUND` on each side, and drops
    /// all others.
    fn keep_tiles(
        &mut self,
        layout: &Layout,
        visible: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first = visible.start.saturating_sub(KEEP_AROUND);
        let end = (visible.end + KEEP_AROUND).min(layout.items.len());
        let keep: HashSet<TileKey> = layout.items[first..end]
            .iter()
            .map(|item| self.key(item))
            .collect();

        let mut left: HashSet<i64> = HashSet::new();
        let dropped = &mut self.dropped;
        self.tiles.retain(|key, slot| {
            let kept = keep.contains(key);
            if !kept {
                left.insert(key.chapter);
                dropped.extend(slot.image.take());
            }
            kept
        });
        // A chapter that left the window altogether gives up its page source.
        for chapter in left {
            if !keep.iter().any(|key| key.chapter == chapter) {
                self.core.evict_chapter_pages(chapter, Vec::new());
            }
        }

        // On screen first, then what comes next, then what was just read.
        let order = visible
            .clone()
            .chain(visible.end..end)
            .chain((first..visible.start).rev());
        let scale = window.scale_factor();
        for at in order {
            let item = layout.items[at];
            let wanted = (
                (item.width * scale).round() as u32,
                (item.height * scale).round() as u32,
            );
            let key = self.key(&item);
            if self.tiles.get(&key).is_none_or(|slot| slot.size != wanted) {
                self.decode(key, wanted, cx);
            }
        }
    }

    fn decode(&mut self, key: TileKey, wanted: (u32, u32), cx: &mut Context<Self>) {
        let core = self.core.clone();
        let decode = cx.background_executor().spawn(async move {
            let pixels = core.render_page_tile_pixels(
                RenderPageTilePayload {
                    chapter_id: key.chapter,
                    page_index: key.page,
                    tile_index: key.index,
                },
                wanted.0,
                wanted.1,
            )?;
            let buffer = image::RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra)
                .ok_or_else(|| "wrong tile size".to_string())?;
            Ok::<_, String>(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
        });
        let task = cx.spawn(async move |this, cx| {
            let result = decode.await;
            this.update(cx, |this, cx| {
                let Some(slot) = this.tiles.get_mut(&key) else {
                    return;
                };
                slot.task = None;
                match result {
                    // The picture for the old zoom stays up until now.
                    Ok(image) => this.dropped.extend(slot.image.replace(image)),
                    Err(error) => slot.error = Some(error.into()),
                }
                cx.notify();
            })
            .ok();
        });
        let slot = self.tiles.entry(key).or_default();
        slot.size = wanted;
        slot.error = None;
        slot.task = Some(task);
    }

    // --- progress --------------------------------------------------------

    fn write_progress(&self, id: i64, page: usize, pages: usize, cx: &Context<Self>) {
        let core = self.core.clone();
        cx.background_executor()
            .spawn(async move { save_progress(&core, id, page, pages) })
            .detach();
    }

    /// One small database write, for when nothing may run afterwards.
    fn save_blocking(&mut self) {
        self.save = None;
        if let Some(chapter) = self.chapters.get(self.active)
            && self.saved != Some((chapter.id, self.page))
        {
            self.saved = Some((chapter.id, self.page));
            save_progress(&self.core, chapter.id, self.page, chapter.pages.len());
        }
    }

    fn save_now(&mut self, cx: &mut Context<Self>) {
        self.save = None;
        let Some(chapter) = self.chapters.get(self.active) else {
            return;
        };
        if self.saved != Some((chapter.id, self.page)) {
            self.saved = Some((chapter.id, self.page));
            self.write_progress(chapter.id, self.page, chapter.pages.len(), cx);
        }
    }

    fn save_soon(&mut self, cx: &mut Context<Self>) {
        self.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            this.update(cx, |this, cx| this.save_now(cx)).ok();
        }));
    }

    // --- input -----------------------------------------------------------

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let screen = self.viewport(window) * 0.9;
        let shift = event.keystroke.modifiers.shift;
        let (start, end) = self.span.get();
        match event.keystroke.key.as_str() {
            "escape" if window.is_fullscreen() => window.toggle_fullscreen(),
            "escape" => self.close(window, cx),
            "f11" | "f" => window.toggle_fullscreen(),
            "space" if shift => self.scroll_by(-screen, window, cx),
            "space" | "pagedown" => self.scroll_by(screen, window, cx),
            "pageup" => self.scroll_by(-screen, window, cx),
            "down" => self.scroll_by(120., window, cx),
            "up" => self.scroll_by(-120., window, cx),
            "home" => self.scroll_to(start, window, cx),
            "end" => self.scroll_to(end - self.viewport(window), window, cx),
            "left" => self.go_chapter(End::Top, cx),
            "right" => self.go_chapter(End::Bottom, cx),
            "=" | "+" => self.set_zoom(self.zoom + 0.1, cx),
            "-" => self.set_zoom(self.zoom - 0.1, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    // --- drawing ---------------------------------------------------------

    fn draw_item(&self, index: usize, cx: &App) -> Div {
        let item = self.layout.items[index];
        let theme = cx.theme();
        let slot = self.tiles.get(&self.key(&item));
        let picture = match slot.and_then(|slot| slot.image.clone()) {
            Some(image) => img(image)
                .w(px(item.width))
                .h(px(item.height))
                .object_fit(ObjectFit::Fill)
                .into_any_element(),
            None => div()
                .w(px(item.width))
                .h(px(item.height))
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.muted)
                .text_color(theme.muted_foreground)
                .child(match slot.and_then(|slot| slot.error.clone()) {
                    Some(error) => error,
                    None => format!("{}", item.tile.page + 1).into(),
                })
                .into_any_element(),
        };
        div()
            .w_full()
            .h(px(item.extent()))
            .flex()
            .flex_col()
            .items_center()
            .when(item.header > 0., |this| {
                this.child(self.draw_header(item.chapter, item.header, cx))
            })
            .child(picture)
    }

    fn draw_header(&self, slot: usize, height: f32, cx: &App) -> Div {
        let theme = cx.theme();
        let (finished, next) = (&self.chapters[slot - 1], &self.chapters[slot]);
        div()
            .h(px(height))
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(format!("Finished: {}", finished.title)),
            )
            .child(div().text_lg().child(next.title.clone()))
    }

    fn draw_bar(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let active = self.chapters.get(self.active);
        let title = active.map_or(String::new(), |chapter| {
            format!("{} — {}", chapter.comic_title, chapter.title)
        });
        let place = active.map_or(String::new(), |chapter| {
            format!(
                "Page {}/{}  ·  Chapter {}/{}",
                self.page + 1,
                chapter.pages.len(),
                chapter.position,
                chapter.total
            )
        });
        let (prev, next) = active.map_or((None, None), |chapter| (chapter.prev, chapter.next));
        div()
            .h(px(BAR_HEIGHT))
            .flex_none()
            .w_full()
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .bg(theme.background)
            .border_b_1()
            .border_color(theme.border)
            .child(
                Button::new("back")
                    .ghost()
                    .small()
                    .icon(IconName::ArrowLeft)
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
            .child(div().flex_1().min_w_0().truncate().child(title))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(place),
            )
            .child(
                Button::new("prev")
                    .ghost()
                    .small()
                    .icon(IconName::ChevronLeft)
                    .disabled(prev.is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.go_chapter(End::Top, cx))),
            )
            .child(
                Button::new("next")
                    .ghost()
                    .small()
                    .icon(IconName::ChevronRight)
                    .disabled(next.is_none())
                    .on_click(cx.listener(|this, _, _, cx| this.go_chapter(End::Bottom, cx))),
            )
            .child(
                Button::new("zoom-out")
                    .ghost()
                    .small()
                    .icon(IconName::Minus)
                    .on_click(cx.listener(|this, _, _, cx| this.set_zoom(this.zoom - 0.1, cx))),
            )
            .child(div().text_sm().child(format!("{:.0}%", self.zoom * 100.)))
            .child(
                Button::new("zoom-in")
                    .ghost()
                    .small()
                    .icon(IconName::Plus)
                    .on_click(cx.listener(|this, _, _, cx| this.set_zoom(this.zoom + 0.1, cx))),
            )
    }
}

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_layout(window);
        self.step_animation(window);
        self.follow_scroll(window, cx);
        self.drop_images(window);

        let body = if self.chapters.is_empty() {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(self.error.clone().unwrap_or_else(|| "Opening…".into()))
                .into_any_element()
        } else {
            let bar = ChapterScroll {
                list: self.scroll.clone(),
                span: self.span.clone(),
            };
            div()
                .size_full()
                .relative()
                .child(
                    v_virtual_list(
                        cx.entity(),
                        "strip",
                        self.sizes.clone(),
                        |this, range, _, cx| range.map(|at| this.draw_item(at, cx)).collect(),
                    )
                    .track_scroll(&self.scroll),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(Scrollbar::vertical(&bar).id("chapter-scrollbar")),
                )
                .into_any_element()
        };

        div()
            .id("reader")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            // The wheel takes over from a running keyboard scroll.
            .on_scroll(cx.listener(|this, _, _, _| this.animation = None))
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .when(!window.is_fullscreen(), |this| {
                this.child(self.draw_bar(cx))
            })
            .child(div().flex_1().min_h_0().w_full().child(body))
    }
}

/// The scrollbar's view of the strip: only the chapter being read.
#[derive(Clone)]
struct ChapterScroll {
    list: VirtualListScrollHandle,
    span: Rc<Cell<(f32, f32)>>,
}

impl ScrollbarHandle for ChapterScroll {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.list.bounds()
    }

    fn offset(&self) -> Point<Pixels> {
        let (start, end) = self.span.get();
        let last = (end - start - self.list.bounds().size.height.as_f32()).max(0.);
        let into = (-self.list.offset().y.as_f32() - start).clamp(0., last);
        point(px(0.), px(-into))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let (start, _) = self.span.get();
        self.list.set_offset(point(px(0.), offset.y - px(start)));
    }

    fn content_size(&self) -> Size<Pixels> {
        let (start, end) = self.span.get();
        let view = self.list.bounds().size;
        size(view.width, px(end - start).max(view.height))
    }
}
