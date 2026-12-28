//! A comic as a card: a cover in the grid, or a line in the list.

use comicrd_ui::{
    AppIcon, BadgeTone, Cover, HoverCard, MenuItem, MenuState, PaletteExt as _, Pressable,
    SoftBadge, SoftIconButton, SoftMenu, SoftProgressBar, Style, TooltipExt as _, TypeStyle,
    TypeStyled as _, lifted_surface, motion, pick, shadow, style,
    tokens::{radius, ring},
    weight,
};
use gpui_kit::{base::TestSupportExt as _, prelude::*, *};

use super::model::Card;
use crate::{
    deletion::ask_for_comic,
    format,
    nav::{Navigate as _, Route},
    platform::open::show_in_file_manager,
    services::ServicesExt as _,
};

/// Height of a card in the list.
pub const ROW_HEIGHT: f32 = 147.;

/// From the edge of a card in the grid to its cover, the ring included. In
/// Graphite the cover is the top of the card.
fn inset() -> f32 {
    pick(10., 0.)
}

/// From the edge of a card in the grid to the text under the cover, clear of
/// the card's round corners.
fn text_inset() -> f32 {
    pick(14., 12.)
}

/// Under the cover: one line of title over the chapter count, and the room
/// around them.
const CAPTION_HEIGHT: f32 = 10. + 20. + 2. + 18. + 12.;
const GRID_TITLE: TypeStyle = TypeStyle::new(14., 20., FontWeight::BOLD);

/// Width of the cover in a card of the grid.
fn cover_width(card: f32) -> f32 {
    card - 2. * inset()
}

/// Height of a card in the grid.
pub fn grid_card_height(width: f32) -> f32 {
    inset() + cover_width(width) * 1.5 + CAPTION_HEIGHT
}

/// Whether the title of a card in the grid is cut off.
fn is_cut(title: &str, width: f32, window: &Window) -> bool {
    let mut style = window.text_style();
    style.font_weight = weight(GRID_TITLE.weight);
    let run = style.to_run(title.len());
    let room = px(width - 2. * text_inset());
    window
        .text_system()
        .shape_text(
            title.to_string().into(),
            GRID_TITLE.size,
            &[run],
            None,
            None,
        )
        .is_ok_and(|lines| lines.len() > 1 || lines.iter().any(|line| line.width() > room))
}

/// The picture on a comic's cover, for a box `width` logical pixels wide.
pub fn cover_image(
    path: &str,
    width: f32,
    window: &Window,
    cx: &mut App,
) -> Option<std::sync::Arc<RenderImage>> {
    let covers = cx.services().covers.clone();
    let wanted = width * window.scale_factor();
    covers.update(cx, |covers, cx| covers.get(path, wanted, cx))
}

fn toggle_favorite(card: &Card) -> impl Fn(&mut Window, &mut App) + 'static {
    let (path, on) = (card.path.clone(), !card.favorite);
    move |_, cx| {
        cx.backend().set_favorite(path.clone(), on, cx).detach();
        cx.stop_propagation();
    }
}

fn menu_items(card: &Card) -> impl FnOnce(&mut Window, &mut App) -> Vec<MenuItem> + 'static {
    let (title, path) = (card.title.clone(), card.path.clone());
    move |_, cx| {
        let text = cx.strings();
        let (copied, deleted, deleted_title) = (path.clone(), path.clone(), title.clone());
        vec![
            MenuItem::new(text.copy_title, move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(title.clone()));
            })
            .icon(AppIcon::CopyTitle),
            MenuItem::new(text.copy_path, move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
            })
            .icon(AppIcon::CopyPath),
            MenuItem::new(text.open_folder, move |_, cx| {
                show_in_file_manager(&path, cx);
            })
            .icon(AppIcon::FolderOpen),
            MenuItem::separator(),
            MenuItem::new(text.move_to_trash, move |window, cx| {
                ask_for_comic(deleted.clone(), &deleted_title, window, cx);
            })
            .icon(AppIcon::Trash),
        ]
    }
}

/// Keeps a press on a control inside a card from opening the card.
fn shield(id: &'static str, child: impl IntoElement) -> impl IntoElement {
    div()
        .id(id)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(child)
}

/// A button on a cover: a dark disc, 32 pixels wide in a 44 pixel target.
fn cover_button(
    id: &'static str,
    icon: AppIcon,
    label: &'static str,
    color: Hsla,
    cx: &App,
) -> Pressable {
    Pressable::new(id)
        .label(label)
        .tooltip(label)
        .flex()
        .items_center()
        .justify_center()
        .size(px(44.))
        .rounded(radius::round(px(44.)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(32.))
                .rounded(radius::round(px(32.)))
                .bg(cx.palette().on_cover.scrim)
                .child(icon.draw(px(16.), color)),
        )
}

/// A card with the cover, and under it the title and the chapter count.
#[derive(IntoElement)]
pub struct GridCard {
    card: Card,
    width: f32,
}

impl GridCard {
    pub fn new(card: Card, width: f32) -> Self {
        Self { card, width }
    }
}

impl RenderOnce for GridCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { card, width } = self;
        let id = ElementId::from(SharedString::from(format!("comic:{}", card.path)));
        let hovered = window.use_keyed_state((id.clone(), "hovered"), cx, |_, _| false);
        let menu = window.use_keyed_state((id.clone(), "menu"), cx, |_, cx| MenuState::new(cx));
        let focus = window
            .use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let active = *hovered.read(cx) || focused || menu.read(cx).is_open();
        let lift = motion::progress((id.clone(), "lift"), active, motion::FAST, window, cx);
        let image = cover_image(&card.path, cover_width(width), window, cx);
        let (text, palette) = (cx.strings(), *cx.palette());
        // What is cut off is shown whole under the card. A menu that is open
        // lies there too.
        let full_title = (!menu.read(cx).is_open() && is_cut(&card.title, width, window))
            .then(|| card.title.clone());

        let star = (active || card.favorite).then(|| {
            let (label, color) = if card.favorite {
                (text.remove_favorite, palette.on_cover.star)
            } else {
                (text.add_favorite, white())
            };
            div().absolute().top_0p5().right_0p5().child(shield(
                "favorite",
                cover_button("star", AppIcon::Star, label, color, cx)
                    .toggled(card.favorite)
                    .on_press(toggle_favorite(&card)),
            ))
        });
        let more = active.then(|| {
            let toggled = menu.clone();
            let trigger = cover_button("more", AppIcon::More, text.menu, white(), cx).on_press(
                move |window, cx| {
                    toggled.update(cx, |menu, cx| menu.toggle(window, cx));
                    cx.stop_propagation();
                },
            );
            div()
                .absolute()
                .right_0p5()
                .bottom(px(if card.begun { 18. } else { 2. }))
                .child(shield(
                    "actions",
                    SoftMenu::new("card-menu", trigger)
                        .state(&menu)
                        .anchor(Anchor::TopRight)
                        .items(menu_items(&card)),
                ))
        });
        let progress = card.begun.then(|| {
            div().absolute().left_3().right_3().bottom_3().child(
                SoftProgressBar::new(card.progress())
                    .height(px(5.))
                    .color(palette.on_cover.progress)
                    .track_color(palette.on_cover.progress_track),
            )
        });
        let badge = card.is_new.then(|| {
            div()
                .absolute()
                .top_2p5()
                .left_2p5()
                .child(SoftBadge::new(text.new_badge).tone(BadgeTone::Amber))
        });

        // The surface leaves room for its ring all around. A cover that
        // reaches the edge goes under the ring, which is drawn over it.
        let padding = (px(inset()) - ring()).max(px(0.));
        let reach = (ring() - px(inset())).max(px(0.));
        // Its corners run along the ones of the card.
        let corner = radius::card() - px(inset());
        let picture = Cover::new().image(image).size_full();
        let cover = div()
            .relative()
            .flex_none()
            .mt(-reach)
            .mx(-reach)
            .h(px(cover_width(width) * 1.5))
            .child(match style() {
                Style::Soft => picture.radius(corner),
                Style::Graphite => picture.top_radius(corner),
            })
            .children(badge)
            .children(star)
            .children(more)
            .children(progress);
        let caption = div()
            .mt(px(10.))
            .px(px(text_inset()) - ring() - padding)
            .child(
                div()
                    .truncate()
                    .type_style(GRID_TITLE)
                    .text_color(palette.foreground)
                    .child(card.title.clone()),
            )
            .child(
                div()
                    .mt(px(2.))
                    .truncate()
                    .type_style(TypeStyle::SMALL)
                    .figures()
                    .text_color(palette.muted_foreground)
                    .child(card.summary(text)),
            );

        let opened = card.path.clone();
        div()
            .id(id)
            .test_support()
            .track_focus(&focus.tab_stop(true))
            .role(Role::Button)
            .aria_label(card.title.clone())
            .w(px(width))
            .h(px(grid_card_height(width)))
            .cursor_pointer()
            .on_hover(move |entered, _, cx| {
                let entered = *entered;
                hovered.update(cx, |hovered, cx| {
                    if *hovered != entered {
                        *hovered = entered;
                        cx.notify();
                    }
                });
            })
            .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                menu.update(cx, |menu, cx| menu.open(window, cx));
            })
            .on_click(move |_, _, cx| cx.go(Route::Comic(opened.clone())))
            .when_some(full_title, |this, title| this.soft_tooltip_below(title))
            .child(
                lifted_surface(radius::card(), lift, window, cx)
                    .p(padding)
                    .child(cover)
                    .child(caption),
            )
    }
}

/// A comic as one line: cover, facts, progress and actions.
#[derive(IntoElement)]
pub struct RowCard {
    card: Card,
    /// Room for the progress beside the title instead of under it.
    wide: bool,
}

impl RowCard {
    pub fn new(card: Card, width: f32) -> Self {
        Self {
            card,
            wide: width >= 784.,
        }
    }
}

/// Where the progress of a row goes, and how it is drawn there.
pub fn beside_or_under(
    wide: bool,
    width: f32,
    facts: Div,
    progress: impl IntoElement,
) -> (Div, Option<Div>) {
    if wide {
        let beside = div().flex_none().ml_3().w(px(width)).child(progress);
        (facts, Some(beside))
    } else {
        (facts.child(div().mt_3().child(progress)), None)
    }
}

/// The small cover at the start of a row.
pub fn row_cover(path: &str, window: &Window, cx: &mut App) -> impl IntoElement + use<> {
    let image = cover_image(path, 80., window, cx);
    div()
        .flex_none()
        .w(px(80.))
        .h(px(120.))
        .rounded(radius::control())
        .shadow(shadow::control(cx.palette()))
        .child(
            Cover::new()
                .image(image)
                .radius(radius::control())
                .size_full(),
        )
}

impl RenderOnce for RowCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { card, wide } = self;
        let cover = row_cover(&card.path, window, cx);
        let (text, palette) = (cx.strings(), *cx.palette());
        let share = if card.begun {
            div()
                .type_style(TypeStyle::new(14., 20., FontWeight::EXTRA_BOLD))
                .text_color(palette.secondary_foreground)
                .child(format!("{}%", card.percent()))
        } else {
            div()
                .type_style(TypeStyle::CAPTION.weight(FontWeight::SEMIBOLD))
                .text_color(palette.muted_foreground)
                .child(text.unread)
        };
        let progress = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .child(share)
                    .when(card.begun, |this| {
                        this.child(
                            div()
                                .type_style(TypeStyle::SMALL)
                                .text_color(palette.muted_foreground)
                                .child(card.summary(text)),
                        )
                    }),
            )
            .child(SoftProgressBar::new(card.progress()));
        let fact = |fact: String| {
            div()
                .type_style(TypeStyle::CAPTION)
                .text_color(palette.muted_foreground)
                .child(fact)
        };
        let count = if card.chapters > 0 {
            (text.chapters_count_template)(card.chapters)
        } else {
            text.unread.to_string()
        };
        let facts = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .type_style(TypeStyle::new(16., 24., FontWeight::BOLD))
                            .text_color(palette.foreground)
                            .child(card.title.clone()),
                    )
                    .when(card.is_new, |this| {
                        this.child(SoftBadge::new(text.new_badge).tone(BadgeTone::Amber))
                    }),
            )
            .child(
                div()
                    .mt_2()
                    .flex()
                    .flex_wrap()
                    .gap_x_4()
                    .child(fact(count))
                    .when(card.modified > 0, |this| {
                        this.child(fact(format::date(card.modified)))
                    })
                    .when(card.size > 0, |this| {
                        this.child(fact(format::bytes(card.size)))
                    }),
            );
        let (facts, beside) = beside_or_under(wide, 280., facts, progress);
        let (label, color) = if card.favorite {
            (text.remove_favorite, palette.star)
        } else {
            (text.add_favorite, palette.muted_foreground)
        };
        let opened = card.path.clone();
        HoverCard::new(SharedString::from(format!("comic:{}", card.path)))
            .label(card.title.clone())
            .on_press(move |_, cx| cx.go(Route::Comic(opened.clone())))
            .p_3()
            .flex()
            .items_center()
            .gap_4()
            .child(cover)
            .child(facts)
            .children(beside)
            .child(shield(
                "favorite",
                SoftIconButton::new("star", AppIcon::Star, label)
                    .ghost()
                    .round()
                    .icon_size(px(20.))
                    .color(color)
                    .toggled(card.favorite)
                    .on_press(toggle_favorite(&card)),
            ))
            .child(shield(
                "actions",
                SoftMenu::new(
                    "card-menu",
                    SoftIconButton::new("more", AppIcon::More, text.menu)
                        .ghost()
                        .round()
                        .icon_size(px(20.)),
                )
                .anchor(Anchor::TopRight)
                .items(menu_items(&card)),
            ))
    }
}
