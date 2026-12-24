//! The settings page: its sections one under the other, and on a wide window a
//! list of them beside it.

use comicrd_ui::{
    AppIcon, Confirm, PageHeading, PaletteExt as _, Pressable, SectionHeading, TypeStyle,
    TypeStyled as _, open_confirm, shadow, tokens::radius,
};
use gpui_kit::{
    base::TestSupportExt as _,
    component::{
        input::{InputEvent, InputState},
        scroll::ScrollableElement as _,
    },
    prelude::*,
    *,
};

use super::{
    sections::{Section, store_folder},
    store::SettingsStore,
};
use crate::{
    nav::{Navigate as _, Route},
    page::{BLEED, Back, PAD_RIGHT, PressExt as _, track_width},
    prefs::PrefKey,
    services::{
        ServicesExt as _,
        events::AppEvent,
        update::{Status, Updates},
    },
};

const WIDEST: f32 = 780.;

pub struct SettingsView {
    store: Entity<SettingsStore>,
    folder: Entity<InputState>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// The section picked in the navigation, until the page is touched.
    picked: Option<usize>,
    width: Option<f32>,
    /// The version last offered to restart into.
    offered: Option<String>,
}

impl SettingsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = SettingsStore::new(cx);
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let prefs = cx.services().prefs.clone();
        cx.observe(&prefs, |_, _, cx| cx.notify()).detach();
        let updates = cx.services().updates.clone();
        cx.observe_in(&updates, window, Self::on_update).detach();
        let (path, hint) = (
            cx.prefs().library_folder.clone(),
            cx.strings().directory_path,
        );
        let folder = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(hint)
                .default_value(path)
        });
        cx.subscribe(&folder, |this, folder, event: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } = event {
                store_folder(&folder, cx);
                this.store.update(cx, |store, cx| store.reload(cx));
            }
        })
        .detach();
        // The folder may be chosen elsewhere: a dialog, a restored backup.
        let events = cx.services().events.clone();
        let window_handle = window.window_handle();
        events
            .subscribe(cx, move |this, event, cx| {
                if *event != AppEvent::PrefsChanged(PrefKey::LibraryFolder) {
                    return;
                }
                let folder = this.folder.clone();
                cx.defer(move |cx| {
                    window_handle
                        .update(cx, |_, window, cx| {
                            let path = cx.prefs().library_folder.clone();
                            folder.update(cx, |folder, cx| folder.set_value(path, window, cx));
                        })
                        .ok();
                });
            })
            .detach();
        Self {
            store,
            folder,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            picked: None,
            width: None,
            offered: None,
        }
    }

    /// Asks once whether to restart into an update that was downloaded.
    fn on_update(&mut self, updates: Entity<Updates>, window: &mut Window, cx: &mut Context<Self>) {
        self.show_wanted_update(cx);
        cx.notify();
        let Status::Ready(release, _) = updates.read(cx).status() else {
            return;
        };
        if self.offered.as_ref() == Some(&release.version) {
            return;
        }
        self.offered = Some(release.version.clone());
        let text = cx.strings();
        let confirm = Confirm::new(
            text.update_ready,
            (text.update_ready_body_template)(&release.version),
            text.later,
            text.restart_and_install,
            {
                let updates = updates.clone();
                move |_, cx| updates.update(cx, |updates, cx| updates.install(cx))
            },
        )
        .icon(AppIcon::Restart);
        open_confirm(confirm, window, cx);
    }

    /// The page is shown.
    pub fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.store.update(cx, |store, cx| store.reload(cx));
        self.show_wanted_update(cx);
        cx.notify();
    }

    fn pick(&mut self, at: usize, cx: &mut Context<Self>) {
        self.scroll.scroll_to_top_of_item(at);
        self.picked = Some(at);
        cx.notify();
    }

    /// Whoever pressed the notification of a release came for the update.
    fn show_wanted_update(&mut self, cx: &mut Context<Self>) {
        let updates = cx.services().updates.clone();
        if updates.update(cx, |updates, _| updates.take_wanted())
            && let Some(at) = Section::ALL.iter().position(|it| *it == Section::About)
        {
            self.pick(at, cx);
        }
    }

    /// The section being looked at: the one picked, which may be too close to
    /// the end to reach the top, or else the last one that begins above a line.
    /// The line moves down the page as it is scrolled, from its top to its
    /// bottom, so that every section gets its turn however tall the window is.
    fn active(&self) -> usize {
        if let Some(picked) = self.picked {
            return picked;
        }
        let view = self.scroll.bounds();
        let (scrolled, most) = (-self.scroll.offset().y, self.scroll.max_offset().y);
        let share = if most > px(0.) { scrolled / most } else { 0. };
        // The sections report where they would be if nothing was scrolled.
        let line = view.top() + scrolled + view.size.height * share;
        (0..Section::ALL.len())
            .rev()
            .find(|&at| {
                self.scroll
                    .bounds_for_item(at)
                    .is_some_and(|section| section.top() <= line)
            })
            .unwrap_or_default()
    }

    fn unpick(&mut self, cx: &mut Context<Self>) {
        if self.picked.take().is_some() {
            cx.notify();
        }
    }

    fn draw_nav(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (text, palette) = (cx.strings(), *cx.palette());
        let active = self.active();
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap_1()
            .w(px(220.))
            .children(Section::ALL.into_iter().enumerate().map(|(at, section)| {
                let on = at == active;
                let title = section.title(text);
                Pressable::new(title)
                    .label(title)
                    .toggled(on)
                    .w_full()
                    .h(px(44.))
                    .px_4()
                    .flex()
                    .items_center()
                    .justify_start()
                    .rounded(radius::nav())
                    .border_1()
                    .map(|this| {
                        if on {
                            this.bg(palette.card)
                                .border_color(palette.line)
                                .shadow(shadow::control(&palette))
                        } else {
                            this.border_color(transparent_black())
                                .hover(move |style| style.bg(palette.secondary.opacity(0.55)))
                        }
                    })
                    .on_press(cx.press(move |this, _, cx| this.pick(at, cx)))
                    .child(
                        div()
                            .truncate()
                            .type_style(if on {
                                TypeStyle::LABEL_STRONG
                            } else {
                                TypeStyle::LABEL
                            })
                            .text_color(if on {
                                palette.foreground
                            } else {
                                palette.muted_foreground
                            })
                            .child(title),
                    )
            }))
    }
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = cx.strings();
        let page = self
            .width
            .unwrap_or_else(|| window.viewport_size().width.as_f32() - 264.);
        let room = page - BLEED - PAD_RIGHT;
        let with_nav = room >= 1000.;
        let width = if with_nav {
            (room - 260.).min(WIDEST)
        } else {
            room
        };
        let sections = Section::ALL.map(|section| {
            div()
                .flex_none()
                .pb_8()
                .child(SectionHeading::new(section.title(text)))
                .child(
                    div()
                        .mt_3()
                        .child(section.draw(&self.store, &self.folder, width, cx)),
                )
        });
        let list = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            // The scrollbar too.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| this.unpick(cx)))
            .child(
                div()
                    .id("settings-list")
                    .test_support()
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_scroll(cx.listener(|this, _, _, cx| this.unpick(cx)))
                    .pl(px(BLEED))
                    .pb_8()
                    .children(sections),
            )
            .vertical_scrollbar(&self.scroll);
        let root = div()
            .size_full()
            .key_context("Page")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &Back, _, cx| cx.go(Route::Library)));
        track_width(root, cx, |this| &mut this.width)
            .flex()
            .flex_col()
            .pt(px(28.))
            .child(
                div()
                    .pl(px(BLEED))
                    .child(PageHeading::new(text.settings).subtitle(text.settings_description)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .mt_8()
                    .gap(px(40. - BLEED))
                    .when(with_nav, |this| this.pl(px(BLEED)).child(self.draw_nav(cx)))
                    .child(list),
            )
    }
}
