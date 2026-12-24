//! Every component in every state, to check how they look.
//!
//! ```text
//! cargo run -p comicrd_ui --example gallery -- [options]
//!
//!   --dark           start in the dark mode
//!   --graphite       in the other style
//!   --section NAME   show one section, without the header
//!   --hover X,Y      put the pointer there once the window is up
//!   --click X,Y      press there
//!   --tab N          press Tab N times
//! ```
//!
//! The last three exist for pictures, which are taken of a window nobody can
//! touch: `cargo run -p xtask -- shot ... -- target/debug/examples/gallery`.

use std::{sync::Arc, time::Duration};

use comicrd_ui::{
    AppIcon, BackToTopButton, BadgeTone, BrandMark, Confirm, Cover, EmptyState, GlassButton,
    GlassIconButton, GlassPanel, HoverCard, Marked, MenuItem, Mode, PageHeading, PaletteExt as _,
    SearchField, SectionHeading, Segment, SoftBadge, SoftButton, SoftCard, SoftChip,
    SoftIconButton, SoftMenu, SoftPill, SoftProgressBar, SoftSegmented, SoftSlider, SoftSortMenu,
    SoftSwitch, SortOption, SpacedText, Style, TypeStyle, TypeStyled as _, open_confirm,
    reader_palette, set_mode, set_style,
    tokens::{radius, space},
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{WindowExt as _, spinner::Spinner};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, Entity, FontWeight, Image, ImageFormat, InputEvent as _,
    KeyDownEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Subscription, TitlebarOptions, Window, WindowBounds, WindowOptions, div,
    linear_color_stop, linear_gradient, point, px, size,
};

const TITLE: &str = "ComicRD gallery";

/// Stands in for a cover.
const PICTURE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="300">
<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
<stop offset="0" stop-color="#8B7BFF"/><stop offset="1" stop-color="#3D3564"/>
</linearGradient></defs>
<rect width="200" height="300" fill="url(#g)"/>
<circle cx="60" cy="70" r="24" fill="#FFFFFF" fill-opacity="0.55"/></svg>"##;

const SECTIONS: [(&str, Section); 7] = [
    ("buttons", Gallery::buttons),
    ("selection", Gallery::selection),
    ("controls", Gallery::controls),
    ("surfaces", Gallery::surfaces),
    ("text", Gallery::text),
    ("glass", Gallery::glass),
    ("kit", Gallery::kit),
];

type Section = fn(&mut Gallery, &mut Window, &mut Context<Gallery>) -> Vec<AnyElement>;

struct Gallery {
    section: usize,
    /// One section alone, laid out from the corner of the window.
    bare: bool,
    dark: bool,
    sort: usize,
    descending: bool,
    layout: usize,
    mode: usize,
    genre: usize,
    on: [bool; 2],
    gap: f32,
    search: Entity<InputState>,
    search_with_text: Entity<InputState>,
    filter: Entity<InputState>,
    kit_input: Entity<InputState>,
    picture: Arc<Image>,
    broken_picture: Arc<Image>,
    _follow_system: Subscription,
}

impl Gallery {
    fn new(options: &Options, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = |placeholder: &'static str, value: &'static str| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            })
        };
        Self {
            search: input("Search…", ""),
            search_with_text: input("Search…", "twilight"),
            filter: input("Filter Chapters…", ""),
            kit_input: input("The Kit's input", ""),
            picture: Arc::new(Image::from_bytes(ImageFormat::Svg, PICTURE.into())),
            broken_picture: Arc::new(Image::from_bytes(ImageFormat::Png, vec![0; 16])),
            section: options.section.unwrap_or(0),
            bare: options.section.is_some(),
            dark: options.dark,
            sort: 0,
            descending: false,
            layout: 0,
            mode: 1,
            genre: 0,
            on: [true, false],
            gap: 25.,
            _follow_system: comicrd_ui::follow_system(window, cx),
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let sections = SECTIONS
            .iter()
            .enumerate()
            .map(|(ix, (name, _))| Segment::new(ix, *name));
        div()
            .flex()
            .items_center()
            .gap(space::LG)
            .px(px(32.))
            .pt(space::XXL)
            .child(BrandMark)
            .child(
                SoftSegmented::new("sections", self.section)
                    .segments(sections)
                    .on_change({
                        let this = this.clone();
                        move |section, _, cx| {
                            _ = this.update(cx, |this, cx| {
                                this.section = section;
                                cx.notify();
                            });
                        }
                    }),
            )
            .child(
                SoftSegmented::new("theme", self.dark)
                    .segment(Segment::icon_only(false, AppIcon::Sun, "Light"))
                    .segment(Segment::icon_only(true, AppIcon::Moon, "Dark"))
                    .on_change(move |dark, _, cx| {
                        set_mode(if dark { Mode::Dark } else { Mode::Light }, cx);
                        _ = this.update(cx, |this, _| this.dark = dark);
                    }),
            )
    }

    /// Changes the gallery and draws it again.
    fn set<T: 'static>(
        cx: &Context<Self>,
        change: impl Fn(&mut Self, T) + 'static,
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        let this = cx.entity().downgrade();
        move |value, _, cx| {
            _ = this.update(cx, |this, cx| {
                change(this, value);
                cx.notify();
            });
        }
    }

    fn buttons(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let star = cx.palette().star;
        let ink = cx.palette().foreground;
        let icons = |icons: &[AppIcon]| -> Vec<AnyElement> {
            icons
                .iter()
                .map(|icon| icon.draw(px(20.), ink).into_any_element())
                .collect()
        };
        let (first, second) = AppIcon::ALL.split_at(24);
        vec![
            row("Button", 48., cx)
                .child(
                    SoftButton::new("primary", "Primary")
                        .primary()
                        .icon(AppIcon::Play),
                )
                .child(SoftButton::new("soft", "Start from Beginning").soft())
                .child(SoftButton::new("outline", "Outline"))
                .child(
                    SoftButton::new("star", "Remove Favorite")
                        .icon(AppIcon::Star)
                        .icon_color(star)
                        .toggled(true),
                )
                .child(
                    SoftButton::new("text", "View History")
                        .text()
                        .icon(AppIcon::ChevronRight),
                )
                .child(
                    SoftButton::new("pill", "Back to Library")
                        .pill()
                        .icon(AppIcon::ChevronLeft),
                )
                .into_any_element(),
            row("Button, disabled", 48., cx)
                .child(
                    SoftButton::new("primary-off", "Primary")
                        .primary()
                        .icon(AppIcon::Play)
                        .disabled(true),
                )
                .child(SoftButton::new("soft-off", "Soft").soft().disabled(true))
                .child(SoftButton::new("outline-off", "Outline").disabled(true))
                .child(SoftButton::new("text-off", "Text").text().disabled(true))
                .into_any_element(),
            row("Button, large", 60., cx)
                .child(
                    SoftButton::new("large", "Continue Chapter 27")
                        .primary()
                        .large()
                        .icon(AppIcon::Play),
                )
                .child(
                    SoftButton::new("larger", "Choose Comic Folder")
                        .primary()
                        .height(px(56.))
                        .icon(AppIcon::FolderOpen),
                )
                .child(
                    SoftButton::new("large-pill", "Large Pill")
                        .height(px(56.))
                        .pill()
                        .icon(AppIcon::FolderOpen),
                )
                .child(
                    div().w(px(304.)).flex_none().child(
                        SoftButton::new("wide", "Continue Chapter 27 · The Door Never Opened")
                            .primary()
                            .large()
                            .expand()
                            .icon(AppIcon::Play),
                    ),
                )
                .into_any_element(),
            row("Icon button", 48., cx)
                .child(SoftIconButton::new("i1", AppIcon::Refresh, "Refresh"))
                .child(SoftIconButton::new("i2", AppIcon::FolderOpen, "Open Folder").filled())
                .child(
                    SoftIconButton::new("i3", AppIcon::Play, "Continue")
                        .primary()
                        .round(),
                )
                .child(SoftIconButton::new("i4", AppIcon::More, "More").ghost())
                .child(
                    SoftIconButton::new("i5", AppIcon::Star, "Remove Favorite")
                        .round()
                        .toggled(true)
                        .color(star),
                )
                .child(
                    SoftIconButton::new("i6", AppIcon::PanelLeft, "Menu")
                        .size(px(36.))
                        .ghost(),
                )
                .child(
                    SoftIconButton::new("i7", AppIcon::Close, "Clear")
                        .size(px(36.))
                        .icon_size(px(16.))
                        .ghost(),
                )
                .child(SoftIconButton::new("i8", AppIcon::ListChecks, "Select").disabled(true))
                .into_any_element(),
            row("Back to top", 56., cx)
                .child(BackToTopButton::new("top", "Back to top", true))
                .into_any_element(),
            row("Icons", 24., cx)
                .children(icons(first))
                .into_any_element(),
            row("Icons", 24., cx)
                .children(icons(second))
                .into_any_element(),
        ]
    }

    fn selection(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let genre = |ix: usize, name: &'static str, cx: &Context<Self>| {
            let pick = Self::set(cx, move |this, ()| this.genre = ix);
            SoftChip::new(("chip", ix), name)
                .selected(self.genre == ix)
                .on_press(move |window, cx| pick((), window, cx))
        };
        vec![
            row("Chip", 48., cx)
                .child(genre(0, "All", cx).count(12))
                .child(genre(1, "Reading", cx).count(5))
                .child(genre(2, "Unread", cx))
                .child(SoftChip::new("drama", "Drama").selected(true))
                .into_any_element(),
            row("Segmented", 52., cx)
                .child(
                    SoftSegmented::new("s1", self.layout)
                        .segment(Segment::new(0, "All").count(30))
                        .segment(Segment::new(1, "Bookmarks").count(3))
                        .on_change(Self::set(cx, |this, layout| this.layout = layout)),
                )
                .child(
                    SoftSegmented::new("s2", self.layout)
                        .segment(Segment::icon_only(0, AppIcon::GridView, "Grid"))
                        .segment(Segment::icon_only(1, AppIcon::List, "List"))
                        .on_change(Self::set(cx, |this, layout| this.layout = layout)),
                )
                .child(
                    SoftSegmented::new("s3", self.mode)
                        .segment(Segment::new(0, "Light").icon(AppIcon::Sun))
                        .segment(Segment::new(1, "Dark").icon(AppIcon::Moon))
                        .segment(Segment::new(2, "System").icon(AppIcon::Monitor))
                        .on_change(Self::set(cx, |this, mode| this.mode = mode)),
                )
                .into_any_element(),
            row("Pill", 32., cx)
                .child(SoftPill::new("30 chapters"))
                .child(SoftPill::new("3.05 GB"))
                .child(SoftPill::new("CBZ").icon(AppIcon::FileArchive))
                .into_any_element(),
            row("Badge", 24., cx)
                .child(SoftBadge::new("New").tone(BadgeTone::Amber))
                .child(
                    SoftBadge::new("Finished")
                        .tone(BadgeTone::Success)
                        .icon(AppIcon::Check),
                )
                .child(SoftBadge::new("Reading").tone(BadgeTone::Accent))
                .child(SoftBadge::new("library folder"))
                .into_any_element(),
            row("Sort menu", 48., cx)
                .child(
                    SoftSortMenu::new("sort", "Sort", self.sort)
                        .options([
                            SortOption::new(0, "Name"),
                            SortOption::new(1, "Folder Date"),
                            SortOption::new(2, "Reading Progress"),
                        ])
                        .descending(self.descending)
                        .direction_labels("Ascending", "Descending")
                        .on_change(Self::set(cx, |this, sort| this.sort = sort))
                        .on_descending_change(Self::set(cx, |this, on| this.descending = on)),
                )
                .child(
                    SoftSortMenu::new("sort-short", "Sort", 0)
                        .hide_prefix()
                        .option(0, "Chapter")
                        .option(1, "Folder Date")
                        .descending(true)
                        .direction_labels("Ascending", "Descending"),
                )
                .child(
                    SoftMenu::new(
                        "more",
                        SoftIconButton::new("button", AppIcon::More, "More actions"),
                    )
                    .items(|_, _| {
                        vec![
                            MenuItem::new("Copy Title", |_, _| {}).icon(AppIcon::CopyTitle),
                            MenuItem::new("Copy Path", |_, _| {}).icon(AppIcon::CopyPath),
                            MenuItem::separator(),
                            MenuItem::new("Mark All as Read", |_, _| {}).icon(AppIcon::CircleCheck),
                            MenuItem::new("Reset Progress", |_, _| {})
                                .icon(AppIcon::Restart)
                                .disabled(true),
                        ]
                    }),
                )
                .into_any_element(),
        ]
    }

    fn controls(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let slider = |id: usize, value: f32| {
            div().w(px(300.)).flex_none().child(
                SoftSlider::new(id, "Page Gap", value)
                    .range(0., 80.)
                    .step(5.),
            )
        };
        let bar = |bar: SoftProgressBar| div().w(px(160.)).flex_none().child(bar);
        vec![
            row("Switch", 48., cx)
                .child(
                    SoftSwitch::new("w1", "Unlimited Scroll", self.on[0])
                        .on_change(Self::set(cx, |this, on| this.on[0] = on)),
                )
                .child(
                    SoftSwitch::new("w2", "Force Portrait", self.on[1])
                        .on_change(Self::set(cx, |this, on| this.on[1] = on)),
                )
                .child(SoftSwitch::new("w3", "Locked", true).disabled(true))
                .child(SoftSwitch::new("w4", "Locked", false).disabled(true))
                .into_any_element(),
            row("Slider", 44., cx)
                .child(slider(0, 0.))
                .child(
                    div().w(px(300.)).flex_none().child(
                        SoftSlider::new("gap", "Page Gap", self.gap)
                            .range(0., 80.)
                            .step(5.)
                            .on_change(Self::set(cx, |this, gap| this.gap = gap)),
                    ),
                )
                .child(slider(2, 80.))
                .into_any_element(),
            row("Search field", 44., cx)
                .child(SearchField::new("f1", &self.search, "Clear"))
                .child(SearchField::new("f2", &self.search_with_text, "Clear"))
                .child(
                    SearchField::new("f3", &self.filter, "Clear")
                        .filled()
                        .w(px(220.)),
                )
                .into_any_element(),
            row("Progress bar", 12., cx)
                .children([0., 0.05, 0.4, 0.9, 1.].map(|value| bar(SoftProgressBar::new(value))))
                .child(bar(SoftProgressBar::new(0.9).height(px(10.))))
                .into_any_element(),
        ]
    }

    fn surfaces(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let content = |text: &'static str| div().w(px(200.)).h(px(80.)).child(text);
        vec![
            row("Card", 140., cx)
                .child(SoftCard::new().p(space::XL).child(content("Card")))
                .child(
                    SoftCard::new()
                        .p(space::XL)
                        .ring(true)
                        .child(content("Card, ring")),
                )
                .child(
                    SoftCard::new()
                        .p(space::XL)
                        .flat()
                        .child(content("Card, no shadow")),
                )
                .child(
                    SoftCard::new()
                        .p(space::XL)
                        .radius(radius::large())
                        .child(content("Card, large radius")),
                )
                .into_any_element(),
            row("Hover card", 140., cx)
                .children(["h1", "h2"].map(|id| {
                    div().flex_none().child(
                        HoverCard::new(id)
                            .label("Hover card")
                            .p(space::XL)
                            .child(content("Hover card")),
                    )
                }))
                .into_any_element(),
            row("Cover", 240., cx)
                .child(
                    Cover::new()
                        .image(Some(self.picture.clone()))
                        .w(px(160.))
                        .h(px(240.)),
                )
                .child(Cover::new().w(px(160.)).h(px(240.)))
                .child(
                    Cover::new()
                        .w(px(64.))
                        .h(px(92.))
                        .radius(radius::control())
                        .placeholder_size(px(20.)),
                )
                // Cropped to a wide box, and a picture that cannot be read.
                .child(
                    Cover::new()
                        .image(Some(self.picture.clone()))
                        .w(px(300.))
                        .h(px(120.)),
                )
                .child(
                    Cover::new()
                        .image(Some(self.broken_picture.clone()))
                        .w(px(160.))
                        .h(px(240.)),
                )
                .into_any_element(),
        ]
    }

    fn text(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let empty = |width: f32, state: EmptyState| div().w(px(width)).h_full().child(state);
        vec![
            row("Page heading", 66., cx)
                .child(PageHeading::new("Library").subtitle("12 Titles Saved · 24.24 GB"))
                .child(PageHeading::new("Reading History"))
                .into_any_element(),
            row("Section heading", 26., cx)
                .child(SectionHeading::new("Continue Reading"))
                .into_any_element(),
            row("Display", 56., cx)
                .child(SectionHeading::new("Twilight Keeper").style(TypeStyle::display()))
                .into_any_element(),
            row("Empty state", 180., cx)
                .child(empty(
                    360.,
                    EmptyState::new("No titles match this search.").icon(AppIcon::Search),
                ))
                .child(empty(
                    360.,
                    EmptyState::new(
                        "The library folder cannot be read. Check that the drive is connected.",
                    )
                    .icon(AppIcon::CircleAlert)
                    .error(),
                ))
                .child(empty(240., EmptyState::new("Nothing here yet.")))
                .into_any_element(),
            row("Brand mark", 40., cx)
                .child(BrandMark)
                .into_any_element(),
            row("Wrapped and cut", 162., cx)
                .child(
                    div().w(px(420.)).child(
                        SpacedText::new(
                            "Read comics from a folder on your computer.",
                            TypeStyle::HERO.letter_spacing,
                        )
                        .type_style(TypeStyle::HERO),
                    ),
                )
                .child(
                    div().w(px(360.)).child(
                        SpacedText::new(
                            "The Lighthouse Keeper Who Wrote Letters to a Town That Stopped",
                            TypeStyle::display().letter_spacing,
                        )
                        .type_style(TypeStyle::display())
                        .max_lines(2),
                    ),
                )
                .into_any_element(),
        ]
    }

    fn glass(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let stage = linear_gradient(
            135.,
            linear_color_stop(cx.palette().badge_new, 0.),
            linear_color_stop(reader_palette().accent, 1.),
        );
        let bar = GlassPanel::pill()
            .flex()
            .gap(space::XS)
            .p(px(6.))
            .child(GlassIconButton::new("g1", AppIcon::ChevronLeft, "Close").filled())
            .child(GlassIconButton::new("g2", AppIcon::Maximize, "Full Screen"))
            .child(GlassIconButton::new("g3", AppIcon::Sliders, "Display").active(true))
            .child(GlassIconButton::new("g4", AppIcon::ChevronsRight, "Next").disabled(true));
        let labelled = GlassPanel::pill()
            .flex()
            .gap(space::XS)
            .p(px(6.))
            .child(GlassButton::new("m1", AppIcon::Bookmark, "Mark"))
            .child(GlassButton::new("m2", AppIcon::Bookmark, "Mark").marked(Marked::Some))
            .child(GlassButton::new("m2i", AppIcon::Bookmark, "Mark").marked(Marked::Icon))
            .child(GlassButton::new("m3", AppIcon::Bookmark, "Mark").marked(Marked::All))
            .child(GlassButton::new("m4", AppIcon::Sliders, "Display").active(true));
        let setting = |name: &'static str| {
            div()
                .type_style(TypeStyle::MESSAGE.weight(FontWeight::BOLD))
                .child(name)
        };
        let panel = GlassPanel::elevated().p(space::XL).child(
            div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .w(px(356.))
                .child(
                    SpacedText::new("Display", TypeStyle::PANEL.letter_spacing)
                        .type_style(TypeStyle::PANEL),
                )
                .child(setting("Page Gap"))
                .child(
                    SoftSlider::new("glass-gap", "Page Gap", self.gap)
                        .range(0., 80.)
                        .step(5.)
                        .on_glass()
                        .on_change(Self::set(cx, |this, gap| this.gap = gap)),
                )
                .children([0, 1].map(|ix| {
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(setting(["Unlimited Scroll", "Force Portrait"][ix]))
                        .child(
                            SoftSwitch::new(("glass-switch", ix), "Unlimited Scroll", self.on[ix])
                                .on_glass()
                                .on_change(Self::set(cx, move |this, on| this.on[ix] = on)),
                        )
                })),
        );
        vec![
            div()
                .w(px(1376.))
                .h(px(800.))
                .p(px(40.))
                .bg(stage)
                .child(
                    div()
                        .flex()
                        .gap(px(60.))
                        .items_start()
                        .child(
                            GlassPanel::pill()
                                .p(px(6.))
                                .child(div().w(px(300.)).h(px(44.))),
                        )
                        .child(
                            GlassPanel::elevated()
                                .p(space::XL)
                                .child(div().w(px(356.)).h(px(200.))),
                        ),
                )
                .child(
                    div()
                        .mt(px(120.))
                        .flex()
                        .gap(px(40.))
                        .items_start()
                        .child(bar)
                        .child(labelled)
                        .child(panel),
                )
                .into_any_element(),
        ]
    }

    /// The Kit's own components, to see that they took the theme.
    fn kit(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            row("Dialog and notification", 48., cx)
                .child(
                    SoftButton::new("confirm", "Ask to confirm").on_press(|window, cx| {
                        let question = Confirm::new(
                            "Reset reading progress?",
                            "Every chapter of this title goes back to unread. Bookmarks and \
                             favorites stay as they are.",
                            "Cancel",
                            "Reset Progress",
                            |window, cx| window.push_notification("Progress reset", cx),
                        )
                        .icon(AppIcon::Restart);
                        open_confirm(question, window, cx);
                    }),
                )
                .child(SoftButton::new("notify", "Notify").on_press(|window, cx| {
                    window.push_notification("Backup saved to Documents", cx);
                }))
                .into_any_element(),
            row("Button", 40., cx)
                .child(Button::new("k1").label("Default"))
                .child(Button::new("k2").primary().label("Primary"))
                .child(Button::new("k3").danger().label("Danger"))
                .child(Button::new("k4").ghost().label("Ghost"))
                .into_any_element(),
            row("Input, checkbox, spinner", 40., cx)
                .child(div().w(px(240.)).child(Input::new(&self.kit_input)))
                .child(Checkbox::new("k5").checked(true).label("Checked"))
                .child(Spinner::new())
                .into_any_element(),
        ]
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let section = SECTIONS[self.section].1;
        let rows = section(self, window, cx);
        div()
            .id("gallery")
            .size_full()
            .overflow_y_scroll()
            .bg(cx.palette().background)
            .base_text()
            .text_color(cx.palette().foreground)
            .when(!self.bare, |this| this.child(self.header(cx)))
            .child(div().px(px(32.)).py(space::XXL).children(rows))
    }
}

/// A labelled row of specimens of a fixed height, so that a picture of a
/// section can be laid over a picture of the design it is compared with.
fn row(label: &'static str, height: f32, cx: &App) -> Row {
    Row {
        label: div()
            .h(px(20.))
            .type_style(TypeStyle::new(12., 15., FontWeight::SEMIBOLD))
            .text_color(cx.palette().muted_foreground)
            .child(label),
        items: div().flex().items_center().gap(space::LG).h(px(height)),
    }
}

#[derive(IntoElement)]
struct Row {
    label: Div,
    items: Div,
}

impl ParentElement for Row {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.items.extend(elements);
    }
}

impl RenderOnce for Row {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().pb(space::XL).child(self.label).child(self.items)
    }
}

#[derive(Clone, Default)]
struct Options {
    dark: bool,
    graphite: bool,
    section: Option<usize>,
    hover: Option<Point<Pixels>>,
    click: Option<Point<Pixels>>,
    tabs: usize,
}

impl Options {
    fn parse() -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = std::env::args().skip(1);
        while let Some(name) = args.next() {
            if name == "--dark" {
                options.dark = true;
                continue;
            }
            if name == "--graphite" {
                options.graphite = true;
                continue;
            }
            let value = args.next().ok_or_else(|| format!("{name} needs a value"))?;
            match name.as_str() {
                "--section" => {
                    let section = SECTIONS.iter().position(|(name, _)| *name == value);
                    options.section = Some(section.ok_or_else(|| format!("no section {value}"))?);
                }
                "--hover" => options.hover = Some(position(&value)?),
                "--click" => options.click = Some(position(&value)?),
                "--tab" => options.tabs = value.parse().map_err(|_| "--tab needs a number")?,
                _ => return Err(format!("unknown option {name}")),
            }
        }
        Ok(options)
    }

    /// Does what a hand would do, for a window that is only photographed.
    fn act(&self, window: &mut Window, cx: &mut App) {
        if let Some(position) = self.hover.or(self.click) {
            let event = MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers: Modifiers::default(),
            };
            window.dispatch_event(event.to_platform_input(), cx);
        }
        if let Some(position) = self.click {
            let down = MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            };
            let up = MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
            };
            window.dispatch_event(down.to_platform_input(), cx);
            window.dispatch_event(up.to_platform_input(), cx);
        }
        for _ in 0..self.tabs {
            let event = KeyDownEvent {
                keystroke: Keystroke::parse("tab").expect("a key every platform has"),
                is_held: false,
                prefer_character_input: false,
            };
            window.dispatch_event(event.to_platform_input(), cx);
        }
    }
}

fn position(text: &str) -> Result<Point<Pixels>, String> {
    text.split_once(',')
        .and_then(|(x, y)| Some(point(px(x.parse().ok()?), px(y.parse().ok()?))))
        .ok_or_else(|| format!("not a position: {text}"))
}

fn main() {
    let options = Options::parse().unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(2);
    });
    gpui_kit::application()
        .with_assets(comicrd_ui::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            comicrd_ui::init(cx);
            if options.graphite {
                set_style(Style::Graphite, cx);
            }
            set_mode(
                if options.dark {
                    Mode::Dark
                } else {
                    Mode::Light
                },
                cx,
            );
            let window = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1440.), px(900.)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some(TITLE.into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let opened = gpui_kit::open_window(window, cx, {
                let options = options.clone();
                move |window, cx| cx.new(|cx| Gallery::new(&options, window, cx))
            });
            cx.spawn(async move |cx| {
                let Ok((window, _)) = opened.await else {
                    eprintln!("the window did not open");
                    return;
                };
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                _ = window.update(cx, |_, window, cx| options.act(window, cx));
            })
            .detach();
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        });
}
