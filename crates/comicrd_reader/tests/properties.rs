//! What must hold for any strip, any view and any way of scrolling through
//! it. Every case comes from a seeded generator, so a failure names the seed
//! to run again.

mod support;

use std::collections::BTreeMap;

use comicrd_reader::layout::{ChapterLayout, PlacedTile};
use comicrd_reader::sizing::{display_width, page_size};
use comicrd_reader::tiles::{MIN_TAIL_ROWS, TILE_ROWS};
use comicrd_reader::{
    ChapterId, ChapterMeta, Input, Item, ItemKind, PageKey, PageMeta, StripLayout, Target, ViewSpec,
};
use support::{Reader, Rng, VIEW};

const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

fn random_page(rng: &mut Rng) -> PageMeta {
    match rng.below(100) {
        0..70 => PageMeta::sized(rng.between(600, 1600) as u32, rng.between(800, 4000) as u32),
        70..80 => PageMeta::sized(
            rng.between(1600, 3000) as u32,
            rng.between(900, 1400) as u32,
        ),
        80..88 => PageMeta::sized(
            rng.between(700, 900) as u32,
            rng.between(5000, 20_000) as u32,
        ),
        88..94 => PageMeta::unknown(),
        _ => PageMeta {
            animated: true,
            ..PageMeta::sized(rng.between(300, 900) as u32, rng.between(300, 1200) as u32)
        },
    }
}

fn random_pages(rng: &mut Rng, most: i64) -> Vec<PageMeta> {
    (0..rng.between(1, most))
        .map(|_| random_page(rng))
        .collect()
}

fn random_view(rng: &mut Rng) -> ViewSpec {
    let padded = rng.chance(60);
    ViewSpec {
        width: rng.between(700, 3840) as u32,
        height: rng.between(500, 2160) as u32,
        scale: rng.pick(&SCALES),
        zoom: rng.between(2, 15) as f32 / 10.0,
        page_gap: rng.pick(&[0.0, 10.0, 20.0, 80.0]),
        force_portrait: rng.chance(10),
        pad_top: if padded { 78.0 } else { 0.0 },
        pad_bottom: if padded { 90.0 } else { 0.0 },
    }
}

/// Everything the layout knows, worked out the slow and obvious way.
struct Naive {
    items: Vec<Item>,
    /// (slot, page, picture top, picture bottom), top to bottom.
    pictures: Vec<(usize, usize, i64, i64)>,
    tiles: Vec<PlacedTile>,
    total: i64,
}

fn naive(view: &ViewSpec, chapters: &[(ChapterId, Vec<PageMeta>)]) -> Naive {
    let mut items = Vec::new();
    let mut pictures = Vec::new();
    let mut tiles = Vec::new();
    let mut y = 0_i64;
    let pad_top = view.device(view.pad_top);
    if pad_top > 0 {
        items.push(Item {
            kind: ItemKind::Pad,
            top: 0,
            extent: pad_top,
        });
        y += i64::from(pad_top);
    }
    let gap = view.device(view.page_gap);
    for (slot, (id, pages)) in chapters.iter().enumerate() {
        if slot > 0 {
            let extent = view.device(168.0);
            items.push(Item {
                kind: ItemKind::Break {
                    finished: chapters[slot - 1].0,
                    next: *id,
                },
                top: y,
                extent,
            });
            y += i64::from(extent);
        }
        for (page, meta) in pages.iter().enumerate() {
            let previous = page.checked_sub(1).map(|before| &pages[before]);
            let (_, height) = page_size(meta, previous, view);
            let extent = if page + 1 == pages.len() {
                height
            } else {
                height + gap
            };
            let key = PageKey {
                chapter: *id,
                page: page as u32,
            };
            items.push(Item {
                kind: ItemKind::Page(key),
                top: y,
                extent,
            });
            pictures.push((slot, page, y, y + i64::from(height)));
            let mut row = 0;
            let mut index = 0;
            while row < height {
                let left = height - row;
                let rows = if meta.is_single() || left < TILE_ROWS + MIN_TAIL_ROWS {
                    left
                } else {
                    TILE_ROWS
                };
                tiles.push(PlacedTile {
                    key: key.tile(index),
                    top: y + i64::from(row),
                    rows,
                });
                row += rows;
                index += 1;
            }
            y += i64::from(extent);
        }
    }
    let pad_bottom = view.device(view.pad_bottom);
    if pad_bottom > 0 {
        items.push(Item {
            kind: ItemKind::Pad,
            top: y,
            extent: pad_bottom,
        });
        y += i64::from(pad_bottom);
    }
    Naive {
        items,
        pictures,
        tiles,
        total: y,
    }
}

fn random_chapters(rng: &mut Rng) -> Vec<(ChapterId, Vec<PageMeta>)> {
    (0..rng.between(1, 4))
        .map(|slot| (10 + slot, random_pages(rng, 25)))
        .collect()
}

fn layout_of(view: &ViewSpec, chapters: &[(ChapterId, Vec<PageMeta>)]) -> StripLayout {
    StripLayout::new(
        view,
        chapters.iter().map(|(id, pages)| (*id, pages.as_slice())),
    )
}

/// Rows worth probing: every edge of every item and picture, a row either
/// side, and some at random.
fn probes(rng: &mut Rng, model: &Naive) -> Vec<i64> {
    let mut rows = vec![-500, -1, 0, model.total - 1, model.total, model.total + 500];
    for item in &model.items {
        rows.extend([item.top - 1, item.top, item.top + 1]);
    }
    for &(_, _, top, bottom) in &model.pictures {
        rows.extend([top - 1, top, bottom - 1, bottom, bottom + 1]);
    }
    rows.extend((0..40).map(|_| rng.between(-200, model.total + 200)));
    rows
}

#[test]
fn lookups_agree_with_a_plain_scan() {
    for seed in 0..120 {
        let mut rng = Rng::new(seed);
        let view = random_view(&mut rng);
        let chapters = random_chapters(&mut rng);
        let layout = layout_of(&view, &chapters);
        let model = naive(&view, &chapters);

        // The items, their tops and their heights.
        assert_eq!(layout.item_count(), model.items.len(), "seed {seed}");
        let items: Vec<Item> = (0..layout.item_count())
            .filter_map(|i| layout.item(i))
            .collect();
        assert_eq!(items, model.items, "seed {seed}");
        assert_eq!(layout.item(model.items.len()), None);
        assert_eq!(layout.total(), model.total, "seed {seed}");
        let extents: Vec<u32> = layout.extents().collect();
        assert_eq!(
            extents,
            model
                .items
                .iter()
                .map(|item| item.extent)
                .collect::<Vec<_>>()
        );
        // Heights add up: every item starts where the one before it ends.
        let mut next = 0;
        for item in &items {
            assert_eq!(item.top, next, "seed {seed}");
            next += i64::from(item.extent);
        }
        assert_eq!(next, layout.total());

        for (slot, (_, pages)) in chapters.iter().enumerate() {
            for page in 0..pages.len() {
                let index = layout.page_item(slot, page).expect("page item");
                assert_eq!(items[index].top, layout.image_top(slot, page));
            }
        }

        for row in probes(&mut rng, &model) {
            // The page being read: the first picture ending at or below the row.
            let expected = model
                .pictures
                .iter()
                .find(|&&(_, _, _, bottom)| bottom >= row)
                .or(model.pictures.last())
                .map(|&(slot, page, ..)| (slot, page));
            assert_eq!(layout.page_at(row), expected, "seed {seed}, row {row}");

            // The list item holding the row.
            let clamped = row.clamp(0, model.total - 1);
            let expected = model.items.iter().position(|item| {
                item.top <= clamped && clamped < item.top + i64::from(item.extent)
            });
            assert_eq!(layout.item_at(row), expected, "seed {seed}, row {row}");

            // The picture at the row, when there is one.
            let expected = model
                .pictures
                .iter()
                .find(|&&(_, _, top, bottom)| top <= row && row < bottom)
                .map(|&(_, _, top, bottom)| (top, bottom));
            assert_eq!(
                layout.image_span_at(row),
                expected,
                "seed {seed}, row {row}"
            );
        }

        for _ in 0..30 {
            let from = rng.between(-300, model.total + 300);
            let to = from + rng.between(0, 6000);
            let expected: Vec<usize> = (0..model.items.len())
                .filter(|&index| {
                    let item = model.items[index];
                    from < to && item.top < to && item.top + i64::from(item.extent) > from
                })
                .collect();
            let found: Vec<usize> = layout.items_in(from, to).collect();
            assert_eq!(found, expected, "seed {seed}, rows {from}..{to}");

            let expected: Vec<PlacedTile> = model
                .tiles
                .iter()
                .copied()
                .filter(|tile| from < to && tile.top < to && tile.top + i64::from(tile.rows) > from)
                .collect();
            let mut found = Vec::new();
            layout.for_each_tile_in(from, to, |tile| found.push(tile));
            assert_eq!(found, expected, "seed {seed}, rows {from}..{to}");
        }
        for tile in &model.tiles {
            assert_eq!(layout.place(tile.key), Some(*tile), "seed {seed}");
        }
    }
}

#[test]
fn every_size_is_a_whole_device_pixel_at_every_scale() {
    for seed in 0..200 {
        let mut rng = Rng::new(1000 + seed);
        let pages = random_pages(&mut rng, 12);
        for scale in SCALES {
            let view = ViewSpec {
                scale,
                ..random_view(&mut rng)
            };
            let chapter = ChapterLayout::new(&pages, &view);
            for (index, page) in pages.iter().enumerate() {
                let previous = index.checked_sub(1).map(|before| &pages[before]);
                let logical = display_width(page, previous, &view);
                let page_box = chapter.page(index).expect("box");
                // The width drawn is the logical width on this screen, to the
                // nearest device pixel; nothing is left fractional.
                let exact = logical * f64::from(scale);
                assert!(
                    (f64::from(page_box.width) - exact).abs() <= 0.5,
                    "seed {seed}, scale {scale}"
                );
                assert!(page_box.height >= 1);
                // The height keeps the page's own shape, to the pixel.
                let (width, height) = page.known_size().unwrap_or((900, 1300));
                let shaped = f64::from(page_box.width) * f64::from(height) / f64::from(width);
                assert!((f64::from(page_box.height) - shaped).abs() <= 0.5 || page_box.height == 1);
                // Tiles cover the page exactly.
                let heights = page_box.tile_heights();
                assert_eq!(heights.iter().sum::<u32>(), page_box.height);
                assert_eq!(heights.len() as u32, page_box.tile_count());
                if page_box.contain {
                    assert_eq!(heights.len(), 1);
                } else {
                    assert!(heights.iter().all(|&rows| rows < TILE_ROWS + MIN_TAIL_ROWS));
                    assert!(heights.iter().rev().skip(1).all(|&rows| rows == TILE_ROWS));
                }
            }
            // Pages stack without a fraction between them.
            let gap = i64::from(view.device(view.page_gap));
            for index in 1..pages.len() {
                assert_eq!(chapter.top(index), chapter.bottom(index - 1) + gap);
            }
        }
    }
}

/// The picture under strip row `point` and how far into it the row is, as a
/// share of its height. Nothing for a row between pictures.
fn spot(layout: &StripLayout, point: i64) -> Option<(PageKey, f64)> {
    let (top, bottom) = layout.image_span_at(point)?;
    let (slot, page) = layout.page_at(point)?;
    let key = PageKey {
        chapter: layout.id(slot)?,
        page: page as u32,
    };
    Some((key, (point - top) as f64 / (bottom - top) as f64))
}

/// Where a spot is in `layout`.
fn row_of(layout: &StripLayout, (key, share): (PageKey, f64)) -> f64 {
    let slot = layout.slot_of(key.chapter).expect("the chapter is chained");
    let top = layout.image_top(slot, key.page as usize);
    let bottom = layout.image_bottom(slot, key.page as usize);
    top as f64 + share * (bottom - top) as f64
}

#[test]
fn the_anchored_spot_stays_under_the_centre_through_any_layout_change() {
    for seed in 0..150 {
        let mut rng = Rng::new(2000 + seed);
        let mut library = BTreeMap::new();
        for id in 1..=5 {
            library.insert(
                id,
                ChapterMeta {
                    id,
                    prev: (id > 1).then_some(id - 1),
                    next: (id < 5).then_some(id + 1),
                    pages: random_pages(&mut rng, 30),
                    progress: None,
                },
            );
        }
        let mut view = random_view(&mut rng);
        let mut reader = Reader::open(library, rng.between(1, 5), view, true);

        for step in 0..40 {
            let scrolled = rng.between(0, reader.engine.max_top());
            // Scrolling may chain a chapter in front or trim one: both must
            // move the offset by exactly what was put in or taken out, so
            // the row the user scrolled to stays under the centre.
            let centre = scrolled.clamp(0, reader.engine.max_top()) + reader.screen() / 2;
            let before = spot(reader.engine.layout(), centre);
            reader.scroll_to(scrolled);
            if let Some(before) = before {
                let now = row_of(reader.engine.layout(), before);
                let centre = (reader.top + reader.screen() / 2) as f64;
                assert!(
                    (now - centre).abs() < 1e-6,
                    "seed {seed}, step {step}: scrolled"
                );
            }

            // Then the view changes under a still viewport.
            let next = match rng.below(5) {
                0 => ViewSpec {
                    zoom: rng.between(2, 15) as f32 / 10.0,
                    ..view
                },
                1 => ViewSpec {
                    width: rng.between(700, 3840) as u32,
                    ..view
                },
                2 => {
                    // Another screen: every length in device pixels changes.
                    let scale = rng.pick(&SCALES);
                    let factor = f64::from(scale) / f64::from(view.scale);
                    ViewSpec {
                        scale,
                        width: (f64::from(view.width) * factor).round() as u32,
                        height: (f64::from(view.height) * factor).round() as u32,
                        ..view
                    }
                }
                3 => ViewSpec {
                    page_gap: rng.pick(&[0.0, 10.0, 20.0, 80.0]),
                    force_portrait: rng.chance(30),
                    ..view
                },
                _ => ViewSpec {
                    height: rng.between(500, 2160) as u32,
                    width: rng.between(700, 3840) as u32,
                    ..view
                },
            };
            let centre = reader.top + reader.screen() / 2;
            let before = spot(reader.engine.layout(), centre);
            let relaid = !view.same_layout(&next);
            reader.send(Input::Viewport(next));
            view = next;
            let Some(before) = before.filter(|_| relaid) else {
                continue;
            };
            // Unless the strip's ends stop it, the same spot of the same
            // page is under the new centre, to within a device pixel.
            if reader.top == 0 || reader.top == reader.engine.max_top() {
                continue;
            }
            let now = row_of(reader.engine.layout(), before);
            let centre = (reader.top + reader.screen() / 2) as f64;
            assert!(
                (now - centre).abs() <= 1.0,
                "seed {seed}, step {step}: {now} is not under {centre} after {next:?}"
            );
        }
    }
}

#[test]
fn chaining_in_front_and_trimming_shift_an_anchor_exactly() {
    use comicrd_reader::anchor::Anchor;
    for seed in 0..150 {
        let mut rng = Rng::new(3000 + seed);
        let view = random_view(&mut rng);
        let chapters = random_chapters(&mut rng);
        let mut layout = layout_of(&view, &chapters);
        let point = rng.between(0, layout.total());
        let anchor = Anchor::capture(&layout, point).expect("anchor");
        let pad = i64::from(view.device(view.pad_top));

        // A chapter in front: everything moves down by it and by the break
        // the old first chapter now carries.
        let pages = random_pages(&mut rng, 25);
        let front = ChapterLayout::new(&pages, &view);
        let added = front.height() + i64::from(layout.header());
        layout.push_front(1, front);
        assert_eq!(anchor.resolve(&layout), Some(point + added), "seed {seed}");
        // One after the last: nothing moves.
        layout.push_back(99, ChapterLayout::new(&pages, &view));
        assert_eq!(anchor.resolve(&layout), Some(point + added), "seed {seed}");
        layout.pop_back();
        // And out again.
        let gone = layout.content_top(1) - pad;
        assert_eq!(gone, added);
        layout.pop_front();
        assert_eq!(anchor.resolve(&layout), Some(point), "seed {seed}");
    }
}

/// Rows of the tiles that show in the viewport.
fn visible_rows(reader: &Reader) -> i64 {
    let mut rows = 0;
    reader
        .engine
        .layout()
        .for_each_tile_in(reader.top, reader.top + reader.screen(), |tile| {
            rows += i64::from(tile.rows)
        });
    rows
}

/// What must hold after every single step.
fn check_window(reader: &Reader, context: &str) {
    let stats = reader.engine.stats();
    // The cap bounds what is kept. Only what is on screen may go past it:
    // a single picture taller than eight screens has to be held whole.
    let bound = stats.cap_rows.max(visible_rows(reader));
    assert!(
        stats.wanted_rows <= bound,
        "{context}: wants {} of {bound}",
        stats.wanted_rows
    );
    assert!(
        stats.held_rows <= stats.wanted_rows,
        "{context}: holds more than it wants"
    );
    reader.assert_store_matches();
}

/// After decoding caught up, everything on screen is there.
fn check_screen_is_filled(reader: &Reader, context: &str) {
    reader
        .engine
        .layout()
        .for_each_tile_in(reader.top, reader.top + reader.screen(), |tile| {
            assert!(
                reader.engine.is_held(tile.key) || reader.engine.is_failed(tile.key.page_key()),
                "{context}: {:?} shows but is not held",
                tile.key
            );
        });
}

#[test]
fn any_scroll_trace_stays_under_the_cap_and_fills_the_screen() {
    for seed in 0..80 {
        let mut rng = Rng::new(4000 + seed);
        let mut library = BTreeMap::new();
        for id in 1..=6 {
            library.insert(
                id,
                ChapterMeta {
                    id,
                    prev: (id > 1).then_some(id - 1),
                    next: (id < 6).then_some(id + 1),
                    pages: random_pages(&mut rng, 30),
                    progress: None,
                },
            );
        }
        let mut view = random_view(&mut rng);
        let mut reader = Reader::open(library, rng.between(1, 6), view, rng.chance(85));
        reader.echo = rng.chance(70);
        check_window(&reader, &format!("seed {seed}, opened"));

        for step in 0..160 {
            let context = format!("seed {seed}, step {step}");
            match rng.below(100) {
                // A run of wheel events, at any speed, either way.
                0..55 => {
                    let stride = rng.pick(&[30, 120, 400, 1200, 4000]) * rng.pick(&[1, 1, 1, -1]);
                    for _ in 0..rng.between(1, 12) {
                        reader.scroll_by(stride);
                        check_window(&reader, &context);
                        if rng.chance(40) {
                            reader.take_jobs();
                            reader.finish_one();
                            check_window(&reader, &context);
                        }
                    }
                }
                // A drag of the scrollbar: anywhere at once.
                55..65 => {
                    let top = rng.between(0, reader.engine.max_top());
                    reader.scroll_to(top);
                }
                // Scrolling stops.
                65..75 => {
                    reader.wait(rng.pick(&[20, 150, 400]));
                }
                75..82 => {
                    view = ViewSpec {
                        zoom: rng.between(2, 15) as f32 / 10.0,
                        ..view
                    };
                    reader.send(Input::Viewport(view));
                }
                82..90 => {
                    let page = rng.below(30) as u32;
                    let target = rng.pick(&[
                        Target::ChapterStart,
                        Target::ChapterEnd,
                        Target::PageBy(1),
                        Target::PageBy(-1),
                        Target::Page(page),
                    ]);
                    reader.send(Input::Jump(target));
                }
                // A page fails to decode.
                90..93 => {
                    reader.take_jobs();
                    if let Some(job) = reader.flying.pop_front() {
                        reader.send(Input::PageFailed {
                            key: job.key,
                            generation: job.generation,
                        });
                    }
                }
                _ => {}
            }
            check_window(&reader, &context);
            if rng.chance(50) {
                reader.pump();
                check_window(&reader, &context);
                check_screen_is_filled(&reader, &context);
            }
        }
        reader.pump();
        check_screen_is_filled(&reader, &format!("seed {seed}, end"));
        reader.send(Input::Close);
        assert!(
            reader.store.is_empty() && reader.flying.is_empty(),
            "seed {seed}"
        );
    }
}

#[test]
fn reading_on_at_a_steady_pace_decodes_every_page_once() {
    for seed in 0..40 {
        let mut rng = Rng::new(5000 + seed);
        // Still pages no taller than two screens: each fits the window whole.
        let pages: Vec<PageMeta> = (0..rng.between(20, 40))
            .map(|_| PageMeta::sized(900, rng.between(300, 1400) as u32))
            .collect();
        let mut library = BTreeMap::new();
        for id in 1..=3 {
            library.insert(
                id,
                ChapterMeta {
                    id,
                    prev: (id > 1).then_some(id - 1),
                    next: (id < 3).then_some(id + 1),
                    pages: pages.clone(),
                    progress: None,
                },
            );
        }
        let mut reader = Reader::open(library, 1, VIEW, true);
        // Decoding lags behind: one page lands per step.
        let stride = rng.pick(&[40, 90, 140]);
        while reader.top < reader.engine.max_top() || reader.chapters().last() != Some(&3) {
            reader.scroll_by(stride);
            reader.take_jobs();
            reader.finish_one();
        }
        reader.pump();

        let mut asked: BTreeMap<PageKey, usize> = BTreeMap::new();
        for job in &reader.requested {
            *asked.entry(job.key).or_default() += 1;
        }
        assert!(
            asked.values().all(|&times| times == 1),
            "seed {seed}: {asked:?}"
        );
        // And none was skipped.
        assert_eq!(asked.len(), 3 * pages.len(), "seed {seed}");
    }
}

#[test]
fn a_page_is_never_decoded_twice_at_the_same_time() {
    // `Reader::take_jobs` fails the test on a second job for a page that is
    // still on its way, or on a job for tiles already held. Tall pages at
    // full speed are where that would show.
    for seed in 0..30 {
        let mut rng = Rng::new(6000 + seed);
        let pages: Vec<PageMeta> = (0..30)
            .map(|_| PageMeta::sized(800, rng.between(2000, 12_000) as u32))
            .collect();
        let mut library = BTreeMap::new();
        library.insert(
            1,
            ChapterMeta {
                id: 1,
                prev: None,
                next: None,
                pages,
                progress: None,
            },
        );
        let mut reader = Reader::open(library, 1, VIEW, false);
        let stride = rng.pick(&[250, 500, 1500]);
        while reader.top < reader.engine.max_top() {
            reader.scroll_by(stride);
            reader.take_jobs();
            if rng.chance(60) {
                reader.finish_one();
            }
            check_window(&reader, &format!("seed {seed}"));
        }
        reader.pump();
        check_screen_is_filled(&reader, &format!("seed {seed}"));
    }
}
