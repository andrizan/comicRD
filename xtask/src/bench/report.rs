//! Reading what the app's `--bench` wrote and turning it into figures.

use std::path::Path;

use serde_json::Value;

use super::budgets::SCROLL_START_MS;

/// Median, tail and worst of a set of durations, in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spread {
    pub p50: f64,
    pub p99: f64,
    pub max: f64,
}

impl Spread {
    fn of(mut values: Vec<f64>) -> Self {
        if values.is_empty() {
            return Self::default();
        }
        values.sort_by(f64::total_cmp);
        let at =
            |share: f64| values[((share * values.len() as f64) as usize).min(values.len() - 1)];
        Self {
            p50: at(0.5),
            p99: at(0.99),
            max: values[values.len() - 1],
        }
    }
}

/// One scroll as the app recorded it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Milliseconds from process start to the first picture on screen.
    pub first_picture_ms: Option<f64>,
    /// Length of the scroll in seconds; zero for a startup-only run.
    pub seconds: f64,
    pub frames: usize,
    /// Time from one frame's start to the next, once the scroll is under way.
    pub gap: Spread,
    /// The longest gap in the scroll's first moments: the wake from idle.
    pub start_gap: f64,
    pub gaps_over_20: usize,
    pub gaps_over_33: usize,
    pub gaps_over_50: usize,
    /// CPU work per frame.
    pub draw: Spread,
    /// Handing the frame to the GPU.
    pub present: Spread,
    /// Mean share of the viewport's height showing no picture, 0 to 1.
    pub blank: f64,
    /// Share of the samples with more than a tenth of the screen blank.
    pub blank_over_tenth: f64,
    /// Pixels scrolled per second.
    pub speed: f64,
    pub chapters: u64,
    /// Most tiles held decoded at once.
    pub tiles: u64,
}

pub fn read(path: &Path) -> Result<Report, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let value: Value =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(parse(&value))
}

fn parse(value: &Value) -> Report {
    let empty = Vec::new();
    let ticks = value["ticks"].as_array().unwrap_or(&empty);
    let frames = value["frames"].as_array().unwrap_or(&empty);
    let number = |value: &Value, key: &str| value[key].as_f64().unwrap_or_default();
    let mut report = Report {
        first_picture_ms: value["first_picture_ms"].as_f64(),
        ..Report::default()
    };
    let (Some(first), Some(last)) = (ticks.first(), ticks.last()) else {
        return report;
    };
    let (start, end) = (number(first, "t"), number(last, "t"));
    report.seconds = (end - start) / 1e6;
    if report.seconds <= 0. {
        return report;
    }

    let of_kind = |kind: &'static str| frames.iter().filter(move |frame| frame["kind"] == kind);
    let millis = |frame: &Value, key: &str| number(frame, key) / 1000.;
    report.draw = Spread::of(of_kind("draw").map(|frame| millis(frame, "draw")).collect());
    report.present = Spread::of(
        of_kind("present")
            .map(|frame| millis(frame, "present"))
            .collect(),
    );

    // Frames that began while the scroll was running, like the Flutter
    // harness counts them.
    let mut starts: Vec<f64> = of_kind("draw")
        .map(|frame| number(frame, "t"))
        .filter(|at| (start..=end).contains(at))
        .collect();
    starts.sort_by(f64::total_cmp);
    // (when the frame began, in ms since the scroll started; gap to the next)
    let gaps = starts
        .windows(2)
        .map(|pair| ((pair[0] - start) / 1000., (pair[1] - pair[0]) / 1000.));
    // A gap is part of the wake from idle only when it also ends in the
    // scroll's first moments; a stall that starts there is still a stall.
    let (waking, running): (Vec<_>, Vec<_>) =
        gaps.partition(|(at, gap)| at + gap <= SCROLL_START_MS);
    report.start_gap = waking.iter().map(|(_, gap)| *gap).fold(0., f64::max);
    let gaps: Vec<f64> = running.into_iter().map(|(_, gap)| gap).collect();
    let over = |limit: f64| gaps.iter().filter(|gap| **gap > limit).count();
    report.frames = starts.len();
    (
        report.gaps_over_20,
        report.gaps_over_33,
        report.gaps_over_50,
    ) = (over(20.), over(33.), over(50.));
    report.gap = Spread::of(gaps);

    let blank: Vec<f64> = ticks
        .iter()
        .map(|tick| {
            let viewport = number(tick, "viewport");
            if viewport > 0. {
                1. - (number(tick, "covered") / viewport).min(1.)
            } else {
                1.
            }
        })
        .collect();
    report.blank = blank.iter().sum::<f64>() / blank.len() as f64;
    report.blank_over_tenth =
        blank.iter().filter(|share| **share > 0.1).count() as f64 / blank.len() as f64;
    // The position starts over when a chapter above is let go, so only the way
    // forward counts.
    report.speed = ticks
        .windows(2)
        .map(|pair| (number(&pair[1], "px") - number(&pair[0], "px")).max(0.))
        .sum::<f64>()
        / report.seconds;
    report.chapters = last["chapters"].as_u64().unwrap_or_default();
    report.tiles = ticks
        .iter()
        .filter_map(|tick| tick["tiles"].as_u64())
        .max()
        .unwrap_or_default();
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_spread_is_taken_from_sorted_values() {
        let spread = Spread::of((1..=100).rev().map(f64::from).collect());
        assert_eq!((spread.p50, spread.p99, spread.max), (51., 100., 100.));
        assert_eq!(Spread::of(Vec::new()), Spread::default());
    }

    #[test]
    fn a_startup_run_has_only_the_first_picture() {
        let report = parse(&json!({"first_picture_ms": 260.0, "frames": [], "ticks": []}));
        assert_eq!(report.first_picture_ms, Some(260.));
        assert_eq!(report.seconds, 0.);
    }

    #[test]
    fn gaps_blank_share_and_speed_come_from_frames_and_ticks() {
        let tick = |t: u64, px: f64, covered: f64| json!({"t": t, "px": px, "viewport": 100.0, "covered": covered, "chapters": 2, "tiles": t / 1000});
        let draw = |t: u64| json!({"kind": "draw", "t": t, "draw": 1500});
        let report = parse(&json!({
            "first_picture_ms": 300.0,
            "ticks": [tick(0, 6000., 100.), tick(1_000_000, 12000., 50.), tick(1_500_000, 1000., 100.), tick(2_000_000, 7000., 100.)],
            "frames": [
                draw(0), draw(16_000), draw(60_000), draw(2_000_000),
                // After the scroll: not a gap of the scroll.
                draw(2_500_000),
                json!({"kind": "present", "t": 5, "present": 900}),
            ],
        }));
        assert_eq!(report.seconds, 2.);
        assert_eq!(report.frames, 4);
        // 0 to 16 ms and 16 to 60 ms are the wake from idle; the stall after
        // them is counted.
        assert_eq!(report.start_gap, 44.);
        assert_eq!(
            (
                report.gaps_over_20,
                report.gaps_over_33,
                report.gaps_over_50
            ),
            (1, 1, 1)
        );
        assert_eq!(report.draw.max, 1.5);
        assert_eq!(report.present.p50, 0.9);
        assert!((report.blank - 0.5 / 4.).abs() < 1e-9);
        assert!((report.blank_over_tenth - 1. / 4.).abs() < 1e-9);
        assert_eq!(report.speed, 6000.);
        assert_eq!((report.chapters, report.tiles), (2, 2000));
    }
}
