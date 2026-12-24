//! Installs the palette into the Kit and switches between light and dark.

use std::rc::Rc;

use gpui_kit::base::set_popups_beyond_window;
use gpui_kit::component::{Theme, ThemeConfig, ThemeMode as KitMode};
use gpui_kit::{App, Global, Hsla, Rgba, SharedString, Subscription, Window, WindowAppearance};

use crate::{
    palette::{self, Palette},
    style::{self, Style},
    tokens::radius,
    typography::{FONT_FAMILY, MONO_FONT_FAMILY},
};

/// What the user chose.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Mode {
    /// Whatever the desktop uses, also when it changes later.
    #[default]
    System,
    Light,
    Dark,
}

struct Chosen(Mode);

impl Global for Chosen {}

/// Gives the Kit our two themes and applies the system's mode.
///
/// The Kit's supported ways in are a JSON theme file and the `ThemeConfig` it
/// parses into. Building the config from the palette skips the file, which
/// would repeat every colour and could disagree with it.
pub(crate) fn install(cx: &mut App) {
    style::set_current(Style::default());
    load(cx);
    // GPUI Fast can show a menu in a surface of its own that reaches past the
    // window. The design keeps menus inside it, where they slide back from an
    // edge, and that needs nothing from the desktop's window manager.
    set_popups_beyond_window(false, cx);
    set_mode(Mode::default(), cx);
}

/// Hands the Kit both modes of the style in use.
fn load(cx: &mut App) {
    Theme::update(cx, |theme| {
        theme.light_theme = Rc::new(config(KitMode::Light, palette::of_mode(false)));
        theme.dark_theme = Rc::new(config(KitMode::Dark, palette::of_mode(true)));
    });
}

/// Switches the whole app to another style, in the mode it is in.
pub fn set_style(style: Style, cx: &mut App) {
    style::set_current(style);
    load(cx);
    // Also makes every window draw itself again.
    Theme::change(Theme::global(cx).mode, None, cx);
}

/// Switches the whole app, the Kit's components included, in one step.
pub fn set_mode(mode: Mode, cx: &mut App) {
    cx.set_global(Chosen(mode));
    apply(cx.window_appearance(), cx);
}

/// The mode the user chose; see [`is_dark`] for the one in effect.
pub fn mode(cx: &App) -> Mode {
    cx.try_global::<Chosen>()
        .map(|chosen| chosen.0)
        .unwrap_or_default()
}

/// Whether the dark palette is showing.
pub fn is_dark(cx: &App) -> bool {
    Theme::global(cx).is_dark()
}

/// Keeps [`Mode::System`] in step with the desktop while `window` is open.
///
/// Also applies it at once: on Linux only a window knows the desktop's
/// setting, the application does not. Keep the subscription for as long as
/// the window lives.
#[must_use = "dropping the subscription stops following the system"]
pub fn follow_system(window: &mut Window, cx: &mut App) -> Subscription {
    if mode(cx) == Mode::System {
        apply(window.appearance(), cx);
    }
    window.observe_window_appearance(|window, cx| {
        if mode(cx) == Mode::System {
            apply(window.appearance(), cx);
        }
    })
}

fn apply(system: WindowAppearance, cx: &mut App) {
    let kit_mode = match mode(cx) {
        Mode::System => system.into(),
        Mode::Light => KitMode::Light,
        Mode::Dark => KitMode::Dark,
    };
    Theme::change(kit_mode, None, cx);
}

/// The Kit's theme for one palette.
///
/// Slots left out fall back to a neighbour the Kit picks, such as `popover`
/// for a menu's text or `primary` for a link; all of those end up on a colour
/// set here.
fn config(mode: KitMode, palette: &Palette) -> ThemeConfig {
    let hex =
        |color: Hsla| -> Option<SharedString> { Some(format!("#{:08x}", hex_rgba(color)).into()) };
    let soft = |color: Hsla, opacity: f32| hex(color.opacity(opacity));

    let mut config = ThemeConfig::default();
    let mode_name = if mode.is_dark() { "Dark" } else { "Light" };
    let style_name = style::pick("ComicRD", "ComicRD Graphite");
    config.name = format!("{style_name} {mode_name}").into();
    config.mode = mode;
    config.font_family = Some(FONT_FAMILY.into());
    config.mono_font_family = Some(MONO_FONT_FAMILY.into());
    config.radius = Some(f32::from(radius::popup()) as usize);
    config.radius_lg = Some(f32::from(radius::popup()) as usize);

    let colors = &mut config.colors;
    colors.background = hex(palette.background);
    colors.foreground = hex(palette.foreground);
    colors.border = hex(palette.border);
    colors.input = hex(palette.border);
    colors.ring = hex(palette.primary);
    colors.caret = hex(palette.primary);
    colors.selection = soft(palette.primary, 0.3);
    colors.overlay = hex(gpui_kit::black().opacity(0.2));

    colors.primary = hex(palette.primary);
    colors.primary_foreground = hex(palette.primary_foreground);
    colors.secondary = hex(palette.secondary);
    colors.secondary_foreground = hex(palette.secondary_foreground);
    colors.muted = hex(palette.muted);
    colors.muted_foreground = hex(palette.muted_foreground);
    colors.accent = hex(palette.secondary);
    colors.accent_foreground = hex(palette.foreground);
    colors.popover = hex(palette.card);
    colors.popover_foreground = hex(palette.foreground);
    colors.group_box = hex(palette.card);
    colors.list = hex(palette.card);
    colors.list_hover = hex(palette.secondary);

    // The Kit's plain button is our outline button.
    colors.button = hex(palette.card);
    colors.button_hover = hex(palette.muted);
    colors.button_active = hex(palette.secondary);

    colors.danger = hex(palette.destructive);
    colors.danger_foreground = hex(palette.destructive_foreground);
    colors.success = hex(palette.success);
    colors.success_foreground = hex(palette.card);
    colors.warning = hex(palette.star);
    colors.warning_foreground = hex(palette.card);
    colors.info = hex(palette.primary);
    colors.info_foreground = hex(palette.primary_foreground);

    colors.progress_bar = hex(palette.progress);
    colors.slider_bar = hex(palette.primary);
    colors.slider_thumb = hex(gpui_kit::white());
    colors.switch = hex(palette.progress_track);
    colors.switch_thumb = hex(gpui_kit::white());
    colors.skeleton = hex(palette.muted);
    colors.scrollbar = hex(gpui_kit::transparent_black());
    colors.scrollbar_thumb = soft(palette.muted_foreground, 0.4);
    colors.scrollbar_thumb_hover = soft(palette.muted_foreground, 0.65);

    // Dividers are hairlines; only a control's own outline is `border`.
    let line = hex(palette.line);
    colors.sidebar_border = line.clone();
    colors.title_bar_border = line.clone();
    colors.status_bar_border = line.clone();
    colors.table_row_border = line;
    colors.sidebar = hex(palette.background);
    colors.sidebar_accent = hex(palette.secondary);
    colors.sidebar_accent_foreground = hex(palette.secondary_foreground);
    colors.tab_bar_segmented = hex(palette.muted);
    config
}

/// `0xRRGGBBAA`, rounded: a plain conversion truncates and loses a step.
fn hex_rgba(color: Hsla) -> u32 {
    let color = Rgba::from(color);
    [color.r, color.g, color.b, color.a]
        .into_iter()
        .fold(0, |hex, channel| {
            (hex << 8) | (channel * 255.).round() as u32
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::{DARK, LIGHT};

    #[test]
    fn colours_are_written_without_losing_a_step() {
        let palette = &LIGHT;
        assert_eq!(hex_rgba(palette.primary), 0x6D5DD3FF);
        assert_eq!(hex_rgba(palette.shadow), 0x4A3FB047);
        assert_eq!(hex_rgba(DARK.background), 0x121018FF);
    }
}
