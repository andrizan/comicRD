//! What stands around the chapter list: the cover with its actions, the title
//! with what is known about the comic, and the progress card.

use comicrd_ui::{
    AppIcon, Confirm, Cover, MenuItem, PaletteExt as _, SoftButton, SoftCard, SoftIconButton,
    SoftMenu, SoftPill, SoftProgressBar, SpacedText, TypeStyle, TypeStyled as _, open_confirm,
    shadow,
    tokens::{radius, size},
    weight,
};
use gpui_kit::{component::ActiveTheme as _, prelude::*, *};

use super::{model::name_of, store::ComicStore};
use crate::{
    deletion::ask_for_comic,
    format,
    i18n::Strings,
    platform::open::show_in_file_manager,
    services::{ServicesExt as _, model::ComicMeta},
};

/// Lines of the summary shown until it is unfolded.
const SUMMARY_LINES: usize = 4;

/// The cover, `width` pixels wide.
pub fn cover(store: &Entity<ComicStore>, width: f32, window: &Window, cx: &mut App) -> Div {
    let path = store.read(cx).path().to_string();
    let covers = cx.services().covers.clone();
    let wanted = width * window.scale_factor();
    let image = covers.update(cx, |covers, cx| covers.get(&path, wanted, cx));
    div()
        .w(px(width))
        .h(px(width * 1.5))
        .rounded(radius::large())
        .shadow(shadow::card(cx.palette()))
        .child(
            Cover::new()
                .image(image)
                .radius(radius::large())
                .placeholder_size(px(48.))
                .size_full(),
        )
}

fn act(
    store: &Entity<ComicStore>,
    action: impl Fn(&mut ComicStore, &mut Context<ComicStore>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let store = store.clone();
    move |_, cx| store.update(cx, |store, cx| action(store, cx))
}

fn more_items(
    store: &Entity<ComicStore>,
) -> impl FnOnce(&mut Window, &mut App) -> Vec<MenuItem> + 'static {
    let store = store.clone();
    move |_, cx| {
        let text = cx.strings();
        let path = store.read(cx).path().to_string();
        let title = name_of(&path).to_string();
        let asked = title.clone();
        let reset = store.clone();
        let (deleted, deleted_title) = (path.clone(), title.clone());
        vec![
            MenuItem::new(text.copy_title, move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(title.clone()));
            })
            .icon(AppIcon::CopyTitle),
            MenuItem::new(text.copy_path, move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
            })
            .icon(AppIcon::CopyPath),
            MenuItem::separator(),
            MenuItem::new(
                text.mark_all_as_read,
                act(&store, ComicStore::mark_all_read),
            )
            .icon(AppIcon::CircleCheck),
            MenuItem::new(text.reset_progress, move |window, cx| {
                let confirm = Confirm::new(
                    text.reset_progress_title,
                    (text.reset_progress_body_template)(&asked),
                    text.cancel,
                    text.reset_progress,
                    act(&reset, ComicStore::reset_progress),
                )
                .icon(AppIcon::Restart);
                open_confirm(confirm, window, cx);
            })
            .icon(AppIcon::Restart),
            MenuItem::separator(),
            MenuItem::new(text.move_to_trash, move |window, cx| {
                ask_for_comic(deleted.clone(), &deleted_title, window, cx);
            })
            .icon(AppIcon::Trash),
        ]
    }
}

/// The buttons that go with the cover: under it in a column, or in a row that
/// wraps when the page is narrow.
pub fn actions(store: &Entity<ComicStore>, stacked: bool, cx: &App) -> Div {
    let (text, palette) = (cx.strings(), *cx.palette());
    let this = store.read(cx);
    let favorite = this.is_favorite();
    let label = this.resume(cx).map_or_else(
        || text.continue_reading.to_string(),
        |chapter| format!("{} {}", text.continue_reading, chapter.title),
    );
    let path = this.path().to_string();
    let open_folder = move |_: &mut Window, cx: &mut App| show_in_file_manager(&path, cx);
    let resume = SoftButton::new("continue", label)
        .primary()
        .large()
        .icon(AppIcon::Play)
        .on_press(act(store, ComicStore::continue_reading));
    let start = SoftButton::new("start", text.start_from_beginning)
        .soft()
        .height(if stacked {
            size::control_large()
        } else {
            size::control_medium()
        })
        .on_press(act(store, ComicStore::start_from_beginning));
    let star = SoftButton::new(
        "favorite",
        if favorite {
            text.remove_favorite
        } else {
            text.add_favorite
        },
    )
    .icon(AppIcon::Star)
    .toggled(favorite)
    .when(favorite, |button| button.icon_color(palette.star))
    .on_press(act(store, ComicStore::toggle_favorite));
    let more = SoftMenu::new(
        "comic-menu",
        SoftIconButton::new("more", AppIcon::More, text.more_actions),
    )
    .anchor(Anchor::TopRight)
    .items(more_items(store));
    if stacked {
        return div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .child(div().max_w_full().child(resume))
            .child(start)
            .child(star)
            .child(
                SoftButton::new("open-folder", text.open_folder)
                    .icon(AppIcon::FolderOpen)
                    .on_press(open_folder),
            )
            .child(more);
    }
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(resume.expand())
        .child(start.expand())
        .child(
            div()
                .flex()
                .gap(px(10.))
                .child(div().flex_1().min_w_0().child(star.expand()))
                .child(
                    SoftIconButton::new("open-folder", AppIcon::FolderOpen, text.open_folder)
                        .on_press(open_folder),
                )
                .child(more),
        )
}

/// "Writer: A · Art: B · Publisher · 2024".
fn credits(info: &ComicMeta, text: &Strings) -> String {
    let mut parts = Vec::new();
    if let Some(writer) = &info.writer {
        parts.push(format!("{}: {writer}", text.writer_label));
    }
    if let Some(artist) = &info.artist
        && info.writer.as_ref() != Some(artist)
    {
        parts.push(format!("{}: {artist}", text.artist_label));
    }
    parts.extend(info.publisher.clone());
    parts.extend(info.year.map(|year| year.to_string()));
    parts.join(" · ")
}

/// Whether `text` needs more lines than a folded summary has.
fn is_long(text: &str, style: TypeStyle, width: f32, window: &Window) -> bool {
    let mut font = window.text_style().font();
    font.weight = weight(style.weight);
    let run = TextRun {
        len: text.len(),
        font,
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let lines = window.text_system().shape_text(
        text.to_string().into(),
        style.size,
        &[run],
        Some(px(width)),
        None,
    );
    lines.is_ok_and(|lines| {
        let count: usize = lines
            .iter()
            .map(|line| line.wrap_boundaries().len() + 1)
            .sum();
        count > SUMMARY_LINES
    })
}

/// The title and what is known about the comic. `width` is the room it has.
pub fn header(
    store: &Entity<ComicStore>,
    width: f32,
    compact: bool,
    unfolded: bool,
    toggle_summary: impl Fn(&mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Div {
    let (text, palette) = (cx.strings(), *cx.palette());
    let this = store.read(cx);
    let stats = this.stats();
    let info = this.info();
    let title = name_of(this.path()).to_string();
    let style = if compact {
        TypeStyle::display_compact()
    } else {
        TypeStyle::display()
    };
    let credits = info.map(|info| credits(info, text)).unwrap_or_default();
    let summary = info.and_then(|info| info.summary.clone());
    let path = this.path().to_string();
    let copied = path.clone();
    let body = TypeStyle::BODY;
    let long = summary
        .as_deref()
        .is_some_and(|summary| is_long(summary, body, width, window));
    div()
        .w(px(width))
        .flex()
        .flex_col()
        .items_start()
        .child(
            div().w_full().text_color(palette.foreground).child(
                SpacedText::new(title, style.letter_spacing)
                    .max_lines(2)
                    .type_style(style),
            ),
        )
        .child(
            div()
                .mt(px(14.))
                .flex()
                .flex_wrap()
                .gap_2()
                .child(SoftPill::new((text.chapters_count_template)(
                    stats.chapters,
                )))
                .when(stats.size > 0, |this| {
                    this.child(SoftPill::new(format::bytes(stats.size)))
                })
                .children(
                    info.into_iter()
                        .flat_map(|info| info.genres.iter().cloned())
                        .map(SoftPill::new),
                ),
        )
        .when(!credits.is_empty(), |this| {
            this.child(
                div()
                    .mt(px(10.))
                    .type_style(TypeStyle::CAPTION.weight(FontWeight::SEMIBOLD))
                    .text_color(palette.muted_foreground)
                    .child(credits),
            )
        })
        .when_some(summary, |this, summary| {
            this.child(
                div()
                    .mt_3()
                    .w_full()
                    .type_style(body)
                    .text_color(palette.foreground)
                    .when(!unfolded, |this| {
                        this.line_clamp(SUMMARY_LINES).text_ellipsis()
                    })
                    .child(summary),
            )
            .when(long, |this| {
                this.child(
                    SoftButton::new(
                        "summary",
                        if unfolded {
                            text.show_less
                        } else {
                            text.show_more
                        },
                    )
                    .text()
                    .on_press(toggle_summary),
                )
            })
        })
        .child(
            div()
                .mt(px(14.))
                .max_w_full()
                .flex()
                .items_center()
                .h(size::control())
                .pl_4()
                .rounded(radius::control())
                .bg(palette.muted)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_size(px(12.5))
                        .font_weight(weight(FontWeight::MEDIUM))
                        .text_color(palette.muted_foreground)
                        .child(path),
                )
                .child(
                    SoftIconButton::new("copy-path", AppIcon::CopyPath, text.copy_path)
                        .ghost()
                        .icon_size(px(16.))
                        .on_press(move |_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                        }),
                ),
        )
}

/// How far the comic was read, and what was read last.
pub fn progress_card(store: &Entity<ComicStore>, width: f32, cx: &App) -> impl IntoElement + use<> {
    let (text, palette) = (cx.strings(), *cx.palette());
    let this = store.read(cx);
    let stats = this.stats();
    let last_read = this.history().map_or_else(
        || "–".to_string(),
        |entry| {
            format!(
                "{} · {}",
                entry.chapter_title,
                format::date(entry.updated_at)
            )
        },
    );
    let label = |label: &'static str| {
        div()
            .type_style(TypeStyle::CAPTION.weight(FontWeight::SEMIBOLD))
            .text_color(palette.muted_foreground)
            .child(label)
    };
    let percent = div()
        .flex_none()
        .min_w(px(110.))
        .child(label(text.reading_progress))
        .child(
            div().text_color(palette.secondary_foreground).child(
                SpacedText::new(
                    format!("{:.0}%", stats.progress() * 100.),
                    TypeStyle::FIGURE.letter_spacing,
                )
                .type_style(TypeStyle::FIGURE),
            ),
        );
    let bar = div()
        .flex_1()
        .min_w_0()
        .child(
            SoftProgressBar::new(stats.progress())
                .height(px(10.))
                .label("comic-progress", text.reading_progress),
        )
        .child(
            div()
                .mt(px(10.))
                .type_style(TypeStyle::CAPTION)
                .text_color(palette.muted_foreground)
                .child((text.chapters_done_template)(stats.read, stats.chapters)),
        );
    let last = div().min_w_0().child(label(text.last_read)).child(
        div()
            .truncate()
            .type_style(TypeStyle::new(15., 24., FontWeight::BOLD))
            .text_color(palette.foreground)
            .child(last_read),
    );
    let card = SoftCard::new().w(px(width)).px(px(26.)).py(px(22.)).flex();
    if width < 612. {
        card.flex_col()
            .gap_4()
            .child(percent)
            .child(bar.flex_none())
            .child(last)
    } else {
        card.items_center()
            .gap_6()
            .child(percent)
            .child(bar)
            .child(last.max_w(px(260.)))
    }
}

#[cfg(test)]
mod tests {
    use super::{ComicMeta, credits};
    use crate::i18n::EN;

    #[test]
    fn credits_name_each_person_once_and_leave_gaps_out() {
        let mut info = ComicMeta {
            series: None,
            summary: None,
            genres: Vec::new(),
            writer: Some("Ayu".to_string()),
            artist: Some("Ayu".to_string()),
            publisher: Some("Kita".to_string()),
            year: Some(2024),
        };
        assert_eq!(
            credits(&info, &EN),
            format!("{}: Ayu · Kita · 2024", EN.writer_label)
        );
        info.artist = Some("Budi".to_string());
        assert!(credits(&info, &EN).contains("Budi"));
        info.writer = None;
        info.artist = None;
        info.publisher = None;
        info.year = None;
        assert_eq!(credits(&info, &EN), "");
    }
}
