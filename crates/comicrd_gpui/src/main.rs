//! Prototype: the ComicRD reader on GPUI Kit + GPUI Fast.
//!
//! Uses the same Rust core as the Flutter app but its own data folder, so it
//! never touches the app's database.

mod bench;
mod picker;
mod reader;
mod strip;

use std::{path::PathBuf, process::exit, sync::Arc};

use bench::Bench;
use comicrd_core::{ComicRdCore, OpenChapterPayload};
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{prelude::*, *};
use picker::{Picker, PickerEvent};
use reader::{Reader, ReaderEvent};

const USAGE: &str = "\
comicrd-gpui [options]

  --library DIR   library folder (remembered)
  --comic DIR     open this comic...
  --chapter PATH  ...at this chapter
  --zoom N        reader zoom, 0.2 to 1.5 (default 0.7)
  --data-dir DIR  where the prototype keeps its database
  --bench FILE    scroll the opened chapter, write frame times to FILE, quit
  --seconds N     how long to scroll (default 30)
  --speed N       pixels per second (default 12000)";

struct Options {
    library: Option<PathBuf>,
    comic: Option<PathBuf>,
    chapter: Option<PathBuf>,
    zoom: f32,
    data_dir: PathBuf,
    bench: Option<Bench>,
}

fn default_data_dir() -> PathBuf {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let base = if cfg!(target_os = "windows") {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share")))
    };
    base.unwrap_or_else(std::env::temp_dir)
        .join("comicrd-gpui-prototype")
}

fn parse_options() -> Result<Options, String> {
    let mut options = Options {
        library: None,
        comic: None,
        chapter: None,
        zoom: 0.7,
        data_dir: default_data_dir(),
        bench: None,
    };
    let (mut out, mut seconds, mut speed) = (None, 30, 12000.);
    let mut args = std::env::args_os().skip(1);
    while let Some(name) = args.next() {
        let name = name.to_string_lossy().into_owned();
        if name == "--help" || name == "-h" {
            println!("{USAGE}");
            exit(0);
        }
        let value = args.next().ok_or_else(|| format!("{name} needs a value"))?;
        let number = || -> Result<f32, String> {
            let text = value.to_string_lossy();
            text.parse()
                .map_err(|_| format!("{name}: not a number: {text}"))
        };
        match name.as_str() {
            "--library" => options.library = Some(value.into()),
            "--comic" => options.comic = Some(value.into()),
            "--chapter" => options.chapter = Some(value.into()),
            "--zoom" => options.zoom = number()?,
            "--data-dir" => options.data_dir = value.into(),
            "--bench" => out = Some(PathBuf::from(value)),
            "--seconds" => seconds = number()? as u64,
            "--speed" => speed = number()?,
            _ => return Err(format!("unknown option {name}")),
        }
    }
    options.bench = out.map(|out| Bench {
        out,
        seconds,
        speed,
    });
    if options.bench.is_some() && options.chapter.is_none() {
        return Err("--bench needs --comic and --chapter".to_string());
    }
    if options.chapter.is_some() != options.comic.is_some() {
        return Err("--comic and --chapter go together".to_string());
    }
    Ok(options)
}

/// The window: the picker, or the reader on top of it.
struct Shell {
    core: Arc<ComicRdCore>,
    zoom: f32,
    picker: Entity<Picker>,
    reader: Option<Entity<Reader>>,
}

impl Shell {
    fn new(core: Arc<ComicRdCore>, zoom: f32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| Picker::new(core.clone(), window, cx));
        cx.subscribe_in(&picker, window, |this, _, event, window, cx| {
            let PickerEvent::Open(chapter) = event;
            this.read(*chapter, window, cx);
        })
        .detach();
        Self {
            core,
            zoom,
            picker,
            reader: None,
        }
    }

    fn read(&mut self, chapter: i64, window: &mut Window, cx: &mut Context<Self>) -> Entity<Reader> {
        let (core, zoom) = (self.core.clone(), self.zoom);
        let reader = cx.new(|cx| Reader::new(core, chapter, zoom, cx));
        cx.subscribe(&reader, |this, _, ReaderEvent::Close, cx| {
            this.reader = None;
            this.picker.update(cx, |picker, cx| picker.refresh(cx));
            cx.notify();
        })
        .detach();
        reader.focus_handle(cx).focus(window, cx);
        self.reader = Some(reader.clone());
        cx.notify();
        reader
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().map(|this| match &self.reader {
            Some(reader) => this.child(reader.clone()),
            None => this.child(self.picker.clone()),
        })
    }
}

/// Opens the core and, when asked for, the chapter to start with.
fn prepare(options: &Options) -> Result<(Arc<ComicRdCore>, Option<i64>), String> {
    let core = Arc::new(ComicRdCore::open(&options.data_dir)?);
    if let Some(library) = &options.library {
        let value = serde_json::json!(library.to_string_lossy()).to_string();
        core.set_setting("library_source_input", &value)?;
    }
    let chapter = match (&options.comic, &options.chapter) {
        (Some(comic), Some(chapter)) => Some(core.open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: comic.to_string_lossy().into_owned(),
            chapter_source_path: chapter.to_string_lossy().into_owned(),
        })?),
        _ => None,
    };
    Ok((core, chapter))
}

/// The app's allocator setting (`comicrd_bridge::malloc`, which explains it):
/// page-sized buffers go back to the system when freed. Without it, scrolling
/// kept about 170 MB more resident.
fn return_large_buffers_to_system() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: mallopt only sets a malloc parameter and may be called any time.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 128 * 1024);
    }
}

fn main() {
    return_large_buffers_to_system();
    env_logger::init();
    let options = parse_options().unwrap_or_else(|error| {
        eprintln!("{error}\n\n{USAGE}");
        exit(2);
    });
    let (core, chapter) = prepare(&options).unwrap_or_else(|error| {
        eprintln!("{error}");
        exit(1);
    });

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            cx.on_app_quit({
                let core = core.clone();
                move |_| {
                    core.shutdown();
                    async {}
                }
            })
            .detach();
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1280.), px(720.)), cx);
            let window = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("ComicRD (GPUI prototype)".into()),
                    ..Default::default()
                }),
                app_id: Some("comicrd-gpui".into()),
                ..Default::default()
            };
            gpui_kit::open_window(window, cx, move |window, cx| {
                let shell = cx.new(|cx| Shell::new(core, options.zoom, window, cx));
                if let Some(chapter) = chapter {
                    let reader = shell.update(cx, |shell, cx| shell.read(chapter, window, cx));
                    if let Some(bench) = options.bench {
                        bench::run(bench, reader, window, cx);
                    }
                }
                shell
            })
            .detach_and_log_err(cx);
        });
}
