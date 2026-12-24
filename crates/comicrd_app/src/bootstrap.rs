//! From the command line to a window with something in it.

use std::{process::exit, sync::Arc};

use comicrd_core::{ComicRdCore, OpenChapterPayload};
use gpui_kit::{prelude::*, *};

use crate::{
    cli::{Options, Page},
    features::reader,
    nav::{Navigate as _, Route},
    page,
    platform::{graphics, log, memory, notify, window_state},
    prefs::LibraryTab,
    services::{Services, ServicesExt as _, update::Updates},
    shell::{self, Shell},
};
use window_state::WindowState;

const TITLE: &str = "ComicRD";
const APP_ID: &str = "comicrd";

pub fn run(options: Options) {
    memory::return_large_buffers_to_system();
    log::init(&options.data_dir());
    let (core, start) = prepare(&options).unwrap_or_else(|error| {
        ::log::error!("{error}");
        exit(1);
    });
    gpui_kit::application()
        .with_assets(comicrd_ui::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            comicrd_ui::init(cx);
            Services::init(Arc::clone(&core), cx);
            Services::follow_library(cx);
            page::bind_keys(cx);
            reader::bind_keys(cx);
            shell::bind_keys(cx);
            if let Some(zoom) = options.zoom {
                cx.update_prefs(|prefs| prefs.zoom = zoom.clamp(0.2, 1.5));
            }
            #[cfg(feature = "bench")]
            if options.bench.is_some() {
                cx.update_prefs(crate::bench::set_prefs);
            }
            go_to_start(&options, start, cx);
            quit_with_the_window(cx);
            notify::identify(cx);
            if let Some(version) = options.as_version.clone() {
                let updates = cx.services().updates.clone();
                updates.update(cx, |updates, _| updates.pose_as(version));
            }
            if notify::ANNOUNCES_RELEASES && options.bench.is_none() {
                Updates::announce_new_release(cx);
            }
            open_window(options, &core, cx);
        });
}

/// Opens the core and, when asked for, the chapter to start with.
fn prepare(options: &Options) -> Result<(Arc<ComicRdCore>, Option<i64>), String> {
    let core = Arc::new(ComicRdCore::open(options.data_dir())?);
    if let Some(library) = &options.library {
        let folder = std::path::absolute(library)
            .map_err(|error| format!("{library}: {error}"))?
            .to_string_lossy()
            .into_owned();
        core.set_setting(
            "library_source_input",
            &serde_json::json!(folder).to_string(),
        )?;
        core.add_library(&folder)?;
    }
    let chapter = match (&options.comic, &options.chapter) {
        (Some(comic), Some(chapter)) => {
            Some(core.open_chapter_for_reading(OpenChapterPayload {
                comic_source_path: comic.clone(),
                chapter_source_path: chapter.clone(),
            })?)
        }
        _ => None,
    };
    Ok((core, chapter))
}

fn go_to_start(options: &Options, chapter: Option<i64>, cx: &mut App) {
    if let Some(chapter) = chapter {
        cx.go(Route::Reader(chapter));
        return;
    }
    if let Some(comic) = &options.comic {
        cx.go(Route::Comic(comic.clone()));
        return;
    }
    let tab = match options.page {
        None => return,
        Some(Page::Settings) => {
            cx.go(Route::Settings);
            return;
        }
        Some(Page::Library) => LibraryTab::Library,
        Some(Page::History) => LibraryTab::History,
        Some(Page::Favorites) => LibraryTab::Favorites,
    };
    cx.update_prefs(|prefs| prefs.library_tab = tab);
}

pub(crate) fn quit_with_the_window(cx: &App) {
    // The system can end the app without closing its window: when it shuts
    // down or the user logs out, and from the app's menu on macOS.
    cx.on_app_quit(|cx| {
        for window in cx.windows() {
            shell::before_closing(window, cx);
        }
        Services::close(cx);
        async {}
    })
    .detach();
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            Services::close(cx);
            cx.quit();
        }
    })
    .detach();
}

/// The displays there are now, the main one first: a window whose display is
/// gone opens there.
fn displays(cx: &App) -> Vec<Bounds<Pixels>> {
    cx.primary_display()
        .into_iter()
        .chain(cx.displays())
        .map(|display| display.bounds())
        .collect()
}

fn open_window(options: Options, core: &ComicRdCore, cx: &mut App) {
    // The benchmark always measures the same window; otherwise the window
    // opens the way it was left.
    let remember = options.bench.is_none();
    let stored = remember
        .then(|| core.get_setting(window_state::SETTING).ok().flatten())
        .flatten()
        .and_then(|state| WindowState::from_json(&state));
    let bounds = stored
        .and_then(|state| state.window_bounds(&displays(cx)))
        .unwrap_or_else(|| {
            #[cfg(feature = "bench")]
            let measured = crate::bench::WINDOW;
            #[cfg(not(feature = "bench"))]
            let measured = window_state::DEFAULT_SIZE;
            let (width, height) = if remember {
                window_state::DEFAULT_SIZE
            } else {
                measured
            };
            WindowBounds::Windowed(Bounds::centered(None, size(px(width), px(height)), cx))
        });
    let window = WindowOptions {
        window_bounds: Some(bounds),
        window_min_size: Some(size(
            px(window_state::MIN_SIZE.0),
            px(window_state::MIN_SIZE.1),
        )),
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            ..Default::default()
        }),
        app_id: Some(APP_ID.into()),
        // GPUI draws a window that is not the active one at 30 fps. Fine for
        // reading, but a measurement must not depend on where the focus is.
        #[cfg(feature = "bench")]
        inactive_frame_interval: WindowOptions::default()
            .inactive_frame_interval
            .filter(|_| options.bench.is_none()),
        ..Default::default()
    };
    gpui_kit::open_window(window, cx, move |window, cx| {
        let shell = cx.new(|cx| Shell::new(stored, remember, window, cx));
        let maximize = stored.is_some_and(|state| state.maximized);
        window.on_next_frame(move |window, _| {
            graphics::report(window);
            // Linux opens the window plain whatever it is asked for; where the
            // system already maximised it, nothing is done. After the first
            // frame, because a window that is not on screen yet cannot be
            // maximised everywhere.
            if maximize && !window.is_maximized() {
                window.zoom_window();
            }
        });
        let closing = shell.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            closing
                .update(cx, |shell, cx| shell.before_closing(window, cx))
                .ok();
            true
        });
        #[cfg(feature = "bench")]
        if let Some(bench) = options.bench
            && let Some(reader) = shell.read(cx).reader()
        {
            let session = reader.read(cx).session().clone();
            crate::bench::run(bench, session, window, cx);
        }
        shell
    })
    .detach_and_log_err(cx);
}
