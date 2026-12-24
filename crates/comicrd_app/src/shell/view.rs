//! The root view: decides what is on screen and keeps the pages alive that are
//! worth coming back to.

use comicrd_ui::{PaletteExt as _, TypeStyled as _, typography::FONT_FAMILY};
use gpui_kit::{prelude::*, *};

use super::sidebar::Sidebar;
use crate::{
    features::{
        comic::{store::ComicStore, view::ComicView},
        library::{store::LibraryStore, view::LibraryView},
        reader::view::ReaderView,
        settings::view::SettingsView,
    },
    i18n::Locale,
    nav::Route,
    page::ToggleFullscreen,
    platform::window_state::{self, LastSeen, WindowState},
    prefs::Appearance,
    services::{ServicesExt as _, events::AppEvent},
};

actions!(comicrd, [ToggleAppearance, ToggleLanguage]);

/// Comics kept with their list and scroll position, the last one shown first,
/// so that "back" shows them at once.
const KEPT_COMICS: usize = 3;

/// Keys that work on every page.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-t", ToggleAppearance, None),
        KeyBinding::new("ctrl-l", ToggleLanguage, None),
        KeyBinding::new("f11", ToggleFullscreen, None),
    ]);
}

struct ComicPage {
    path: String,
    store: Entity<ComicStore>,
    view: Entity<ComicView>,
}

pub struct Shell {
    library: Entity<LibraryStore>,
    sidebar: Entity<Sidebar>,
    library_page: Entity<LibraryView>,
    settings_page: Option<Entity<SettingsView>>,
    comics: Vec<ComicPage>,
    reader: Option<Entity<ReaderView>>,
    /// What is on screen; the navigator may already say something else.
    route: Route,
    last_seen: LastSeen,
    /// Store the window's size and state when it closes.
    remember_window: bool,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(
        stored: Option<WindowState>,
        remember_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let library = LibraryStore::new(cx);
        let nav = cx.services().nav.clone();
        let events = cx.services().events.clone();
        let subscriptions = vec![
            cx.observe_window_bounds(window, |this, window, _| this.last_seen.look(window)),
            cx.observe_in(&nav, window, Self::follow_nav),
            comicrd_ui::follow_system(window, cx),
            // What had the focus is gone (a panel that closed, a row that
            // scrolled away): the page's keys must go on working.
            cx.on_focus_lost(window, Self::focus_page),
            events.subscribe(cx, {
                let window = window.window_handle();
                move |_, event, cx| match event {
                    // Changed in the settings, or restored from a backup.
                    AppEvent::PrefsChanged(_) => apply_appearance(cx),
                    AppEvent::CloseRequested => cx.defer(move |cx| close_window(window, cx)),
                    _ => {}
                }
            }),
        ];
        apply_appearance(cx);
        let mut this = Self {
            sidebar: cx.new(|cx| Sidebar::new(library.clone(), cx)),
            library_page: cx.new(|cx| LibraryView::new(library.clone(), window, cx)),
            settings_page: None,
            comics: Vec::new(),
            reader: None,
            route: Route::Library,
            library,
            last_seen: LastSeen::new(stored),
            remember_window,
            _subscriptions: subscriptions,
        };
        this.show(nav.read(cx).route().clone(), window, cx);
        this
    }

    /// For the benchmark and the tests.
    #[cfg(any(test, feature = "bench"))]
    pub fn reader(&self) -> Option<&Entity<ReaderView>> {
        self.reader.as_ref()
    }

    fn follow_nav(
        &mut self,
        nav: Entity<crate::nav::Navigator>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let route = nav.read(cx).route().clone();
        // The reader can be led back to the chapter it was opened with, after
        // scrolling on into others: the same route, but a new session.
        let over = self
            .reader
            .as_ref()
            .is_some_and(|reader| reader.read(cx).is_over(cx));
        if route != self.route || over {
            self.show(route, window, cx);
        }
    }

    fn show(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(window, cx);
        match &route {
            Route::Library => self
                .library_page
                .update(cx, |page, cx| page.enter(window, cx)),
            Route::Settings => {
                let page = self
                    .settings_page
                    .get_or_insert_with(|| cx.new(|cx| SettingsView::new(window, cx)));
                page.update(cx, |page, cx| page.enter(window, cx));
            }
            Route::Comic(path) => self.show_comic(path, window, cx),
            Route::Reader(chapter) => {
                let reader = cx.new(|cx| ReaderView::new(*chapter, None, window, cx));
                reader.focus_handle(cx).focus(window, cx);
                self.reader = Some(reader);
            }
        }
        let reading = matches!(route, Route::Reader(_));
        self.library
            .update(cx, |library, cx| library.set_paused(reading, cx));
        self.route = route;
        cx.notify();
    }

    /// What was on screen steps back.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.route {
            Route::Comic(path) => {
                if let Some(page) = self.comics.iter().find(|page| page.path == *path) {
                    page.store.update(cx, |store, cx| store.leave(cx));
                }
            }
            Route::Reader(_) => self.end_reading(window, cx),
            Route::Library | Route::Settings => {}
        }
    }

    fn show_comic(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let page = match self.comics.iter().position(|page| page.path == path) {
            Some(at) => self.comics.remove(at),
            None => {
                let store = ComicStore::new(path.to_string(), cx);
                ComicPage {
                    path: path.to_string(),
                    view: cx.new(|cx| ComicView::new(store.clone(), window, cx)),
                    store,
                }
            }
        };
        page.store.update(cx, |store, cx| store.enter(cx));
        page.view.update(cx, |view, cx| view.enter(window, cx));
        self.comics.insert(0, page);
        self.comics.truncate(KEPT_COMICS);
    }

    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = match &self.route {
            Route::Library => Some(self.library_page.focus_handle(cx)),
            Route::Settings => self.settings_page.as_ref().map(|it| it.focus_handle(cx)),
            Route::Comic(path) => self
                .comics
                .iter()
                .find(|page| page.path == *path)
                .map(|page| page.view.focus_handle(cx)),
            Route::Reader(_) => self.reader.as_ref().map(|it| it.focus_handle(cx)),
        };
        if let Some(focus) = focus {
            focus.focus(window, cx);
        }
    }

    fn page(&self) -> AnyElement {
        match &self.route {
            Route::Comic(path) => {
                let page = self.comics.iter().find(|page| page.path == *path);
                page.map(|page| page.view.clone())
                    .into_any_element_or_empty()
            }
            Route::Settings => self.settings_page.clone().into_any_element_or_empty(),
            Route::Library | Route::Reader(_) => self.library_page.clone().into_any_element(),
        }
    }

    /// The window is about to go: stores the page being read and how the
    /// window was left, while writes are still taken.
    pub fn before_closing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_reading(window, cx);
        if self.remember_window {
            let state = self.last_seen.state(window);
            cx.backend()
                .store(window_state::SETTING, state.to_json(), cx);
        }
    }

    /// Ends reading, if a chapter is open: the last page read is stored.
    fn end_reading(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(reader) = self.reader.take() {
            reader.update(cx, |reader, cx| reader.end(window, cx));
        }
    }
}

/// Closes the window the way its close button does.
fn close_window(window: AnyWindowHandle, cx: &mut App) {
    before_closing(window, cx);
    window
        .update(cx, |_, window, _| window.remove_window())
        .ok();
}

/// Has the shell in `window` store what it stores when the window closes.
pub fn before_closing(window: AnyWindowHandle, cx: &mut App) {
    window
        .update(cx, |root, window, cx| {
            if let Ok(root) = root.downcast::<gpui_kit::base::Root>()
                && let Ok(shell) = root.read(cx).view().clone().downcast::<Shell>()
            {
                shell.update(cx, |shell, cx| shell.before_closing(window, cx));
            }
        })
        .ok();
}

/// `Option<View>` as an element.
trait OrEmpty {
    fn into_any_element_or_empty(self) -> AnyElement;
}

impl<V: Render> OrEmpty for Option<Entity<V>> {
    fn into_any_element_or_empty(self) -> AnyElement {
        self.map_or_else(|| Empty.into_any_element(), IntoElement::into_any_element)
    }
}

/// Puts the theme and the style the settings name in effect.
fn apply_appearance(cx: &mut App) {
    let mode = match cx.prefs().appearance {
        Appearance::Light => comicrd_ui::Mode::Light,
        Appearance::Dark => comicrd_ui::Mode::Dark,
        Appearance::System => comicrd_ui::Mode::System,
    };
    if comicrd_ui::mode(cx) != mode {
        comicrd_ui::set_mode(mode, cx);
    }
    let style = cx.prefs().style;
    if comicrd_ui::style() != style {
        comicrd_ui::set_style(style, cx);
    }
}

fn toggle_appearance(cx: &mut App) {
    let next = if comicrd_ui::is_dark(cx) {
        Appearance::Light
    } else {
        Appearance::Dark
    };
    cx.update_prefs(|prefs| prefs.appearance = next);
    apply_appearance(cx);
}

fn toggle_language(cx: &mut App) {
    cx.update_prefs(|prefs| prefs.locale = Locale::toggled(prefs.locale));
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let covers = cx.services().covers.clone();
        covers.update(cx, |covers, _| covers.free_dropped(window));
        let palette = *cx.palette();
        let content = match &self.reader {
            Some(reader) => div().size_full().child(reader.clone()),
            None => div()
                .size_full()
                .flex()
                .child(self.sidebar.clone())
                .child(div().flex_1().min_w_0().h_full().child(self.page())),
        };
        div()
            .id("shell")
            .size_full()
            .font_family(FONT_FAMILY)
            .base_text()
            .bg(palette.background)
            .text_color(palette.foreground)
            .on_action(|_: &ToggleAppearance, _, cx| toggle_appearance(cx))
            .on_action(|_: &ToggleLanguage, _, cx| toggle_language(cx))
            .on_action(|_: &ToggleFullscreen, window, _| window.toggle_fullscreen())
            .child(content)
    }
}
