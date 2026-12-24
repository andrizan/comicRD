//! What a new user sees instead of an empty library: what the app does, and
//! how a comic folder should look.

use comicrd_ui::{
    AppIcon, BadgeTone, PaletteExt as _, SoftBadge, SoftButton, SoftCard, SoftPill, SpacedText,
    TypeStyle, TypeStyled as _,
    tokens::{radius, size},
    weight,
};
use gpui_kit::{component::scroll::ScrollableElement as _, prelude::*, *};

use crate::{
    i18n::Strings,
    nav::{Navigate as _, Route},
    services::{ServicesExt as _, pick_library_folder},
};

const FORMATS: [&str; 7] = ["CBZ", "ZIP", "CBR", "RAR", "CB7", "CBT", "TAR"];

#[derive(IntoElement)]
pub struct Welcome {
    /// Width of the page.
    pub width: f32,
}

impl RenderOnce for Welcome {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = cx.strings();
        let wide = self.width >= 1000.;
        let narrow = self.width < 640.;
        let (intro, example) = (intro(text, narrow, cx), folder_example(text, cx));
        let content = if wide {
            div()
                .flex()
                .items_center()
                .gap(px(56.))
                .child(intro.w(relative(0.52)).flex_none())
                .child(div().flex_1().min_w_0().child(example))
        } else {
            div().flex().flex_col().gap_10().child(intro).child(example)
        };
        div()
            .id("welcome")
            .size_full()
            .px(px(if narrow { 16. } else { 48. }))
            .pt_10()
            .pb(px(72.))
            .flex()
            .flex_col()
            .items_center()
            .child(div().w_full().max_w(px(1120.)).child(content))
            .overflow_y_scrollbar()
    }
}

fn intro(text: &Strings, narrow: bool, cx: &App) -> Div {
    let palette = *cx.palette();
    let hero = if narrow {
        TypeStyle::HERO_COMPACT
    } else {
        TypeStyle::HERO
    };
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap_6()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .h(px(36.))
                .pl_3()
                .pr(px(14.))
                .rounded(radius::pill())
                .bg(palette.secondary)
                .child(AppIcon::Offline.draw(px(16.), palette.secondary_foreground))
                .child(
                    div()
                        .type_style(TypeStyle::PILL.weight(FontWeight::BOLD))
                        .text_color(palette.secondary_foreground)
                        .child(text.works_offline),
                ),
        )
        .child(
            div()
                .w_full()
                .text_color(palette.foreground)
                .child(SpacedText::new(text.welcome_title, hero.letter_spacing).type_style(hero)),
        )
        .child(
            div()
                .max_w(px(520.))
                .type_style(TypeStyle::LEAD)
                .text_color(palette.muted_foreground)
                .child(text.welcome_body),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x_6()
                .gap_y_3()
                .child(
                    SoftButton::new("pick-folder", text.pick_comic_folder)
                        .primary()
                        .icon(AppIcon::FolderOpen)
                        .height(size::control_extra_large())
                        .on_press(|_, cx| pick_library_folder(cx)),
                )
                .child(
                    SoftButton::new("have-backup", text.have_backup_import)
                        .text()
                        .on_press(|_, cx| cx.go(Route::Settings)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .pr_1()
                        .type_style(TypeStyle::PILL)
                        .text_color(palette.muted_foreground)
                        .child(text.supported),
                )
                .child(SoftPill::new(text.image_folder))
                .children(FORMATS.map(SoftPill::new)),
        )
}

fn folder_example(text: &Strings, cx: &App) -> impl IntoElement + use<> {
    let palette = *cx.palette();
    let comic = palette.secondary_foreground;
    let chapter = palette.badge_new_foreground;
    let row = |depth: f32, icon: AppIcon, ink: Hsla, name: &'static str, tag: SoftBadge| {
        div()
            .flex()
            .items_center()
            .gap_3()
            .min_h(px(44.))
            .mb_1()
            .pl(px(12. + depth * 24.))
            .pr_3()
            .py(px(6.))
            .rounded(radius::tile())
            .child(icon.draw(px(20.), ink))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .type_style(TypeStyle::new(15., 19., FontWeight::SEMIBOLD))
                    .text_color(palette.foreground)
                    .child(name),
            )
            .child(tag)
    };
    let title = || SoftBadge::new(text.one_title_tag).tone(BadgeTone::Accent);
    let part = || SoftBadge::new(text.chapter_tag).tone(BadgeTone::Amber);
    SoftCard::new()
        .radius(radius::extra_large())
        .p(px(28.))
        .child(
            div().text_color(palette.foreground).child(
                SpacedText::new(text.folder_structure_title, TypeStyle::PANEL.letter_spacing)
                    .type_style(TypeStyle::PANEL),
            ),
        )
        .child(
            div()
                .mt_5()
                .flex()
                .flex_col()
                .child(
                    row(
                        0.,
                        AppIcon::Folder,
                        comic,
                        text.library,
                        SoftBadge::new(text.library_folder_tag),
                    )
                    .bg(palette.muted)
                    .font_weight(weight(FontWeight::BOLD)),
                )
                .child(row(1., AppIcon::Folder, comic, "The Dusk Keeper", title()))
                .child(row(2., AppIcon::Folder, chapter, "Chapter 01", part()))
                .child(row(2., AppIcon::Folder, chapter, "Chapter 02", part()))
                .child(row(
                    2.,
                    AppIcon::FileArchive,
                    chapter,
                    "Chapter 03.cbz",
                    part(),
                ))
                .child(row(
                    1.,
                    AppIcon::FileArchive,
                    comic,
                    "City Under the Rain.cbz",
                    title(),
                )),
        )
        .child(
            div()
                .mt_5()
                .type_style(TypeStyle::CAPTION)
                .text_color(palette.muted_foreground)
                .child(text.folder_structure_note),
        )
}
