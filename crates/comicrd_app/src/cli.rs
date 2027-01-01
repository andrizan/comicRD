//! Command line options. Mostly for development: a library to try, a page to
//! start on, the benchmark.

use std::{path::PathBuf, process::exit};

use crate::platform::paths;

const USAGE: &str = "\
comicrd [options]

  --library DIR   library folder (remembered)
  --page NAME     start on: library, history, favorites or settings
  --comic DIR     start on this comic
  --chapter PATH  start reading this chapter of --comic
  --zoom N        reader zoom, 0.2 to 1.5 (remembered)
  --data-dir DIR  where the database, covers and logs are kept
  --as-version N  look for updates as if this were version N
  --bench FILE    scroll the chapter, write frame times to FILE, quit
  --seconds N     how long to scroll (default 30)
  --speed N       pixels per second (default 12000)
  --by NAME       what scrolls: touchpad (default) or wheel";

/// What `--bench` was asked to do.
#[derive(Clone, Debug, PartialEq)]
pub struct Bench {
    pub out: PathBuf,
    pub seconds: u64,
    /// Pixels per second.
    pub speed: f32,
    /// By the notches of a wheel, which the reader smooths, instead of by
    /// pixels.
    pub wheel: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Library,
    History,
    Favorites,
    Settings,
}

#[derive(Debug, Default, PartialEq)]
pub struct Options {
    pub library: Option<String>,
    pub page: Option<Page>,
    pub comic: Option<String>,
    pub chapter: Option<String>,
    pub zoom: Option<f32>,
    pub data_dir: Option<PathBuf>,
    /// To try the announcement of a new release before there is one.
    pub as_version: Option<String>,
    pub bench: Option<Bench>,
}

impl Options {
    /// The options this process was started with. Prints the usage and exits
    /// when asked to, or when they make no sense.
    pub fn from_env() -> Self {
        let args = std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned());
        match parse(args) {
            Ok(Some(options)) => options,
            Ok(None) => {
                println!("{USAGE}");
                exit(0);
            }
            Err(error) => {
                eprintln!("{error}\n\n{USAGE}");
                exit(2);
            }
        }
    }

    pub fn data_dir(&self) -> PathBuf {
        self.data_dir.clone().unwrap_or_else(paths::data_dir)
    }
}

/// `None` when the usage was asked for.
fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Options>, String> {
    let mut options = Options::default();
    let (mut out, mut seconds, mut speed, mut wheel) = (None, 30., 12_000., false);
    let mut args = args.into_iter();
    while let Some(name) = args.next() {
        if name == "--help" || name == "-h" {
            return Ok(None);
        }
        let value = args.next().ok_or_else(|| format!("{name} needs a value"))?;
        let number = || {
            value
                .parse::<f32>()
                .ok()
                .filter(|number| number.is_finite())
                .ok_or_else(|| format!("{name}: not a number: {value}"))
        };
        match name.as_str() {
            "--library" => options.library = Some(value),
            "--page" => {
                options.page = Some(match value.as_str() {
                    "library" => Page::Library,
                    "history" => Page::History,
                    "favorites" => Page::Favorites,
                    "settings" => Page::Settings,
                    _ => return Err(format!("--page: unknown page {value}")),
                });
            }
            "--comic" => options.comic = Some(value),
            "--chapter" => options.chapter = Some(value),
            "--zoom" => options.zoom = Some(number()?),
            "--data-dir" => options.data_dir = Some(value.into()),
            "--as-version" => options.as_version = Some(value),
            "--bench" => out = Some(PathBuf::from(value)),
            "--seconds" => seconds = number()?,
            "--speed" => speed = number()?,
            "--by" => {
                wheel = match value.as_str() {
                    "touchpad" => false,
                    "wheel" => true,
                    _ => return Err(format!("--by: unknown device {value}")),
                };
            }
            _ => return Err(format!("unknown option {name}")),
        }
    }
    options.bench = out.map(|out| Bench {
        out,
        seconds: seconds.max(0.) as u64,
        speed,
        wheel,
    });
    if options.bench.is_some() && !cfg!(feature = "bench") {
        return Err("--bench needs a build with `--features bench`".to_string());
    }
    if options.chapter.is_some() && options.comic.is_none() {
        return Err("--chapter needs --comic".to_string());
    }
    if options.bench.is_some() && options.chapter.is_none() {
        return Err("--bench needs --comic and --chapter".to_string());
    }
    Ok(Some(options))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(line: &str) -> Result<Option<Options>, String> {
        parse(line.split_whitespace().map(str::to_string))
    }

    #[test]
    fn a_page_to_start_on() {
        let options = of("--library /lib --page history --zoom 0.7")
            .unwrap()
            .unwrap();
        assert_eq!(options.library.as_deref(), Some("/lib"));
        assert_eq!(
            (options.page, options.zoom),
            (Some(Page::History), Some(0.7))
        );
        assert_eq!(of("").unwrap(), Some(Options::default()));
        let older = of("--as-version 2.0.0").unwrap().unwrap();
        assert_eq!(older.as_version.as_deref(), Some("2.0.0"));
        assert_eq!(of("--help").unwrap(), None);
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for line in [
            "--library",
            "--nonsense x",
            "--zoom big",
            "--zoom NaN",
            "--page nowhere",
            "--by foot",
            "--chapter /lib/A/1.cbz",
            "--bench out.json --comic /lib/A",
        ] {
            assert!(of(line).is_err(), "{line}");
        }
    }

    #[test]
    #[cfg(feature = "bench")]
    fn the_benchmark_has_its_own_defaults() {
        let bench = of("--comic /lib/A --chapter /lib/A/1.cbz --bench out.json --seconds 12")
            .unwrap()
            .unwrap()
            .bench
            .unwrap();
        assert_eq!((bench.seconds, bench.speed), (12, 12_000.));
        assert!(!bench.wheel);
    }
}
