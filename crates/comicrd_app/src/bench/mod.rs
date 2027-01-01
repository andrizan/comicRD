//! `--bench`: scrolls the reader with one scroll event every 16 ms and writes
//! what every frame cost.

use std::time::{Duration, Instant};

use gpui_kit::*;
use serde_json::{Value, json};

use crate::{
    cli::Bench,
    features::reader::session::{Probe, ReaderSession},
    platform::process,
    prefs::Prefs,
};

const TICK: Duration = Duration::from_millis(16);
/// Time to settle after the first picture, before scrolling.
const SETTLE: Duration = Duration::from_secs(3);

/// What the budgets were measured with: the window, and how pages are shown.
pub const WINDOW: (f32, f32) = (1280., 720.);

pub fn set_prefs(prefs: &mut Prefs) {
    prefs.zoom = 0.7;
    prefs.page_gap = 0.;
    prefs.force_portrait = false;
    prefs.unlimited_scroll = true;
}

fn micros(duration: Duration) -> u64 {
    duration.as_micros() as u64
}

fn frame_json(event: FrameEvent, epoch: Instant) -> Value {
    match event {
        FrameEvent::Draw(draw) => json!({
            "kind": "draw",
            "t": micros(draw.draw_start.saturating_duration_since(epoch)),
            "draw": micros(draw.draw_end - draw.draw_start),
            "layout": micros(draw.phases.request_layout),
            "prepaint": micros(draw.phases.prepaint),
            "paint": micros(draw.phases.paint),
        }),
        FrameEvent::Present(present) => json!({
            "kind": "present",
            "t": micros(present.present_start.saturating_duration_since(epoch)),
            "present": micros(present.present_end - present.present_start),
        }),
    }
}

fn tick_json(probe: Probe, at: Instant, epoch: Instant) -> Value {
    json!({
        "t": micros(at.saturating_duration_since(epoch)),
        "px": probe.top,
        "max": probe.strip - probe.viewport,
        "viewport": probe.viewport,
        "covered": probe.covered,
        "chapters": probe.chapters,
        "tiles": probe.tiles,
    })
}

/// Runs the benchmark on an open reader and quits.
pub fn run(bench: Bench, session: Entity<ReaderSession>, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            // First picture on screen: what "open the app at a chapter" costs.
            let mut first_picture = None;
            for _ in 0..3000 {
                let probe = session.read_with(cx, |session, _| session.probe());
                if probe.covered > 0. {
                    first_picture = process::since_start();
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(5))
                    .await;
            }
            eprintln!("BENCH first_picture_ms {first_picture:?}");
            cx.background_executor().timer(SETTLE).await;

            profiler::set_trace_enabled(true);
            let mut collector = profiler::FrameTimingCollector::new();
            let epoch = Instant::now();
            eprintln!("BENCH scroll_start");
            let mut frames = Vec::new();
            let mut ticks = Vec::new();
            let delta = bench.speed * TICK.as_secs_f32();
            while epoch.elapsed() < Duration::from_secs(bench.seconds) {
                let probe = cx
                    .update(|window, cx| {
                        let size = window.viewport_size();
                        let event = ScrollEvent {
                            position: point(size.width / 2., size.height / 2.),
                            delta: if bench.wheel {
                                let lines = delta / window.line_height().as_f32();
                                ScrollDelta::Lines(point(0., -lines))
                            } else {
                                ScrollDelta::Pixels(point(px(0.), px(-delta)))
                            },
                            ..Default::default()
                        };
                        window.dispatch_event(event.to_platform_input(), cx);
                        session.read(cx).probe()
                    })
                    .unwrap_or_default();
                ticks.push(tick_json(probe, Instant::now(), epoch));
                frames.extend(
                    collector
                        .collect_unseen()
                        .into_iter()
                        .map(|event| frame_json(event, epoch)),
                );
                process::pause(cx.background_executor(), TICK).await;
            }
            eprintln!("BENCH scroll_end");
            cx.background_executor().timer(Duration::from_secs(1)).await;
            frames.extend(
                collector
                    .collect_unseen()
                    .into_iter()
                    .map(|event| frame_json(event, epoch)),
            );
            let result = json!({
                "first_picture_ms": first_picture,
                "frames": frames,
                "ticks": ticks,
            });
            if let Err(error) = std::fs::write(&bench.out, result.to_string()) {
                eprintln!("BENCH cannot write {}: {error}", bench.out.display());
            }
            cx.update(|_, cx| cx.quit()).ok();
        })
        .detach();
}
