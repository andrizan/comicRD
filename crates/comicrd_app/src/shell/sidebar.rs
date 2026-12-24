//! The sidebar: the app's pages, how many comics are in them, and the state of
//! the library folder. It folds to a strip of icons.

use std::time::Duration;

use comicrd_ui::{
    AppIcon, BrandMark, PaletteExt as _, Pressable, SoftIconButton, SpacedText, Style, TypeStyle,
    TypeStyled as _, motion, shadow, style, tokens::radius,
};
use gpui_kit::{prelude::*, *};

use crate::{
    features::library::store::LibraryStore,
    i18n::Strings,
    nav::{Navigate as _, Route},
    page::PressExt as _,
    prefs::LibraryTab,
    services::{ServicesExt as _, model::LibrarySourceStatus},
};

const WIDE: f32 = 264.;
const NARROW: f32 = 76.;
const FOLD: Duration = Duration::from_millis(240);

pub struct Sidebar {
    library: Entity<LibraryStore>,
    folded: bool,
}

/// One line of the sidebar.
struct Item {
    id: &'static str,
    icon: AppIcon,
    label: &'static str,
    count: usize,
    selected: bool,
    target: Target,
}

#[derive(Clone, Copy)]
enum Target {
    Tab(LibraryTab),
    Settings,
}

impl Target {
    fn open(self, cx: &mut App) {
        match self {
            Self::Tab(tab) => {
                cx.update_prefs(|prefs| prefs.library_tab = tab);
                cx.go(Route::Library);
            }
            Self::Settings => cx.go(Route::Settings),
        }
    }
}

impl Sidebar {
    pub fn new(library: Entity<LibraryStore>, cx: &mut Context<Self>) -> Self {
        cx.observe(&library, |_, _, cx| cx.notify()).detach();
        Self {
            library,
            folded: false,
        }
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.folded = !self.folded;
        cx.notify();
    }

    fn items(&self, text: &Strings, cx: &App) -> [Item; 4] {
        let route = cx.services().nav.read(cx).route();
        // A comic belongs to the tab it was opened from.
        let tab = (*route != Route::Settings).then(|| cx.prefs().library_tab);
        let library = self.library.read(cx);
        let tab_item = |id, icon, label, count, own| Item {
            id,
            icon,
            label,
            count,
            selected: tab == Some(own),
            target: Target::Tab(own),
        };
        [
            tab_item(
                "nav-library",
                AppIcon::Library,
                text.library,
                library.shown().len(),
                LibraryTab::Library,
            ),
            tab_item(
                "nav-history",
                AppIcon::Clock,
                text.history,
                0,
                LibraryTab::History,
            ),
            tab_item(
                "nav-favorites",
                AppIcon::Star,
                text.favorites,
                library.favorite_paths().len(),
                LibraryTab::Favorites,
            ),
            Item {
                id: "nav-settings",
                icon: AppIcon::Settings,
                label: text.settings,
                count: 0,
                selected: tab.is_none(),
                target: Target::Settings,
            },
        ]
    }

    fn draw_brand(&self, text: &Strings, cx: &mut Context<Self>) -> AnyElement {
        if self.folded {
            return Pressable::new("sidebar-unfold")
                .label(text.menu)
                .tooltip(text.menu)
                .rounded(radius::small())
                .on_press(cx.press(|this, _, cx| this.toggle(cx)))
                .child(BrandMark)
                .into_any_element();
        }
        div()
            .flex()
            .items_center()
            .pl_2()
            .gap_3()
            .child(BrandMark)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(cx.palette().foreground)
                    .child(
                        SpacedText::new(text.app_name, TypeStyle::BRAND.letter_spacing)
                            .max_lines(1)
                            .type_style(TypeStyle::BRAND),
                    ),
            )
            .child(
                SoftIconButton::new("sidebar-fold", AppIcon::PanelLeft, text.menu)
                    .ghost()
                    .size(px(36.))
                    .icon_size(px(18.))
                    .on_press(cx.press(|this, _, cx| this.toggle(cx))),
            )
            .into_any_element()
    }

    fn draw_item(&self, item: &Item, cx: &App) -> impl IntoElement + use<> {
        let palette = cx.palette();
        let ink = if item.selected {
            palette.secondary_foreground
        } else {
            palette.muted_foreground
        };
        let fill = if item.selected {
            palette.secondary
        } else {
            transparent_black()
        };
        let hover = if item.selected {
            palette.secondary
        } else {
            palette.secondary.opacity(0.55)
        };
        let target = item.target;
        let name = if item.count > 0 {
            format!("{} {}", item.label, item.count)
        } else {
            item.label.to_string()
        };
        let base = Pressable::new(item.id)
            .label(name)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(44.))
            .rounded(radius::nav())
            .bg(fill)
            .hover(move |style| style.bg(hover))
            .on_press(move |_, cx| target.open(cx));
        if self.folded {
            return base
                .w(px(44.))
                .justify_center()
                .tooltip(item.label)
                .child(item.icon.draw(px(20.), ink));
        }
        base.w_full()
            .px(px(14.))
            .gap_3()
            // In Graphite the fill alone says which page is open.
            .when(item.selected && style() == Style::Soft, |this| {
                this.child(
                    div()
                        .absolute()
                        .left(px(4.))
                        .top(px(12.))
                        .bottom(px(12.))
                        .w(px(4.))
                        .rounded(radius::bar())
                        .bg(palette.primary),
                )
            })
            .child(item.icon.draw(px(20.), ink))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .type_style(if item.selected {
                        TypeStyle::LABEL_STRONG
                    } else {
                        TypeStyle::LABEL
                    })
                    .text_color(ink)
                    .child(item.label),
            )
            .when(item.count > 0, |this| {
                this.child(
                    div()
                        .flex_none()
                        .px(px(9.))
                        .py(px(1.))
                        .rounded(radius::pill())
                        .bg(palette.card)
                        .type_style(TypeStyle::BADGE)
                        .text_color(ink)
                        .child(item.count.to_string()),
                )
            })
    }

    /// The library folder and whether it can be read. Opens the settings.
    fn draw_status(&self, text: &Strings, cx: &App) -> impl IntoElement + use<> {
        let palette = cx.palette();
        let status = self.library.read(cx).status();
        let (state, tone) = describe(status, text, palette);
        let path = status.map_or(String::new(), |status| status.path.clone());
        let name = if path.is_empty() {
            format!("{}: {state}", text.local_library)
        } else {
            format!("{}: {path}. {state}", text.local_library)
        };
        let icon = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(40.))
            .rounded(radius::icon_box())
            .bg(palette.secondary)
            .child(AppIcon::Folder.draw(px(20.), palette.secondary_foreground));
        let dot = div().flex_none().size(px(7.)).rounded_full().bg(tone);
        let base = Pressable::new("library-status")
            .label(name)
            .on_press(|_, cx| cx.go(Route::Settings));
        if self.folded {
            let tip = if path.is_empty() {
                state.to_string()
            } else {
                format!("{path} · {state}")
            };
            return base
                .relative()
                .rounded(radius::icon_box())
                .tooltip(tip)
                .child(icon)
                .child(
                    div()
                        .absolute()
                        .right(px(-2.))
                        .bottom(px(-2.))
                        .p(px(2.))
                        .rounded_full()
                        .bg(palette.background)
                        .child(dot),
                );
        }
        let line = |style: TypeStyle, color: Hsla| {
            div()
                .w_full()
                .truncate()
                .type_style(style)
                .text_color(color)
        };
        base.w_full()
            .flex()
            .items_center()
            .gap_3()
            .p(px(14.))
            .rounded(radius::medium())
            .bg(palette.card)
            .shadow(shadow::control(palette))
            .child(icon)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        line(
                            TypeStyle::CAPTION.weight(FontWeight::BOLD),
                            palette.foreground,
                        )
                        .child(text.local_library),
                    )
                    .when(!path.is_empty(), |this| {
                        this.child(
                            line(
                                TypeStyle::new(12., 18., FontWeight::MEDIUM),
                                palette.muted_foreground,
                            )
                            .child(path),
                        )
                    })
                    .when(!state.is_empty(), |this| {
                        this.child(div().flex().items_center().gap(px(6.)).child(dot).child(
                            line(TypeStyle::new(12., 18., FontWeight::SEMIBOLD), tone).child(state),
                        ))
                    }),
            )
    }
}

/// What the status card says, and in which colour.
fn describe(
    status: Option<&LibrarySourceStatus>,
    text: &Strings,
    palette: &comicrd_ui::Palette,
) -> (&'static str, Hsla) {
    match status {
        None => ("", palette.muted_foreground),
        Some(status) if !status.configured => (text.not_configured, palette.muted_foreground),
        Some(status) if status.error.is_some() => (text.unavailable, palette.destructive),
        Some(_) => (text.connected, palette.success),
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = cx.strings();
        let palette = *cx.palette();
        let folding = motion::progress("sidebar-fold", self.folded, FOLD, window, cx);
        let width = WIDE + (NARROW - WIDE) * folding;
        // The content changes its layout at once and the edge slides over it.
        let content = if self.folded {
            NARROW - 24.
        } else {
            WIDE - 40.
        };
        let [library, history, favorites, settings] = self.items(text, cx);
        div()
            .id("sidebar")
            .flex_none()
            .h_full()
            .w(px(width))
            .overflow_hidden()
            .bg(palette.background)
            .pt(px(28.))
            .pb_6()
            .pl(px(if self.folded { 12. } else { 24. }))
            .child(
                div()
                    .w(px(content))
                    .h_full()
                    .flex()
                    .flex_col()
                    .when(self.folded, |this| this.items_center())
                    .child(self.draw_brand(text, cx))
                    .child(
                        div()
                            .mt(px(28.))
                            .w_full()
                            .flex()
                            .flex_col()
                            .when(self.folded, |this| this.items_center())
                            .gap_1()
                            .child(self.draw_item(&library, cx))
                            .child(self.draw_item(&history, cx))
                            .child(self.draw_item(&favorites, cx)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .h(px(1.))
                            .my_3()
                            .mx(px(if self.folded { 4. } else { 8. }))
                            .self_stretch()
                            .bg(palette.line),
                    )
                    .child(self.draw_item(&settings, cx))
                    .child(div().flex_1())
                    .child(self.draw_status(text, cx)),
            )
    }
}
