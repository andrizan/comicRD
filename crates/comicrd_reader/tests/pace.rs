//! The window policy against the clock: a reader scrolling at a steady
//! speed while decoding takes real time on a few workers.

mod support;

use std::collections::BTreeMap;

use comicrd_reader::{Input, PageJob, PageKey, PageMeta, ViewSpec};
use support::{Reader, series};

/// The benchmark's window: 1280x720 logical at 125%, zoom 0.7, no gaps.
const VIEW: ViewSpec = ViewSpec {
    width: 1600,
    height: 845,
    scale: 1.25,
    zoom: 0.7,
    page_gap: 0.0,
    force_portrait: false,
    pad_top: 0.0,
    pad_bottom: 0.0,
};

struct Outcome {
    /// Jobs per page, on average.
    decodes: f64,
    /// Share of the rows shown over the whole run that had no picture.
    blank: f64,
    /// The most rows held at once, in screens.
    held_screens: f64,
}

/// Scrolls down at `speed` rows a second for `seconds`, one event every
/// 16 ms. A page takes `decode_ms` on one of `workers`.
fn run(pages: &[PageMeta], speed: i64, seconds: u64, workers: usize, decode_ms: u64) -> Outcome {
    let mut reader = Reader::open(series(1, 40, pages, None), 1, VIEW, true);
    reader.pump();
    let mut running: Vec<(u64, PageJob)> = Vec::new();
    let (mut shown, mut blank, mut held) = (0_i64, 0_i64, 0_i64);
    let end = reader.now + seconds * 1000;
    while reader.now < end {
        reader.scroll_by(speed * 16 / 1000);
        // Jobs whose time has come report back, oldest first.
        running.sort_by_key(|(done, _)| *done);
        while let Some((done, _)) = running.first()
            && *done <= reader.now
        {
            let (_, job) = running.remove(0);
            reader.flying.retain(|flying| flying.key != job.key);
            reader.send(Input::PageReady {
                key: job.key,
                generation: job.generation,
            });
        }
        // Cancelled jobs free their worker.
        running.retain(|(_, job)| reader.flying.iter().any(|flying| flying.key == job.key));
        while running.len() < workers {
            let Some(job) = reader.engine.next_job() else {
                break;
            };
            reader.requested.push(job.clone());
            reader.flying.push_back(job.clone());
            running.push((reader.now + decode_ms, job));
        }
        reader
            .engine
            .layout()
            .for_each_tile_in(reader.top, reader.top + 845, |tile| {
                let rows = (tile.top + i64::from(tile.rows)).min(reader.top + 845)
                    - tile.top.max(reader.top);
                shown += rows;
                if !reader.engine.is_held(tile.key) {
                    blank += rows;
                }
            });
        held = held.max(reader.engine.stats().held_rows);
    }
    let mut per_page: BTreeMap<PageKey, usize> = BTreeMap::new();
    for job in &reader.requested {
        *per_page.entry(job.key).or_default() += 1;
    }
    Outcome {
        decodes: reader.requested.len() as f64 / per_page.len() as f64,
        blank: blank as f64 / shown as f64,
        held_screens: held as f64 / 845.0,
    }
}

/// 800x3000 strips: 3281 rows each on this screen, almost four screens.
fn tall() -> Vec<PageMeta> {
    vec![PageMeta::sized(800, 3000); 30]
}

/// 800x1150 pages: about a screen and a half each.
fn short() -> Vec<PageMeta> {
    vec![PageMeta::sized(800, 1150); 60]
}

fn report(name: &str, speed: i64, outcome: &Outcome) {
    println!(
        "{name:>5} pages at {speed:>6} rows/s: {:.2} decodes a page, {:5.2}% blank, {:.1} screens held",
        outcome.decodes,
        outcome.blank * 100.0,
        outcome.held_screens
    );
}

#[test]
fn up_to_a_fast_scroll_every_page_is_decoded_once_and_nothing_shows_blank() {
    // 15,000 rows a second is the benchmark's 12,000 logical px/s. Four
    // workers, 50 ms a page.
    for (name, pages) in [("tall", tall()), ("short", short())] {
        for speed in [1_500, 8_000, 15_000] {
            let outcome = run(&pages, speed, 10, 4, 50);
            report(name, speed, &outcome);
            assert_eq!(outcome.decodes, 1.0, "{name} at {speed}");
            assert_eq!(outcome.blank, 0.0, "{name} at {speed}");
            assert!(outcome.held_screens <= 8.0, "{name} at {speed}");
        }
    }
}

#[test]
fn a_slower_machine_still_decodes_every_page_once() {
    // Two workers, 80 ms a page.
    for (name, pages) in [("tall", tall()), ("short", short())] {
        for speed in [1_500, 8_000, 15_000] {
            let outcome = run(&pages, speed, 10, 2, 80);
            report(name, speed, &outcome);
            assert_eq!(outcome.decodes, 1.0, "{name} at {speed}");
            assert_eq!(outcome.blank, 0.0, "{name} at {speed}");
        }
    }
}

#[test]
fn at_a_very_fast_scroll_the_screen_still_fills() {
    // 31,250 rows a second is 25,000 logical px/s: 37 screens a second. The
    // cap leaves no room to take a tall page to its end, so some pages are
    // decoded a second time; what counts here is what shows.
    for (name, pages) in [("tall", tall()), ("short", short())] {
        let outcome = run(&pages, 31_250, 10, 4, 50);
        report(name, 31_250, &outcome);
        assert!(outcome.blank < 0.01, "{name}: {:.4}", outcome.blank);
        assert!(outcome.decodes < 2.0, "{name}: {:.2}", outcome.decodes);
        assert!(outcome.held_screens <= 8.0, "{name}");
    }
}

#[test]
fn a_page_taller_than_the_cap_is_decoded_in_few_passes() {
    // 800x12000: 13,125 rows, more than fifteen screens, so it can never be
    // held whole. Each decode keeps as much as the cap allows; the next one
    // starts only when the window runs into rows that are missing, not for
    // every tile that comes into reach (which made it 6.5 decodes a page).
    let huge = vec![PageMeta::sized(800, 12_000); 12];
    for speed in [1_500, 8_000] {
        let outcome = run(&huge, speed, 10, 4, 200);
        report("huge", speed, &outcome);
        assert!(outcome.decodes <= 3.0, "at {speed}: {:.2}", outcome.decodes);
        assert!(outcome.blank < 0.001, "at {speed}: {:.4}", outcome.blank);
        assert!(outcome.held_screens <= 8.0);
    }
}
