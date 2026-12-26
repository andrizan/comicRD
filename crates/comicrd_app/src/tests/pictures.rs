//! The pictures in `docs/screenshots`, which the README and the site show.
//!
//! They are the real app on a sample library with drawn pages, rendered to
//! memory: no window opens. After a change to a screen:
//!
//! ```text
//! cargo test -p comicrd_app pictures -- --ignored
//! ```
//!
//! The path of the library can be read in them. It is a temporary folder unless
//! `COMICRD_PICTURE_LIBRARY` names another, which must not exist yet and is
//! gone afterwards.

use std::{
    fs::{self, File, FileTimes},
    io::{BufWriter, Write as _},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use comicrd_core::{ComicRdCore, OpenChapterPayload, SavePageBookmarkPayload, SaveProgressPayload};
use comicrd_ui::Style;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, HeadlessAppContext, WindowBounds,
    WindowOptions, point, px, size, test::TestWindowExt as _,
};
use image::{
    DynamicImage, Rgb, RgbImage,
    codecs::{
        jpeg::JpegEncoder,
        png::{CompressionType, FilterType, PngEncoder},
    },
};
use zip::{ZipWriter, write::SimpleFileOptions};

use super::support::text;
use crate::{
    features::reader,
    nav::{Navigate as _, Route},
    page,
    prefs::{Appearance, ChapterSort},
    services::{Services, ServicesExt as _, model::SortDir},
    shell::{self, Shell},
};

const SIZE: (f32, f32) = (1440., 900.);

/// The comic whose page and chapters are shown.
const FEATURED: &str = "Twilight Keeper";
const FEATURED_INFO: &str = "\
<Writer>Mara Ilsen</Writer><Penciller>Tomas Vey</Penciller>
<Publisher>Harbor Press</Publisher><Year>2025</Year>
<Summary>A lighthouse keeper writes letters to a town that stopped answering. \
Each chapter opens one of them: the storm, the ferry, the night the light went out.</Summary>";

struct Comic {
    title: &'static str,
    genres: &'static str,
    chapters: usize,
    /// Read from the first one on.
    read: usize,
    favorite: bool,
    /// How long ago its folder changed.
    days: u64,
}

const fn comic(
    title: &'static str,
    genres: &'static str,
    (chapters, read): (usize, usize),
    favorite: bool,
    days: u64,
) -> Comic {
    Comic {
        title,
        genres,
        chapters,
        read,
        favorite,
        days,
    }
}

const COMICS: [Comic; 12] = [
    comic(FEATURED, "Drama, Mystery", (30, 26), true, 3),
    comic(
        "City Beneath the Rain",
        "Mystery, Slice of Life",
        (22, 3),
        false,
        4,
    ),
    comic(
        "Full Moon Recipe",
        "Comedy, Slice of Life",
        (24, 20),
        true,
        11,
    ),
    comic("Paper Ocean", "Adventure, Drama", (18, 0), false, 0),
    comic(
        "Last Day at Station 9",
        "Sci-Fi, Drama",
        (12, 10),
        false,
        15,
    ),
    comic("Coffee Knight", "", (45, 0), false, 23),
    comic("Song of the Iron Forest", "", (16, 6), true, 7),
    comic("Child of the Sea", "", (9, 0), false, 0),
    comic("Umbrella Detective", "", (31, 13), false, 9),
    comic("Message from Orbit", "", (27, 0), false, 31),
    comic("Cat Atlas and Every Rooftop in Town", "", (12, 0), true, 40),
    comic("Second Autumn", "", (20, 9), false, 52),
];

/// The chapters that have a name.
const NAMES: [(&str, usize, &str); 13] = [
    (FEATURED, 23, "Guest from Across"),
    (FEATURED, 24, "Fog"),
    (FEATURED, 25, "Morning Bell"),
    (FEATURED, 26, "Back to the Pier"),
    (FEATURED, 27, "The Door Never Opened"),
    (FEATURED, 28, "Nameless Sea"),
    (FEATURED, 29, "The Late Letter"),
    (FEATURED, 30, "Lighthouse"),
    ("City Beneath the Rain", 4, "Puddles"),
    ("Full Moon Recipe", 21, "Secret Spice"),
    ("Last Day at Station 9", 11, "Empty Platform"),
    ("Song of the Iron Forest", 7, "Rusted Gate"),
    ("Umbrella Detective", 14, "Rain Out of Season"),
];

/// What was being read, the oldest first: comic, chapter, page (from 0), and
/// how many pages that chapter has.
const READING: [(&str, usize, i64, usize); 6] = [
    ("Umbrella Detective", 14, 17, 29),
    ("Song of the Iron Forest", 7, 7, 31),
    ("Last Day at Station 9", 11, 23, 24),
    ("Full Moon Recipe", 21, 19, 24),
    ("City Beneath the Rain", 4, 2, 22),
    (FEATURED, 27, 15, 24),
];

#[test]
#[ignore = "writes docs/screenshots"]
fn pictures_of_the_documentation() {
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/screenshots");
    let temp = tempfile::tempdir().expect("a temporary folder");
    let folder = std::env::var_os("COMICRD_PICTURE_LIBRARY")
        .map_or_else(|| temp.path().join("Comics"), PathBuf::from);
    let library = SampleLibrary::build(folder);

    let core = library.lived_in(&temp.path().join("data"));
    let mut app = Stage::open(&core, Appearance::Light);
    app.photograph(&out.join("library.png"));
    app.go(Route::Comic(library.comic(FEATURED)));
    app.photograph(&out.join("comic.png"));
    app.click("continue");
    app.click("display");
    app.photograph(&out.join("reader.png"));
    // Closes the panel, then goes on to the next chapter and back up to where
    // the two meet.
    app.press("escape");
    app.press("right");
    app.scroll_reader(-250.);
    app.photograph(&out.join("chapter-break.png"));
    drop(app);

    let mut app = Stage::open(&core, Appearance::Dark);
    app.photograph(&out.join("dark.png"));
    drop(app);

    let mut app = Stage::open(&core, Appearance::Dark);
    app.cx
        .update(|cx| cx.update_prefs(|prefs| prefs.style = Style::Graphite));
    app.photograph(&out.join("graphite.png"));
    app.go(Route::Comic(library.comic(FEATURED)));
    app.photograph(&out.join("graphite-comic.png"));
    app.click("continue");
    app.click("chapters");
    app.photograph(&out.join("graphite-reader.png"));
    app.press("escape");
    app.press("right");
    app.scroll_reader(-250.);
    app.photograph(&out.join("graphite-chapter-break.png"));
    drop(app);

    let empty = Arc::new(ComicRdCore::open(temp.path().join("empty")).expect("the core"));
    let mut app = Stage::open(&empty, Appearance::Light);
    app.photograph(&out.join("welcome.png"));
    app.cx.update(|cx| {
        cx.update_prefs(|prefs| {
            prefs.style = Style::Graphite;
            prefs.appearance = Appearance::Dark;
        });
    });
    app.photograph(&out.join("graphite-welcome.png"));
}

/// The app in a window that exists in memory only.
struct Stage {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    shell: Entity<Shell>,
}

impl Stage {
    fn open(core: &Arc<ComicRdCore>, appearance: Appearance) -> Self {
        let mut cx = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_text_system(),
            Arc::new(comicrd_ui::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        let core = Arc::clone(core);
        cx.update(|cx| {
            gpui_kit::init(cx);
            comicrd_ui::init(cx);
            Services::init(core, cx);
            page::bind_keys(cx);
            reader::bind_keys(cx);
            shell::bind_keys(cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            cx.update_prefs(|prefs| {
                prefs.appearance = appearance;
                prefs.unlimited_scroll = true;
                prefs.page_gap = 12.;
                prefs.chapter_sort = (ChapterSort::Number, SortDir::Desc);
            });
        });
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size: size(px(SIZE.0), px(SIZE.1)),
            })),
            ..Default::default()
        };
        let opening = cx.update(|cx| {
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Shell::new(None, false, window, cx))
            })
        });
        cx.run_until_parked();
        let (window, shell) = cx
            .foreground_executor()
            .block_test(opening)
            .expect("a window");
        Self { cx, window, shell }
    }

    /// Lets loading, decoding and animations finish, frame by frame.
    fn settle(&mut self) {
        for _ in 0..40 {
            self.cx.advance_clock(Duration::from_millis(50));
            self.cx.run_until_parked();
            self.cx
                .update_window(self.window, |_, window, cx| {
                    window.simulate_next_frame(cx);
                    window.render_frame(cx);
                })
                .expect("the window");
        }
    }

    fn go(&mut self, route: Route) {
        self.settle();
        self.cx.update(|cx| cx.go(route));
    }

    fn click(&mut self, id: &'static str) {
        self.settle();
        self.cx
            .update_window(self.window, |_, window, cx| window.click(id, cx))
            .expect("the window");
    }

    fn press(&mut self, key: &str) {
        self.settle();
        self.cx
            .update_window(self.window, |_, window, cx| window.press(key, cx))
            .expect("the window");
    }

    fn scroll_reader(&mut self, distance: f32) {
        self.settle();
        let shell = self.shell.clone();
        self.cx.update(|cx| {
            let reader = shell.read(cx).reader().expect("the reader");
            let session = reader.read(cx).session().clone();
            session.update(cx, |session, cx| session.scroll_by(distance, cx));
        });
    }

    fn photograph(&mut self, path: &Path) {
        self.settle();
        let picture = self.cx.capture_screenshot(self.window).expect("a picture");
        let file = BufWriter::new(File::create(path).expect("the picture's file"));
        DynamicImage::ImageRgba8(picture)
            .to_rgb8()
            .write_with_encoder(PngEncoder::new_with_quality(
                file,
                CompressionType::Best,
                FilterType::Adaptive,
            ))
            .expect("a written picture");
    }
}

/// The sample library on disk, gone when dropped.
struct SampleLibrary {
    folder: PathBuf,
}

impl Drop for SampleLibrary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl SampleLibrary {
    fn build(folder: PathBuf) -> Self {
        // Not `create_dir_all`: it accepts a folder that is there already, and
        // this one is deleted in the end.
        fs::create_dir(&folder).expect("a folder that does not exist yet");
        let library = Self { folder };
        let pages = [page_art(0), page_art(1), page_art(2)];
        for (at, comic) in COMICS.iter().enumerate() {
            let folder = library.folder.join(comic.title);
            fs::create_dir(&folder).expect("a comic folder");
            let cover = cover_art(at);
            for number in 1..=comic.chapters {
                let path = library.chapter(comic.title, number);
                let first = (number == 1).then_some(&cover);
                write_chapter(&path, first, &pages, pages_in(comic, number));
                // The two newest chapters are of today, the others came weekly.
                let weeks = (comic.chapters - number).saturating_sub(1) as u64;
                set_age(&path, weeks * 7);
            }
            if !comic.genres.is_empty() {
                let more = if comic.title == FEATURED {
                    FEATURED_INFO
                } else {
                    ""
                };
                let info = format!(
                    "<ComicInfo><Genre>{}</Genre>{more}</ComicInfo>",
                    comic.genres
                );
                fs::write(folder.join("ComicInfo.xml"), info).expect("a ComicInfo.xml");
            }
            set_age(&folder, comic.days);
        }
        library
    }

    fn comic(&self, title: &str) -> String {
        text(&self.folder.join(title))
    }

    fn chapter(&self, comic: &str, number: usize) -> PathBuf {
        let name = NAMES
            .iter()
            .find(|(title, chapter, _)| (*title, *chapter) == (comic, number))
            .map_or(String::new(), |(_, _, name)| format!(" - {name}"));
        self.folder
            .join(comic)
            .join(format!("Chapter {number}{name}.cbz"))
    }

    /// The core on this library, with chapters read, bookmarked and favored.
    fn lived_in(&self, data: &Path) -> Arc<ComicRdCore> {
        let core = ComicRdCore::open(data).expect("the core");
        let folder = serde_json::json!(text(&self.folder)).to_string();
        core.set_setting("library_source_input", &folder)
            .expect("the library setting");
        core.add_library(&text(&self.folder)).expect("the library");
        core.scan_libraries().expect("a scan");
        for comic in &COMICS {
            let path = self.comic(comic.title);
            let read = (1..=comic.read)
                .map(|number| text(&self.chapter(comic.title, number)))
                .collect::<Vec<_>>();
            core.set_chapters_read(&path, &read, true)
                .expect("chapters marked as read");
            if comic.favorite {
                core.add_favorite(&path).expect("a favorite");
            }
        }
        for (comic, number, page, pages) in READING {
            // The history is ordered by the second something was read in.
            std::thread::sleep(Duration::from_millis(1100));
            let chapter = core
                .open_chapter_for_reading(OpenChapterPayload {
                    comic_source_path: self.comic(comic),
                    chapter_source_path: text(&self.chapter(comic, number)),
                })
                .expect("a chapter");
            core.save_progress(SaveProgressPayload {
                chapter_id: chapter,
                last_page: page,
                total_pages: pages as i64,
                is_read: page + 1 == pages as i64,
            })
            .expect("progress");
            if comic == FEATURED {
                for page in [4, 15, 20] {
                    core.add_page_bookmark(SavePageBookmarkPayload {
                        chapter_id: chapter,
                        page,
                        note: None,
                    })
                    .expect("a bookmark");
                }
            }
        }
        Arc::new(core)
    }
}

fn pages_in(comic: &Comic, number: usize) -> usize {
    let reading = READING
        .iter()
        .find(|(title, chapter, ..)| (*title, *chapter) == (comic.title, number));
    match reading {
        Some((.., pages)) => *pages,
        None if comic.title == FEATURED => 26 + (number * 7) % 13,
        // Nobody sees how many these have.
        None => 2,
    }
}

fn write_chapter(path: &Path, cover: Option<&Vec<u8>>, art: &[Vec<u8>], pages: usize) {
    let mut archive = ZipWriter::new(File::create(path).expect("a chapter"));
    for (at, page) in cover
        .into_iter()
        .chain(art.iter().cycle())
        .take(pages)
        .enumerate()
    {
        archive
            .start_file(
                format!("{:03}.jpg", at + 1),
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )
            .expect("a page");
        archive.write_all(page).expect("a page's picture");
    }
    archive.finish().expect("a chapter");
}

fn set_age(path: &Path, days: u64) {
    let then = SystemTime::now() - Duration::from_secs(days * 86_400);
    fs::set_times(path, FileTimes::new().set_modified(then)).expect("a modified time");
}

// --- the drawings ---------------------------------------------------------

type Color = [f32; 3];

const PALETTE: [(u32, u32); 10] = [
    (0x8b7bff, 0x3d3564),
    (0x5ec2d6, 0x24506b),
    (0xffc37a, 0xc2543b),
    (0x9ad6b8, 0x2e6b5a),
    (0xff9eb5, 0x7a3a6b),
    (0xc8b27a, 0x5b4630),
    (0x7ba3ff, 0x2b3f8f),
    (0x6ec7d9, 0x2a7a8f),
    (0xb3a6ff, 0x5b4bc4),
    (0xf2a07b, 0x8c3b3b),
];

fn color(hex: u32) -> Color {
    [16, 8, 0].map(|shift| (hex >> shift & 0xff) as f32)
}

fn mix(from: Color, to: Color, part: f32) -> Color {
    let part = part.clamp(0., 1.);
    std::array::from_fn(|at| from[at] + (to[at] - from[at]) * part)
}

/// Draws a white disc over `under`, soft at its edge.
fn disc(under: Color, distance: f32, radius: f32, strength: f32) -> Color {
    let inside = (radius - distance + 0.5).clamp(0., 1.);
    mix(under, [255.; 3], inside * strength)
}

fn jpeg(width: u32, height: u32, at: impl Fn(f32, f32) -> Color) -> Vec<u8> {
    let picture = RgbImage::from_fn(width, height, |x, y| {
        Rgb(at(x as f32 + 0.5, y as f32 + 0.5).map(|value| value.round() as u8))
    });
    let mut bytes = Vec::new();
    picture
        .write_with_encoder(JpegEncoder::new_with_quality(&mut bytes, 92))
        .expect("a picture");
    bytes
}

/// A slanted gradient with a moon, darker towards the bottom.
fn cover_art(seed: usize) -> Vec<u8> {
    let (w, h) = (600., 900.);
    let (from, to) = PALETTE[seed % PALETTE.len()];
    let (from, to) = (color(from), color(to));
    let moon = (
        w * (0.24 + (seed * 17 % 52) as f32 / 100.),
        h * (0.16 + (seed * 23 % 26) as f32 / 100.),
    );
    jpeg(w as u32, h as u32, |x, y| {
        let along = if seed.is_multiple_of(2) { x } else { w - x };
        let sky = mix(from, to, (along * w + y * h) / (w * w + h * h));
        let sky = disc(sky, (x - moon.0).hypot(y - moon.1), w * 0.11, 0.55);
        mix(sky, color(0x140f23), (y / h - 0.45) / 0.55 * 0.4)
    })
}

/// A page of framed panels, each a gradient with a moon.
fn page_art(seed: usize) -> Vec<u8> {
    /// Drawn larger than the screen shows them, like a scanned page.
    const SCALE: f32 = 1.5;
    const FRAME: f32 = 3.;
    let panels: &[[f32; 4]] = match seed {
        0 => &[
            [40., 40., 820., 520.],
            [40., 600., 400., 660.],
            [480., 600., 380., 300.],
            [480., 940., 380., 320.],
        ],
        1 => &[
            [40., 40., 400., 600.],
            [480., 40., 380., 600.],
            [40., 680., 820., 580.],
        ],
        _ => &[
            [40., 40., 820., 380.],
            [40., 460., 260., 800.],
            [340., 460., 520., 380.],
            [340., 880., 520., 380.],
        ],
    };
    jpeg(
        (900. * SCALE) as u32,
        (1300. * SCALE) as u32,
        |x, y| -> Color {
            let (x, y) = (x / SCALE, y / SCALE);
            for (at, [left, top, w, h]) in panels.iter().enumerate() {
                let (x, y) = (x - left, y - top);
                // How far inside the panel, counted from its nearest side.
                let depth = x.min(w - x).min(y).min(h - y);
                if depth < -FRAME {
                    continue;
                }
                if depth < FRAME {
                    return color(0x17141f);
                }
                let (from, to) = PALETTE[(seed * 3 + at) % PALETTE.len()];
                let sky = mix(color(from), color(to), (x * w + y * h) / (w * w + h * h));
                let distance = (x - w * 0.7).hypot(y - h * 0.3);
                return disc(sky, distance, w.min(*h) * 0.18, 0.6);
            }
            color(0xf5f2ea)
        },
    )
}
