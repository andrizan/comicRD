//! `bench`: the app's scroll scenarios, measured and held against the budgets.
//!
//! Each run starts the real app on a fresh data folder at one chapter, lets its
//! own `--bench` harness scroll, and samples the process from outside. Run it
//! on an otherwise idle machine: a build or a test suite in the background
//! shows up in every figure.

mod budgets;
mod report;
mod sample;
#[cfg(windows)]
mod windows;

use std::{
    cmp::Ordering,
    io::{BufRead, BufReader},
    iter::Peekable,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    str::Chars,
    sync::mpsc,
    time::{Duration, Instant},
};

use report::Report;
use sample::Sample;

use crate::workspace;

struct Scenario {
    name: &'static str,
    /// How long to scroll; zero only opens the chapter.
    seconds: u32,
    /// Pixels per second.
    speed: u32,
    /// What scrolls: the app's `--by`.
    by: &'static str,
    /// Start with the chapter files out of the disk cache.
    cold: bool,
    runs: usize,
}

const SCENARIOS: [Scenario; 5] = [
    Scenario {
        name: "startup",
        seconds: 0,
        speed: 12_000,
        by: "touchpad",
        cold: false,
        runs: 5,
    },
    Scenario {
        name: "warm",
        seconds: 12,
        speed: 12_000,
        by: "touchpad",
        cold: false,
        runs: 1,
    },
    // The wheel's notches are smoothed, so it draws more frames.
    Scenario {
        name: "wheel",
        seconds: 12,
        speed: 12_000,
        by: "wheel",
        cold: false,
        runs: 1,
    },
    Scenario {
        name: "cold",
        seconds: 12,
        speed: 12_000,
        by: "touchpad",
        cold: true,
        runs: 1,
    },
    Scenario {
        name: "fast",
        seconds: 10,
        speed: 25_000,
        by: "touchpad",
        cold: false,
        runs: 1,
    },
];

const SAMPLE_EVERY: Duration = Duration::from_millis(250);
const RUN_TIMEOUT: Duration = Duration::from_secs(150);

struct Options {
    library: PathBuf,
    comic: PathBuf,
    chapter: PathBuf,
    scenario: Option<String>,
    build: bool,
}

/// One run: what the app recorded and what it cost from outside.
struct Run {
    report: Report,
    usage: Usage,
    /// The GPU and graphics API the renderer settled on, where it says so.
    adapter: Option<String>,
}

/// Memory in MB and CPU in percent of one core; `None` where the platform
/// offers no reading. The first three are the app's own memory (what it
/// allocated plus its GPU buffers, see [`Sample::own_mb`]); `resident_mb`
/// adds the shared libraries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Usage {
    settled_mb: Option<f64>,
    scrolling_mb: Option<f64>,
    peak_mb: Option<f64>,
    resident_mb: Option<f64>,
    cpu_percent: Option<f64>,
}

struct Check {
    text: String,
    pass: bool,
}

pub fn run(args: &[String]) -> Result<(), String> {
    let options = parse(args)?;
    if options.build {
        workspace::cargo(&[
            "build",
            "-p",
            "comicrd_app",
            "--profile",
            "perf",
            "--features",
            "bench",
        ])?;
    }
    let binary = workspace::target_dir()
        .join("perf")
        .join(format!("comicrd{}", std::env::consts::EXE_SUFFIX));
    if !binary.is_file() {
        return Err(format!("{} is not built", binary.display()));
    }
    let out = workspace::target_dir().join("bench");
    std::fs::create_dir_all(&out).map_err(|error| format!("{}: {error}", out.display()))?;
    let files = reachable_files(&options.comic, &options.chapter);

    let mut checks = Vec::new();
    let mut adapter = None;
    for scenario in &SCENARIOS {
        if options
            .scenario
            .as_deref()
            .is_some_and(|name| name != scenario.name)
        {
            continue;
        }
        let mut runs = Vec::new();
        for index in 0..scenario.runs {
            runs.push(run_once(&binary, &options, scenario, index, &files, &out)?);
        }
        print_runs(scenario, &runs);
        checks.extend(verdict(scenario, &runs));
        adapter = adapter.or_else(|| runs.iter().find_map(|run| run.adapter.clone()));
    }
    // Only the Linux renderer names its graphics API. A run that fell back to
    // OpenGL says nothing about the app as it is meant to run.
    if cfg!(target_os = "linux") {
        checks.push(match &adapter {
            Some(adapter) => Check {
                text: format!("graphics: {adapter}"),
                pass: is_vulkan(adapter),
            },
            None => Check {
                text: "graphics: the renderer did not report its adapter".to_string(),
                pass: false,
            },
        });
    }

    println!("budgets:");
    for check in &checks {
        println!(
            "  {} {}",
            if check.pass { "ok  " } else { "FAIL" },
            check.text
        );
    }
    match checks.iter().filter(|check| !check.pass).count() {
        0 => Ok(()),
        failed => Err(format!("{failed} budget(s) exceeded")),
    }
}

fn parse(args: &[String]) -> Result<Options, String> {
    let from_env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let mut comic = from_env("COMICRD_BENCH_COMIC");
    let mut chapter = from_env("COMICRD_BENCH_CHAPTER");
    let mut library = from_env("COMICRD_BENCH_LIBRARY");
    let (mut scenario, mut build) = (None, true);
    let mut args = args.iter();
    while let Some(name) = args.next() {
        if name == "--no-build" {
            build = false;
            continue;
        }
        let value = args.next().ok_or_else(|| format!("{name} needs a value"))?;
        match name.as_str() {
            "--comic" => comic = Some(value.into()),
            "--chapter" => chapter = Some(value.into()),
            "--library" => library = Some(value.into()),
            "--scenario" if SCENARIOS.iter().any(|known| known.name == value) => {
                scenario = Some(value.clone());
            }
            _ => return Err(format!("unknown option {name} {value}")),
        }
    }
    let comic = comic.ok_or("bench needs --comic (or COMICRD_BENCH_COMIC)")?;
    let chapter = chapter.ok_or("bench needs --chapter (or COMICRD_BENCH_CHAPTER)")?;
    for path in [&comic, &chapter] {
        if !path.exists() {
            return Err(format!("{} does not exist", path.display()));
        }
    }
    let library = match library {
        Some(library) => library,
        None => comic
            .parent()
            .map(Path::to_path_buf)
            .ok_or("the comic has no parent folder to use as the library")?,
    };
    Ok(Options {
        library,
        comic,
        chapter,
        scenario,
        build,
    })
}

fn run_once(
    binary: &Path,
    options: &Options,
    scenario: &Scenario,
    index: usize,
    files: &[PathBuf],
    out: &Path,
) -> Result<Run, String> {
    if scenario.cold {
        if !sample::drop_cache(files) {
            println!(
                "{}: the disk cache cannot be emptied on this system; this run is warm",
                scenario.name
            );
        }
    } else {
        warm(files);
    }
    // A fresh profile every time: no stored progress, no cached page lists.
    let data = out.join("profile");
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).map_err(|error| format!("{}: {error}", data.display()))?;
    let result = out.join(format!("{}-{index}.json", scenario.name));
    let _ = std::fs::remove_file(&result);

    let mut child = Command::new(binary)
        .arg("--data-dir")
        .arg(&data)
        .arg("--library")
        .arg(&options.library)
        .arg("--comic")
        .arg(&options.comic)
        .arg("--chapter")
        .arg(&options.chapter)
        .arg("--bench")
        .arg(&result)
        .args(["--seconds", &scenario.seconds.to_string()])
        .args(["--speed", &scenario.speed.to_string()])
        .args(["--by", scenario.by])
        // The renderer logs the adapter it picked at this level.
        .env("RUST_LOG", "gpui_renderer_wgpu=info")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot start {}: {error}", binary.display()))?;

    // The app marks the scroll's start and end on stderr; note when each line
    // arrives so the samples can be split into before and during.
    let (lines, marks) = mpsc::channel();
    let stderr = child.stderr.take().expect("stderr is piped");
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if lines.send((Instant::now(), line)).is_err() {
                break;
            }
        }
    });

    let started = Instant::now();
    let mut samples = Vec::new();
    let (mut scroll_start, mut scroll_end, mut adapter) = (None, None, None);
    let mut note = |at: Instant, line: String| {
        if line.starts_with("BENCH scroll_start") {
            scroll_start = Some(at);
        } else if line.starts_with("BENCH scroll_end") {
            scroll_end = Some(at);
        } else if let Some(found) = adapter_of(&line) {
            adapter = Some(found.to_string());
        }
    };
    let status = loop {
        for (at, line) in marks.try_iter() {
            note(at, line);
        }
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if started.elapsed() > RUN_TIMEOUT {
            let _ = child.kill();
            return Err(format!(
                "{}: the app did not finish in {RUN_TIMEOUT:?}",
                scenario.name
            ));
        }
        if let Some(sample) = sample::take(child.id()) {
            samples.push((Instant::now(), sample));
        }
        std::thread::sleep(SAMPLE_EVERY);
    };
    // The reader thread ends with the app's stderr, so this takes what is left.
    for (at, line) in marks.iter() {
        note(at, line);
    }
    if !status.success() {
        return Err(format!("{}: the app exited with {status}", scenario.name));
    }
    Ok(Run {
        report: report::read(&result)?,
        usage: usage(&samples, scroll_start, scroll_end),
        adapter,
    })
}

fn usage(samples: &[(Instant, Sample)], start: Option<Instant>, end: Option<Instant>) -> Usage {
    let (Some(start), Some(end)) = (start, end) else {
        return Usage::default();
    };
    let mean = |group: &[&(Instant, Sample)], of: fn(&Sample) -> f64| {
        (!group.is_empty())
            .then(|| group.iter().map(|(_, sample)| of(sample)).sum::<f64>() / group.len() as f64)
    };
    let before: Vec<_> = samples.iter().filter(|(at, _)| *at < start).collect();
    let during: Vec<_> = samples
        .iter()
        .filter(|(at, _)| (start..=end).contains(at))
        .collect();
    let cpu_percent = match (during.first(), during.last()) {
        (Some((from, first)), Some((to, last))) if to > from => {
            let wall = to.duration_since(*from).as_secs_f64() * 1000.;
            Some((last.cpu_ms - first.cpu_ms) as f64 / wall * 100.)
        }
        _ => None,
    };
    Usage {
        // The last readings before the scroll: the app has settled by then.
        settled_mb: mean(&before[before.len().saturating_sub(3)..], Sample::own_mb),
        scrolling_mb: mean(&during, Sample::own_mb),
        peak_mb: during
            .iter()
            .map(|(_, sample)| sample.own_mb())
            .reduce(f64::max),
        resident_mb: mean(&during, Sample::resident_mb),
        cpu_percent,
    }
}

/// The adapter in the line the wgpu renderer logs once it has picked a GPU:
/// `Selected GPU adapter: "AMD Radeon Vega 8 Graphics (RADV RAVEN)" (Vulkan)`.
fn adapter_of(line: &str) -> Option<&str> {
    line.split_once("Selected GPU adapter: ")
        .map(|(_, adapter)| adapter.trim())
}

/// GPUI Fast draws with Vulkan on Linux and keeps OpenGL only as a last resort
/// for a machine without it.
fn is_vulkan(adapter: &str) -> bool {
    adapter.ends_with("(Vulkan)")
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied()
}

fn print_runs(scenario: &Scenario, runs: &[Run]) {
    let name = scenario.name;
    let first: Vec<f64> = runs
        .iter()
        .filter_map(|run| run.report.first_picture_ms)
        .collect();
    let each: Vec<String> = first.iter().map(|ms| format!("{ms:.0}")).collect();
    match median(first) {
        Some(ms) => println!("{name:<8} first picture {ms:.0} ms ({})", each.join(" ")),
        None => println!("{name:<8} no first picture was recorded"),
    }
    for run in runs.iter().filter(|run| run.report.seconds > 0.) {
        let Report {
            seconds,
            frames,
            gap,
            draw,
            present,
            ..
        } = &run.report;
        let report = &run.report;
        println!(
            "         {seconds:.1} s at {:.0} px/s, {:.1} fps, {} chapters, at most {} tiles",
            report.speed,
            *frames as f64 / seconds,
            report.chapters,
            report.tiles
        );
        println!(
            "         frame gap p50 {:.1} p99 {:.1} max {:.1} ms; over 20 ms: {}, over 33 ms: {}, over 50 ms: {}",
            gap.p50,
            gap.p99,
            gap.max,
            report.gaps_over_20,
            report.gaps_over_33,
            report.gaps_over_50
        );
        println!(
            "         draw p50 {:.1} p99 {:.1} max {:.1} ms; present p50 {:.1} p99 {:.1} max {:.1} ms",
            draw.p50, draw.p99, draw.max, present.p50, present.p99, present.max
        );
        println!(
            "         blank {:.2}% of the screen on average; {:.1}% of samples over a tenth",
            report.blank * 100.,
            report.blank_over_tenth * 100.
        );
        println!(
            "         first frames of the scroll up to {:.0} ms apart",
            report.start_gap
        );
        let Usage {
            settled_mb,
            scrolling_mb,
            peak_mb,
            resident_mb,
            cpu_percent,
        } = run.usage;
        match (settled_mb, scrolling_mb, peak_mb, resident_mb, cpu_percent) {
            (Some(settled), Some(scrolling), Some(peak), Some(resident), Some(cpu)) => println!(
                "         own memory {settled:.0} MB settled, {scrolling:.0} MB scrolling (peak {peak:.0}); \
                 {resident:.0} MB with shared libraries; CPU {cpu:.0}% of one core"
            ),
            _ => println!("         memory and CPU are not measured on this system"),
        }
    }
}

fn verdict(scenario: &Scenario, runs: &[Run]) -> Vec<Check> {
    let name = scenario.name;
    let at_most = |what: &str, value: Option<f64>, limit: f64, unit: &str| match value {
        Some(value) => Check {
            text: format!("{name}: {what} {value:.2}{unit} (limit {limit}{unit})"),
            pass: value <= limit,
        },
        None => Check {
            text: format!("{name}: {what} not measured on this system"),
            pass: true,
        },
    };
    let Some(run) = runs.first() else {
        return Vec::new();
    };
    let report = &run.report;
    match name {
        "startup" => {
            let first = median(
                runs.iter()
                    .filter_map(|run| run.report.first_picture_ms)
                    .collect(),
            );
            vec![Check {
                text: match first {
                    Some(ms) => format!(
                        "{name}: first picture {ms:.0} ms (limit {})",
                        budgets::FIRST_PICTURE_MS
                    ),
                    None => format!("{name}: no first picture"),
                },
                pass: first.is_some_and(|ms| ms <= budgets::FIRST_PICTURE_MS),
            }]
        }
        "warm" | "wheel" => vec![
            Check {
                text: format!(
                    "{name}: {} frame gaps over 33 ms (limit {})",
                    report.gaps_over_33,
                    budgets::LONG_GAPS
                ),
                pass: report.gaps_over_33 <= budgets::LONG_GAPS,
            },
            Check {
                text: format!(
                    "{name}: {} stalls over 50 ms (limit {})",
                    report.gaps_over_50,
                    budgets::STALLS
                ),
                // "At most the limit", which happens to be zero today.
                #[allow(clippy::absurd_extreme_comparisons)]
                pass: report.gaps_over_50 <= budgets::STALLS,
            },
            at_most(
                "blank screen",
                Some(report.blank * 100.),
                budgets::BLANK_SHARE * 100.,
                "%",
            ),
            at_most(
                "own memory while scrolling",
                run.usage.scrolling_mb,
                budgets::MEMORY_MB,
                " MB",
            ),
            at_most(
                "CPU while scrolling",
                run.usage.cpu_percent,
                budgets::CPU_PERCENT,
                "%",
            ),
        ],
        "fast" => vec![at_most(
            "blank screen",
            Some(report.blank * 100.),
            budgets::BLANK_SHARE_FAST * 100.,
            "%",
        )],
        // A cold disk is reported, not judged: the disk decides, not the app.
        _ => Vec::new(),
    }
}

/// The files a run can touch: the chapter it opens, two before and thirty
/// after it in reading order.
fn reachable_files(comic: &Path, chapter: &Path) -> Vec<PathBuf> {
    let mut siblings: Vec<PathBuf> = std::fs::read_dir(comic)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    siblings.sort_by(|a, b| natural_cmp(&file_name(a), &file_name(b)));
    match siblings.iter().position(|path| path == chapter) {
        Some(at) => siblings[at.saturating_sub(2)..(at + 31).min(siblings.len())]
            .iter()
            .flat_map(|path| files_under(path))
            .collect(),
        // A comic that is one archive, or a chapter nested deeper.
        None => files_under(chapter),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn files_under(path: &Path) -> Vec<PathBuf> {
    if !path.is_dir() {
        return vec![path.to_path_buf()];
    }
    let mut files = Vec::new();
    let mut pending = vec![path.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files
}

/// Reads every file once so the run starts from the disk cache.
fn warm(files: &[PathBuf]) {
    for path in files {
        if let Ok(mut file) = std::fs::File::open(path) {
            let _ = std::io::copy(&mut file, &mut std::io::sink());
        }
    }
}

/// Orders names by the numbers in them: `Chapter 9` before `Chapter 10`. Only
/// used to pick the files to warm, so it does not try to be the core's full
/// natural order (decimal chapters and the like).
fn natural_cmp(a: &str, b: &str) -> Ordering {
    fn number(chars: &mut Peekable<Chars>) -> u64 {
        let mut value = 0_u64;
        while let Some(digit) = chars.peek().and_then(|c| c.to_digit(10)) {
            value = value.saturating_mul(10).saturating_add(u64::from(digit));
            chars.next();
        }
        value
    }
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let order = number(&mut a).cmp(&number(&mut b));
                if order.is_ne() {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
                if order.is_ne() {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_sort_by_their_numbers() {
        let mut names = ["Chapter 10.cbz", "chapter 2.cbz", "Chapter 9.cbz", "Extra"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            ["chapter 2.cbz", "Chapter 9.cbz", "Chapter 10.cbz", "Extra"]
        );
    }

    #[test]
    fn the_adapter_line_names_the_graphics_api() {
        let line = "[INFO  gpui_renderer_wgpu::wgpu_context] Selected GPU adapter: \"Radeon (RADV)\" (Vulkan)";
        assert_eq!(adapter_of(line), Some("\"Radeon (RADV)\" (Vulkan)"));
        assert_eq!(adapter_of("BENCH scroll_start"), None);
        assert!(is_vulkan("\"Radeon (RADV)\" (Vulkan)"));
        assert!(!is_vulkan("\"Mesa Intel(R) UHD\" (Gl)"));
    }

    #[test]
    fn usage_splits_samples_at_the_scroll() {
        let base = Instant::now();
        let at = |ms: u64| base + Duration::from_millis(ms);
        let sample = |mb: u64, cpu_ms: u64| Sample {
            rss_kb: (mb + 100) * 1024,
            anon_kb: mb * 1024,
            gpu_kb: 0,
            cpu_ms,
        };
        let samples = [
            (at(0), sample(100, 0)),
            (at(250), sample(200, 0)),
            (at(500), sample(200, 0)),
            (at(750), sample(200, 100)),
            (at(1000), sample(300, 100)),
            (at(2000), sample(400, 600)),
            (at(3000), sample(900, 900)),
        ];
        let usage = usage(&samples, Some(at(900)), Some(at(2500)));
        assert_eq!(usage.settled_mb, Some(200.));
        assert_eq!(usage.scrolling_mb, Some(350.));
        assert_eq!(usage.peak_mb, Some(400.));
        assert_eq!(usage.resident_mb, Some(450.));
        // 500 ms of CPU in one second of wall time.
        assert_eq!(usage.cpu_percent, Some(50.));
        assert_eq!(super::usage(&samples, None, None), Usage::default());
    }

    #[test]
    fn a_run_over_budget_fails_its_check() {
        let run = |blank: f64, gaps: usize| Run {
            report: Report {
                seconds: 12.,
                blank,
                gaps_over_33: gaps,
                ..Report::default()
            },
            usage: Usage {
                scrolling_mb: Some(200.),
                cpu_percent: Some(43.),
                ..Usage::default()
            },
            adapter: None,
        };
        let warm = &SCENARIOS[1];
        assert!(
            verdict(warm, &[run(0.001, 0)])
                .iter()
                .all(|check| check.pass)
        );
        let failed: Vec<bool> = verdict(warm, &[run(0.02, 5)])
            .iter()
            .map(|check| check.pass)
            .collect();
        assert_eq!(failed, [false, true, false, true, true]);
        // Without readings, memory and CPU pass as "not measured".
        let blind = Run {
            report: Report {
                seconds: 12.,
                ..Report::default()
            },
            usage: Usage::default(),
            adapter: None,
        };
        assert!(verdict(warm, &[blind]).iter().all(|check| check.pass));
    }

    #[test]
    fn startup_is_judged_on_the_median() {
        let run = |ms: f64| Run {
            report: Report {
                first_picture_ms: Some(ms),
                ..Report::default()
            },
            usage: Usage::default(),
            adapter: None,
        };
        let startup = &SCENARIOS[0];
        assert!(verdict(startup, &[run(900.), run(260.), run(270.)])[0].pass);
        assert!(!verdict(startup, &[run(900.), run(800.), run(270.)])[0].pass);
    }
}
