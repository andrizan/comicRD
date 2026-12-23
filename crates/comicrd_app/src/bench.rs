//! `--bench`: scrolls the reader the way the Flutter harness does (one wheel
//! event every 16 ms) and writes what every frame cost.

use std::time::{Duration, Instant};

use gpui_kit::*;
use serde_json::{Value, json};

use crate::Bench;
use crate::reader::{Probe, Reader};

const TICK: Duration = Duration::from_millis(16);
/// Time to settle after the first picture, before scrolling.
const SETTLE: Duration = Duration::from_secs(3);

/// Milliseconds since this process was started, from the kernel's records.
#[cfg(target_os = "linux")]
fn since_process_start() -> Option<f64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    // Field 22, counted after the parenthesised name; in 1/100 s since boot.
    let started: f64 = stat.rsplit_once(") ")?.1.split(' ').nth(19)?.parse().ok()?;
    let uptime = std::fs::read_to_string("/proc/uptime").ok()?;
    let now: f64 = uptime.split(' ').next()?.parse().ok()?;
    Some(now * 1000. - started * 10.)
}

#[cfg(not(target_os = "linux"))]
fn since_process_start() -> Option<f64> {
    None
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
        "renders": probe.renders,
        "chapters": probe.chapters,
        "tiles": probe.tiles,
    })
}

/// Runs the benchmark on `reader` and quits.
pub fn run(bench: Bench, reader: Entity<Reader>, window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            // First picture on screen: what "open the app at a chapter" costs.
            let mut first_picture = None;
            for _ in 0..3000 {
                let probe = reader.read_with(cx, |reader, _| reader.probe);
                if probe.covered > 0. {
                    first_picture = since_process_start();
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
                            delta: ScrollDelta::Pixels(point(px(0.), px(-delta))),
                            ..Default::default()
                        };
                        window.dispatch_event(event.to_platform_input(), cx);
                        reader.read(cx).probe
                    })
                    .unwrap_or_default();
                ticks.push(tick_json(probe, Instant::now(), epoch));
                frames.extend(
                    collector
                        .collect_unseen()
                        .into_iter()
                        .map(|event| frame_json(event, epoch)),
                );
                cx.background_executor().timer(TICK).await;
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
