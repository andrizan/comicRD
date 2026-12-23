//! `shot`: photographs a program's window without showing it on the desktop.
//!
//! The program runs in a KWin session of its own that renders to memory
//! (`kwin_wayland --virtual`), so nothing appears on screen and no window takes
//! the focus. Linux with KWin, D-Bus and ImageMagick only; it is a development
//! aid, not part of `check`.

use std::{
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const USAGE: &str = "shot --out FILE.png --title WINDOW_TITLE [--size 1440x900] [--scale 1] \
[--delay SECONDS] -- PROGRAM [ARGS...]";

/// Set for the copy of this program that runs inside the session.
const INNER: &str = "COMICRD_XTASK_SHOT_INNER";

struct Options {
    out: PathBuf,
    title: String,
    size: (u32, u32),
    scale: String,
    /// How long the program gets to settle once its window exists.
    delay: Duration,
    program: Vec<String>,
}

pub fn run(args: &[String]) -> Result<(), String> {
    let options = parse(args)?;
    if std::env::var_os(INNER).is_some() {
        return inside(&options);
    }
    if !cfg!(target_os = "linux") {
        return Err("shot needs Linux with KWin".to_string());
    }
    let _ = std::fs::remove_file(&options.out);
    let own = std::env::current_exe().map_err(|error| error.to_string())?;
    let inner = std::iter::once(own.to_string_lossy().into_owned())
        .chain(std::iter::once("shot".to_string()))
        .chain(args.iter().cloned())
        .map(|arg| quoted(&arg))
        .collect::<Vec<_>>()
        .join(" ");
    let status = Command::new("dbus-run-session")
        .args(["--", "kwin_wayland", "--virtual", "--xwayland"])
        .args(["--no-lockscreen", "--no-global-shortcuts"])
        .args(["--width", &options.size.0.to_string()])
        .args(["--height", &options.size.1.to_string()])
        .args(["--scale", &options.scale])
        .args(["--socket", &format!("comicrd-shot-{}", std::process::id())])
        .args(["--exit-with-session", &inner])
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env(INNER, "1")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| format!("cannot start a KWin session: {error}"))?;
    if options.out.is_file() {
        println!("{}", options.out.display());
        Ok(())
    } else {
        Err(format!("no picture was taken ({status})"))
    }
}

/// Inside the session: starts the program under Xwayland, whose windows can be
/// read one by one, and photographs its window once it has settled.
fn inside(options: &Options) -> Result<(), String> {
    let (program, args) = options
        .program
        .split_first()
        .expect("parse refuses an empty program");
    let mut child = Command::new(program)
        .args(args)
        .env_remove("WAYLAND_DISPLAY")
        .env_remove(INNER)
        .spawn()
        .map_err(|error| format!("cannot start {program}: {error}"))?;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut taken = false;
    while !taken && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(300));
        if let Some(id) = window_id(&options.title) {
            std::thread::sleep(options.delay);
            // By id: given a name it does not know exactly, `import` waits for
            // someone to click a window.
            taken = Command::new("import")
                .args(["-window", &id])
                .arg(&options.out)
                .status()
                .is_ok_and(|status| status.success());
        } else if child.try_wait().is_ok_and(|status| status.is_some()) {
            break;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    if taken {
        Ok(())
    } else {
        Err("the window never showed".to_string())
    }
}

/// The id of the first window whose title contains `title`.
fn window_id(title: &str) -> Option<String> {
    let output = Command::new("wmctrl").arg("-l").output().ok()?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find(|line| line.contains(title))
        .and_then(|line| line.split(' ').next())
        .map(str::to_string)
}

/// One argument of a command line the way Qt splits it.
fn quoted(arg: &str) -> String {
    format!("\"{}\"", arg.replace('"', "\"\"\""))
}

fn parse(args: &[String]) -> Result<Options, String> {
    let (own, program) = match args.iter().position(|arg| arg == "--") {
        Some(at) => (&args[..at], args[at + 1..].to_vec()),
        None => return Err(USAGE.to_string()),
    };
    let mut options = Options {
        out: PathBuf::new(),
        title: String::new(),
        size: (1440, 900),
        scale: "1".to_string(),
        delay: Duration::from_secs(3),
        program,
    };
    for pair in own.chunks(2) {
        let [name, value] = pair else {
            return Err(USAGE.to_string());
        };
        match name.as_str() {
            "--out" => {
                options.out =
                    std::path::absolute(value).map_err(|error| format!("{value}: {error}"))?;
            }
            "--title" => options.title.clone_from(value),
            "--size" => options.size = parse_size(value).ok_or(USAGE)?,
            "--scale" => options.scale.clone_from(value),
            "--delay" => {
                let seconds: f32 = value.parse().map_err(|_| USAGE)?;
                options.delay = Duration::try_from_secs_f32(seconds).map_err(|_| USAGE)?;
            }
            _ => return Err(USAGE.to_string()),
        }
    }
    if options.out.as_os_str().is_empty() || options.title.is_empty() || options.program.is_empty()
    {
        return Err(USAGE.to_string());
    }
    Ok(options)
}

fn parse_size(text: &str) -> Option<(u32, u32)> {
    let (width, height) = text.split_once('x')?;
    Some((width.parse().ok()?, height.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn options_end_at_the_double_dash() {
        let options = parse(&args(
            "--out a.png --title App --size 800x600 -- prog --out x",
        ))
        .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(options.size, (800, 600));
        assert_eq!(options.program, ["prog", "--out", "x"]);
        assert!(options.out.is_absolute());
    }

    #[test]
    fn what_is_missing_is_refused() {
        for text in [
            "--out a.png --title App",
            "--out a.png -- prog",
            "--title App -- prog",
            "--out a.png --title App --size 800 -- prog",
        ] {
            assert!(parse(&args(text)).is_err(), "{text}");
        }
    }
}
