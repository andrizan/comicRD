//! The sections of the settings page.

use comicrd_ui::{
    AppIcon, PaletteExt as _, Segment, SoftButton, SoftCard, SoftIconButton, SoftProgressBar,
    SoftSegmented, SoftSwitch, Style, TypeStyle, TypeStyled as _,
    tokens::{radius, size},
};
use gpui_kit::{
    component::{
        ActiveTheme as _,
        input::{Input, InputState},
        spinner::Spinner,
    },
    prelude::*,
    *,
};

use super::{
    rows::{Row, Scale, Tone, card, status_line},
    store::{Outcome, SettingsStore, scan_outcome},
};
use crate::{
    format,
    i18n::{Locale, Strings},
    prefs::{Appearance, PAGE_GAP_RANGE, Prefs, ZOOM_RANGE},
    services::{
        ServicesExt as _, pick_library_folder,
        update::{Release, Status, Updates},
    },
};

const REPOSITORY: &str = "https://github.com/andrizan/comicRD";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Library,
    Reader,
    Appearance,
    Data,
    About,
}

impl Section {
    pub const ALL: [Self; 5] = [
        Self::Library,
        Self::Reader,
        Self::Appearance,
        Self::Data,
        Self::About,
    ];

    pub fn title(self, text: &Strings) -> &'static str {
        match self {
            Self::Library => text.library_section,
            Self::Reader => text.reader_section,
            Self::Appearance => text.appearance_section,
            Self::Data => text.data_section,
            Self::About => text.update_about_section,
        }
    }

    pub fn draw(
        self,
        store: &Entity<SettingsStore>,
        folder: &Entity<InputState>,
        width: f32,
        cx: &App,
    ) -> AnyElement {
        let text = cx.strings();
        match self {
            Self::Library => library(store, folder, width, text, cx).into_any_element(),
            Self::Reader => reader(width, text, cx).into_any_element(),
            Self::Appearance => appearance(width, text, cx).into_any_element(),
            Self::Data => data(store, width, text, cx).into_any_element(),
            Self::About => about(width, text, cx).into_any_element(),
        }
    }
}

fn act(
    store: &Entity<SettingsStore>,
    action: fn(&mut SettingsStore, &mut Context<SettingsStore>),
) -> impl Fn(&mut Window, &mut App) + 'static {
    let store = store.clone();
    move |_, cx| store.update(cx, action)
}

/// Makes what is typed into the folder field the library.
pub fn store_folder(folder: &Entity<InputState>, cx: &mut App) {
    let path = folder.read(cx).value().to_string();
    cx.set_library_folder(path).detach();
}

// --- library -----------------------------------------------------------

fn library(
    store: &Entity<SettingsStore>,
    folder: &Entity<InputState>,
    width: f32,
    text: &Strings,
    cx: &App,
) -> SoftCard {
    let palette = *cx.palette();
    let this = store.read(cx);
    let status = match (this.status().value(), this.status().error()) {
        (_, Some(error)) => Some((error.to_string(), Tone::Error)),
        (Some(status), None) if !status.configured => {
            Some((text.not_configured.to_string(), Tone::Muted))
        }
        (Some(status), None) => Some(match &status.error {
            Some(error) => (error.clone(), Tone::Error),
            None => (
                this.titles().map_or_else(
                    || text.connected.to_string(),
                    |titles| {
                        format!(
                            "{} · {}",
                            text.connected,
                            (text.titles_count_template)(titles)
                        )
                    },
                ),
                Tone::Success,
            ),
        }),
        (None, None) => None,
    };
    let saved = folder.clone();
    let field = div()
        .flex()
        .items_center()
        .h(size::control())
        .pl_4()
        .rounded(radius::control())
        .bg(palette.muted)
        .child(
            div().flex_1().min_w_0().child(
                Input::new(folder)
                    .appearance(false)
                    .p_0()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(px(13.)),
            ),
        )
        .child(
            SoftIconButton::new("save-folder", AppIcon::Save, text.save)
                .ghost()
                .icon_size(px(16.))
                .on_press(move |_, cx| store_folder(&saved, cx)),
        );
    let source = Row::new(
        text.library_source,
        div()
            .flex()
            .gap_3()
            .child(
                SoftButton::new("change-folder", text.change_folder)
                    .soft()
                    .icon(AppIcon::FolderOpen)
                    .on_press(|_, cx| pick_library_folder(cx)),
            )
            .child(
                SoftIconButton::new(
                    "refresh-status",
                    AppIcon::Refresh,
                    text.refresh_source_status,
                )
                .on_press(act(store, SettingsStore::reload)),
            ),
    )
    .description(text.library_source_description)
    .below(Some(
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(field)
            .children(status.map(|(line, tone)| status_line(line, tone, true, cx))),
    ));
    card([source, scan(text, cx)], width, cx)
}

fn scan(text: &Strings, cx: &App) -> Row {
    let palette = *cx.palette();
    let scan = cx.services().scan.clone();
    let status = scan.read(cx).status();
    let button = if status.running {
        SoftButton::new("cancel-scan", text.cancel)
            .text()
            .on_press(move |_, cx| scan.update(cx, |scan, cx| scan.cancel(cx)))
    } else {
        SoftButton::new("scan", text.scan_library)
            .soft()
            .icon(AppIcon::Refresh)
            .on_press({
                let scan = scan.clone();
                move |_, cx| scan.update(cx, |scan, cx| scan.start(cx))
            })
    };
    let status = cx.services().scan.read(cx).status();
    let below = if status.running {
        let progress = status.progress.as_ref().filter(|it| it.total > 0);
        let line = progress.map_or_else(
            || text.scanning.to_string(),
            |it| (text.scan_progress_template)(it.processed, it.total),
        );
        let share = progress.map_or(0., |it| it.processed as f32 / it.total as f32);
        let path = progress
            .map(|it| it.current_path.clone())
            .filter(|path| !path.is_empty());
        Some(
            div()
                .child(
                    div()
                        .type_style(TypeStyle::CAPTION.weight(FontWeight::BOLD))
                        .text_color(palette.foreground)
                        .child(line),
                )
                .child(
                    div().mt_2().child(
                        SoftProgressBar::new(share)
                            .height(px(8.))
                            .label("scan-progress", text.scan_progress),
                    ),
                )
                .children(path.map(|path| {
                    div()
                        .mt(px(6.))
                        .truncate()
                        .type_style(TypeStyle::new(12., 18., FontWeight::MEDIUM))
                        .text_color(palette.muted_foreground)
                        .child(path)
                }))
                .into_any_element(),
        )
    } else {
        scan_outcome(status, text).map(|it| {
            let tone = if it.failed { Tone::Error } else { Tone::Muted };
            status_line(it.line, tone, false, cx).into_any_element()
        })
    };
    Row::new(text.scan_library, button)
        .description(text.scan_library_description)
        .below(below)
}

// --- reader and appearance ---------------------------------------------

fn switch(
    id: &'static str,
    title: &'static str,
    description: &'static str,
    on: bool,
    store: fn(&mut Prefs, bool),
) -> Row {
    Row::new(
        title,
        SoftSwitch::new(id, title, on)
            .on_change(move |on, _, cx| cx.update_prefs(|prefs| store(prefs, on))),
    )
    .description(description)
}

fn reader(width: f32, text: &Strings, cx: &App) -> SoftCard {
    let prefs = cx.prefs();
    let zoom = Scale {
        id: "zoom",
        title: text.default_zoom,
        description: text.default_zoom_description,
        shown: format!("{:.0}%", prefs.zoom * 100.),
        value: prefs.zoom,
        range: ZOOM_RANGE,
        step: 0.05,
    };
    let gap = Scale {
        id: "page-gap",
        title: text.page_gap,
        description: text.page_gap_description,
        shown: format!("{:.0} px", prefs.page_gap),
        value: prefs.page_gap,
        range: PAGE_GAP_RANGE,
        step: 5.,
    };
    card(
        [
            zoom.row(|zoom, cx| cx.update_prefs(|prefs| prefs.zoom = zoom), cx),
            gap.row(|gap, cx| cx.update_prefs(|prefs| prefs.page_gap = gap), cx),
            switch(
                "unlimited-scroll",
                text.unlimited_scroll,
                text.unlimited_scroll_description,
                prefs.unlimited_scroll,
                |prefs, on| prefs.unlimited_scroll = on,
            ),
            switch(
                "force-portrait",
                text.force_portrait,
                text.force_portrait_description,
                prefs.force_portrait,
                |prefs, on| prefs.force_portrait = on,
            ),
        ],
        width,
        cx,
    )
}

fn appearance(width: f32, text: &Strings, cx: &App) -> SoftCard {
    let prefs = cx.prefs();
    let style = SoftSegmented::new("style", prefs.style)
        .segment(Segment::new(Style::Soft, text.style_soft))
        .segment(Segment::new(Style::Graphite, text.style_graphite))
        .on_change(|style, _, cx| cx.update_prefs(|prefs| prefs.style = style));
    let theme = SoftSegmented::new("appearance", prefs.appearance)
        .segment(Segment::new(Appearance::System, text.theme_system).icon(AppIcon::Monitor))
        .segment(Segment::new(Appearance::Light, text.theme_light).icon(AppIcon::Sun))
        .segment(Segment::new(Appearance::Dark, text.theme_dark).icon(AppIcon::Moon))
        .on_change(|appearance, _, cx| {
            cx.update_prefs(|prefs| prefs.appearance = appearance);
        });
    let language = SoftSegmented::new("language", prefs.locale)
        .segment(Segment::new(Locale::Id, text.indonesian))
        .segment(Segment::new(Locale::En, text.english))
        .on_change(|locale, _, cx| cx.update_prefs(|prefs| prefs.locale = locale));
    card(
        [
            Row::new(text.style, style).description(text.style_description),
            Row::new(text.theme, theme).description(text.theme_description),
            Row::new(text.locale, language).description(text.locale_description),
        ],
        width,
        cx,
    )
}

// --- data --------------------------------------------------------------

fn data(store: &Entity<SettingsStore>, width: f32, text: &Strings, cx: &App) -> SoftCard {
    let palette = *cx.palette();
    let this = store.read(cx);
    let line = |outcome: &Option<Outcome>, done: &'static str| {
        outcome.as_ref().map(|outcome| match outcome {
            Outcome::Done => status_line(done, Tone::Success, false, cx),
            Outcome::Failed(error) => status_line(error.clone(), Tone::Error, false, cx),
        })
    };
    let export = Row::new(
        text.export_backup,
        SoftButton::new("export", text.export_action)
            .soft()
            .icon(AppIcon::Download)
            .on_press(act(store, SettingsStore::export)),
    )
    .description(text.export_backup_description)
    .below(line(&this.exported, text.backup_exported));
    let import = Row::new(
        text.import_backup,
        SoftButton::new("import", text.import_action)
            .soft()
            .icon(AppIcon::Upload)
            .on_press(act(store, SettingsStore::import)),
    )
    .description(text.import_backup_description)
    .below(line(&this.imported, text.backup_imported));

    let description = match this.database_size() {
        Some(size) => format!(
            "{} · {} {}",
            text.optimize_data_description,
            text.database_size,
            format::bytes(size)
        ),
        None => text.optimize_data_description.to_string(),
    };
    let control = if this.optimizing {
        waiting()
    } else {
        SoftButton::new("optimize", text.optimize_action)
            .soft()
            .icon(AppIcon::Database)
            .on_press(act(store, SettingsStore::optimize))
            .into_any_element()
    };
    let result = this.optimized.as_ref().map(|result| match result {
        Err(error) => status_line(error.clone(), Tone::Error, false, cx).into_any_element(),
        Ok(lines) => div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(status_line(
                text.optimize_data_completed,
                Tone::Success,
                false,
                cx,
            ))
            .children(lines.iter().map(|line| {
                div()
                    .type_style(TypeStyle::SMALL)
                    .text_color(palette.muted_foreground)
                    .child(line.clone())
            }))
            .into_any_element(),
    });
    let optimize = Row::new(text.optimize_data, control)
        .description(description)
        .below(result);
    card([export, import, optimize], width, cx)
}

/// In the place of a button whose work is under way.
fn waiting() -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .size(size::control())
        .child(Spinner::new())
        .into_any_element()
}

// --- about -------------------------------------------------------------

/// What an update brings, and the way to it. A copy that can update itself
/// does; for the others the browser downloads the file.
fn update_offer(
    updates: &Entity<Updates>,
    status: &Status,
    text: &Strings,
    cx: &App,
) -> Option<Div> {
    let palette = *cx.palette();
    let release = status.release()?;
    let act = |action: fn(&mut Updates, &mut Context<Updates>)| {
        let updates = updates.clone();
        move |_: &mut Window, cx: &mut App| updates.update(cx, action)
    };
    let open = |url: &str| {
        let url = url.to_string();
        move |_: &mut Window, cx: &mut App| cx.open_url(&url)
    };
    let next = if let Status::Downloading(_, share) = status {
        let line = (text.update_downloading_template)((share * 100.).round() as u32);
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(SoftProgressBar::new(*share))
            .child(
                div()
                    .type_style(TypeStyle::SMALL.weight(FontWeight::SEMIBOLD))
                    .text_color(palette.muted_foreground)
                    .child(line),
            )
    } else {
        let main = if !updates.read(cx).can_install(release) {
            SoftButton::new("download-release", text.download_update)
                .icon(AppIcon::Download)
                .on_press(open(&release.package_url))
        } else if matches!(status, Status::Ready(..)) {
            SoftButton::new("install-update", text.restart_and_install)
                .icon(AppIcon::Restart)
                .on_press(act(Updates::install))
        } else {
            SoftButton::new("download-update", text.update_now)
                .icon(AppIcon::Download)
                .on_press(act(Updates::download))
        };
        div()
            .flex()
            .flex_wrap()
            .gap(px(10.))
            .child(main.primary())
            .child(
                SoftButton::new("view-release", text.view_release)
                    .icon(AppIcon::ExternalLink)
                    .on_press(open(&release.page)),
            )
            // Not once it is downloaded: then the question is only when.
            .when(!matches!(status, Status::Ready(..)), |this| {
                this.child(
                    SoftButton::new("ignore-release", text.ignore_update)
                        .text()
                        .on_press(act(Updates::ignore)),
                )
            })
    };
    let notes = (!release.notes.is_empty()).then(|| {
        div()
            .id("release-notes")
            .mb_3()
            .max_h(px(140.))
            .overflow_y_scroll()
            .p(px(14.))
            .rounded(radius::control())
            .bg(palette.muted)
            .type_style(TypeStyle::SMALL)
            .text_color(palette.muted_foreground)
            .child(release.notes.clone())
    });
    Some(div().children(notes).child(next))
}

fn about(width: f32, text: &Strings, cx: &App) -> SoftCard {
    let updates = cx.services().updates.clone();
    let status = updates.read(cx).status().clone();
    let version_of = |label: &str, release: &Release| format!("{label}: v{}", release.version);
    let line = match &status {
        Status::Idle => None,
        Status::Checking => Some((text.checking_for_updates.to_string(), Tone::Muted)),
        Status::UpToDate => Some((text.app_up_to_date.to_string(), Tone::Success)),
        Status::CheckFailed => Some((text.update_check_failed.to_string(), Tone::Error)),
        Status::Available(release) | Status::Downloading(release, _) => {
            Some((version_of(text.update_available, release), Tone::Accent))
        }
        Status::Ready(release, _) => Some((version_of(text.update_ready, release), Tone::Accent)),
        Status::DownloadFailed(_) => Some((text.update_download_failed.to_string(), Tone::Error)),
    };
    let control = if matches!(status, Status::Checking | Status::Downloading(..)) {
        waiting()
    } else {
        SoftButton::new("check-updates", text.check_for_updates)
            .soft()
            .on_press({
                let updates = updates.clone();
                move |_, cx| updates.update(cx, |updates, cx| updates.check(cx))
            })
            .into_any_element()
    };
    let version = Row::new(
        format!("{} {}", text.app_name, env!("CARGO_PKG_VERSION")),
        control,
    )
    .description(div().children(line.map(|(line, tone)| status_line(line, tone, false, cx))))
    .below(update_offer(&updates, &status, text, cx));
    let project = Row::new(
        text.about_section,
        SoftButton::new("repository", text.view_on_github)
            .text()
            .icon(AppIcon::Code)
            .on_press(|_, cx| cx.open_url(REPOSITORY)),
    )
    .description(text.about_description);
    card([version, project], width, cx)
}
