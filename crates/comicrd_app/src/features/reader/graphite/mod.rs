//! The controls of the Graphite reader: what is being read and where, in the
//! corners, and the tools in a column at the right. Only the rail of pages
//! stays while reading.

pub mod chapter_list;
mod panels;
pub mod rail;

use std::collections::HashSet;

use comicrd_reader::{Position, Target};
use comicrd_ui::{
    AppIcon, GlassIconButton, GlassPanel, Marked, Pressable, TypeStyle, TypeStyled as _,
    reader_palette, tokens::radius,
};
use gpui_kit::{prelude::*, *};

use super::{
    marks::MarkLevel,
    session::ChapterInfo,
    view::{Panel, ReaderView},
};
use crate::{page::PressExt as _, prefs::ZOOM_RANGE, services::ServicesExt as _};

/// From the sides of the window to the controls, and from its top and bottom.
const SIDE: f32 = 24.;
const END: f32 = 14.;
/// Where the tools start, under the row at the top, and with them the panels.
const TOOLS_TOP: f32 = 62.;
/// From the right side to a panel: past the tools.
const PANEL_RIGHT: f32 = 76.;
const PANEL_WIDTH: f32 = 320.;
/// How near to a group of controls the pointer brings them all back.
const NEAR: f32 = 32.;
/// The most room the groups take: the title, the chapters, the tools and the
/// row at the bottom.
const TITLE: (f32, f32) = (320., 42.);
const CHAPTERS: (f32, f32) = (190., 40.);
const TOOLS: (f32, f32) = (44., 254.);
const BOTTOM: (f32, f32) = (324., 40.);
/// How much one press zooms.
const ZOOM_STEP: f32 = 0.1;

pub fn draw(
    view: &ReaderView,
    window: &mut Window,
    cx: &mut Context<ReaderView>,
) -> Vec<AnyElement> {
    let shown = view.shown(window, cx);
    let room = window.viewport_size();
    let session = view.session.read(cx);
    let (at, chapter) = (session.position(), session.current());
    let page = at.map_or(0, |at| at.page);
    let mut drawn = Vec::new();

    if shown > 0. {
        let fade = |group: GlassPanel| group.absolute().opacity(shown).into_any_element();
        let tools = draw_tools(view, page, window.is_fullscreen(), cx);
        drawn.push(fade(
            draw_title(chapter, room.width.as_f32(), cx)
                .top(px(END))
                .left(px(SIDE)),
        ));
        drawn.push(fade(
            draw_chapters(view, at, chapter, cx)
                .top(px(END))
                .right(px(SIDE)),
        ));
        drawn.push(fade(tools.top(px(TOOLS_TOP)).right(px(SIDE))));
        drawn.push(
            div()
                .absolute()
                .right(px(SIDE))
                .bottom(px(END))
                .flex()
                .items_center()
                .gap_2()
                .opacity(shown)
                .children(at.map(|at| draw_pages(at, cx)))
                .child(draw_width(cx))
                .child(draw_zoom(cx))
                .into_any_element(),
        );
    }
    if view.is_auto_scrolling(cx) {
        // A press on the pages stops it, like the button.
        drawn.push(
            div()
                .id("auto-scroll")
                .absolute()
                .size_full()
                .on_click(cx.listener(|this, _, _, cx| this.toggle_auto_scroll(cx)))
                .into_any_element(),
        );
        drawn.push(
            div()
                .absolute()
                .right(px(SIDE))
                .bottom(px(END))
                .occlude()
                .opacity(1. - shown)
                .child(draw_speed(cx))
                .into_any_element(),
        );
    }
    drawn.extend(draw_panel(view, page, room, cx));
    drawn.extend(at.map(|at| {
        let marked: HashSet<u32> = view
            .marks
            .as_ref()
            .map(|(_, marks)| marks.read(cx).marked_pages().collect())
            .unwrap_or_default();
        rail::draw(at, marked, &view.rail, cx)
    }));
    drawn
}

/// Where the controls are when they show. Nearing any of these places brings
/// them back, so nobody has to look for the edge that does.
pub fn near_controls(cx: &Context<ReaderView>) -> [Stateful<Div>; 4] {
    let place = |id, top: f32, (width, height): (f32, f32)| {
        ReaderView::edge(id, cx)
            .w(px(SIDE + width + NEAR))
            .h(px(top + height + NEAR))
    };
    [
        // Beside the rail of pages, which has the pointer for itself.
        place("near-title", END, TITLE)
            .right_auto()
            .left(px(SIDE))
            .top_0(),
        place("near-chapters", END, CHAPTERS).top_0(),
        place("near-tools", TOOLS_TOP, TOOLS).top_0(),
        place("near-bottom", END, BOTTOM).bottom_0(),
    ]
}

/// A group of controls on one surface.
fn group() -> GlassPanel {
    GlassPanel::pill().flex().items_center().p(px(2.))
}

/// Text between two buttons.
fn figure() -> Div {
    div()
        .flex()
        .justify_center()
        .whitespace_nowrap()
        .type_style(TypeStyle::new(13., 20., FontWeight::MEDIUM))
        .figures()
}

/// "12 / 34", the first part standing out.
fn part_of(part: String, whole: String) -> [Div; 2] {
    let palette = reader_palette();
    [
        div().text_color(palette.text).child(part),
        div()
            .text_color(palette.muted)
            // Spaces at the ends of a text are not drawn.
            .child(format!("\u{a0}/\u{a0}{whole}")),
    ]
}

fn draw_title(chapter: Option<&ChapterInfo>, width: f32, cx: &Context<ReaderView>) -> GlassPanel {
    let (text, palette) = (cx.strings(), reader_palette());
    let line = |style: TypeStyle, color: Hsla, line: String| {
        div()
            .truncate()
            .type_style(style)
            .text_color(color)
            .child(line)
    };
    let (comic, title) = chapter.map_or_else(
        || (text.app_name.to_string(), text.chapter.to_string()),
        |chapter| (chapter.comic_title.clone(), chapter.title.clone()),
    );
    group()
        .max_w(px((width - 260.).min(TITLE.0)))
        .gap_1()
        .p(px(3.))
        .pr(px(14.))
        .child(
            GlassIconButton::new("close", AppIcon::ChevronLeft, text.close)
                .small()
                .icon_size(px(18.))
                .on_press(cx.press(|this, window, cx| this.close(window, cx))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(line(
                    TypeStyle::new(13., 18., FontWeight::BOLD),
                    palette.text,
                    comic,
                ))
                .child(line(
                    TypeStyle::new(11.5, 16., FontWeight::MEDIUM),
                    palette.muted,
                    title,
                )),
        )
}

/// The chapters before and after, and the list of all between them.
fn draw_chapters(
    view: &ReaderView,
    at: Option<Position>,
    chapter: Option<&ChapterInfo>,
    cx: &Context<ReaderView>,
) -> GlassPanel {
    let (text, palette) = (cx.strings(), reader_palette());
    let go = |target: Target| cx.press(move |this, _, cx| this.go(target, cx));
    let place = chapter.filter(|chapter| chapter.total > 0);
    let open = view.panel == Some(Panel::Chapters);
    let name = place.map_or_else(
        || text.chapter_list.to_string(),
        |it| format!("{}, {}/{}", text.chapter_list, it.number, it.total),
    );
    let list = Pressable::new("chapter-place")
        .label(name)
        .tooltip(text.chapter_list)
        .toggled(open)
        .ring_color(palette.accent)
        .flex_none()
        .h(px(36.))
        .min_w(px(92.))
        .px(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::pill())
        .bg(if open {
            palette.accent_soft
        } else {
            transparent_black()
        })
        .hover(move |style| {
            style.bg(if open {
                palette.accent_soft
            } else {
                palette.fill
            })
        })
        .on_press(cx.press(|this, _, cx| this.toggle_panel(Panel::Chapters, cx)))
        .child(match place {
            Some(it) => {
                figure().children(part_of(format!("Ch.{}", it.number), it.total.to_string()))
            }
            None => figure().text_color(palette.text).child(text.chapter),
        });
    group()
        .child(
            GlassIconButton::new(
                "previous-chapter",
                AppIcon::ChevronLeft,
                text.previous_chapter,
            )
            .small()
            .disabled(at.is_none_or(|at| at.prev.is_none()))
            .on_press(go(Target::PrevChapter)),
        )
        .child(list)
        .child(
            GlassIconButton::new("next-chapter", AppIcon::ChevronRight, text.next_chapter)
                .small()
                .disabled(at.is_none_or(|at| at.next.is_none()))
                .on_press(go(Target::NextChapter)),
        )
}

fn draw_tools(
    view: &ReaderView,
    page: u32,
    fullscreen: bool,
    cx: &Context<ReaderView>,
) -> GlassPanel {
    let text = cx.strings();
    let opener = |id: &'static str, icon: AppIcon, label: &'static str, panel: Panel| {
        GlassIconButton::new(id, icon, label)
            .active(view.panel == Some(panel))
            .on_press(cx.press(move |this, _, cx| this.toggle_panel(panel, cx)))
    };
    let level = view
        .marks
        .as_ref()
        .map_or(MarkLevel::None, |(_, marks)| marks.read(cx).level(page));
    group()
        .flex_col()
        .gap(px(2.))
        .child(opener(
            "chapters",
            AppIcon::List,
            text.chapter_list,
            Panel::Chapters,
        ))
        .child(
            opener("mark", AppIcon::Bookmark, text.mark_panel, Panel::Mark).marked(match level {
                MarkLevel::None => Marked::None,
                MarkLevel::Some => Marked::Some,
                MarkLevel::All => Marked::All,
            }),
        )
        .child(
            GlassIconButton::new("auto", AppIcon::Play, format!("{} (P)", text.auto_scroll))
                .on_press(cx.press(|this, _, cx| this.toggle_auto_scroll(cx))),
        )
        .child(opener(
            "display",
            AppIcon::Sliders,
            text.display_panel,
            Panel::Display,
        ))
        .child(opener(
            "shortcuts",
            AppIcon::Keyboard,
            text.keyboard_shortcuts,
            Panel::Shortcuts,
        ))
        .child(
            GlassIconButton::new(
                "fullscreen",
                if fullscreen {
                    AppIcon::Minimize
                } else {
                    AppIcon::Maximize
                },
                text.fullscreen,
            )
            .active(fullscreen)
            .on_press(|window, _| window.toggle_fullscreen()),
        )
}

fn draw_pages(at: Position, cx: &Context<ReaderView>) -> GlassPanel {
    let text = cx.strings();
    let go = |target: Target| cx.press(move |this, _, cx| this.go(target, cx));
    group()
        .child(
            GlassIconButton::new("previous-page", AppIcon::ChevronLeft, text.previous_page)
                .small()
                .on_press(go(Target::PageBy(-1))),
        )
        .child(
            figure()
                .min_w(px(64.))
                .children(part_of((at.page + 1).to_string(), at.pages.to_string())),
        )
        .child(
            GlassIconButton::new("next-page", AppIcon::ChevronRight, text.next_page)
                .small()
                .on_press(go(Target::PageBy(1))),
        )
}

fn draw_width(cx: &App) -> GlassPanel {
    let text = cx.strings();
    group().child(
        GlassIconButton::new("force-portrait", AppIcon::Width, text.force_portrait)
            .small()
            .active(cx.prefs().force_portrait)
            .on_press(|_, cx| {
                cx.update_prefs(|prefs| prefs.force_portrait = !prefs.force_portrait);
            }),
    )
}

fn draw_zoom(cx: &App) -> GlassPanel {
    let text = cx.strings();
    let zoom = cx.prefs().zoom;
    let (min, max) = ZOOM_RANGE;
    let by = |step: f32| {
        move |_: &mut Window, cx: &mut App| {
            cx.update_prefs(|prefs| {
                // Whole percents, wherever the slider had left it.
                let percent = ((prefs.zoom + step) * 100.).round();
                prefs.zoom = (percent / 100.).clamp(min, max);
            });
        }
    };
    group()
        .child(
            GlassIconButton::new("zoom-out", AppIcon::Minus, text.zoom_out)
                .small()
                .disabled(zoom <= min)
                .on_press(by(-ZOOM_STEP)),
        )
        .child(
            figure()
                .min_w(px(52.))
                .text_color(reader_palette().text)
                .child(format!("{:.0}%", zoom * 100.)),
        )
        .child(
            GlassIconButton::new("zoom-in", AppIcon::Plus, text.zoom_in)
                .small()
                .disabled(zoom >= max)
                .on_press(by(ZOOM_STEP)),
        )
}

/// What is left of the controls while the pages scroll by themselves.
fn draw_speed(cx: &Context<ReaderView>) -> GlassPanel {
    let (text, palette) = (cx.strings(), reader_palette());
    let speed = cx.prefs().auto_scroll_speed;
    group()
        .gap(px(2.))
        .child(
            GlassIconButton::new("pause", AppIcon::Pause, text.pause_auto_scroll)
                .small()
                .active(true)
                .on_press(cx.press(|this, _, cx| this.toggle_auto_scroll(cx))),
        )
        .child(
            GlassIconButton::new("slower", AppIcon::Minus, text.slower)
                .small()
                .on_press(|_, cx| ReaderView::change_speed(-1., cx)),
        )
        .child(
            figure()
                .min_w(px(84.))
                .child(
                    div()
                        .text_color(palette.text)
                        .child(format!("{speed:.0}\u{a0}")),
                )
                .child(
                    div()
                        .text_color(palette.muted)
                        .child(text.pixels_per_second),
                ),
        )
        .child(
            GlassIconButton::new("faster", AppIcon::Plus, text.faster)
                .small()
                .on_press(|_, cx| ReaderView::change_speed(1., cx)),
        )
}

fn draw_panel(
    view: &ReaderView,
    page: u32,
    room: Size<Pixels>,
    cx: &Context<ReaderView>,
) -> Option<AnyElement> {
    let panel = view.panel.filter(|_| view.bars)?;
    let session = view.session.read(cx);
    let height = room.height.as_f32() - TOOLS_TOP - END;
    let width = PANEL_WIDTH.min(room.width.as_f32() - PANEL_RIGHT - SIDE);
    let surface = panels::surface(width);
    let surface = match panel {
        Panel::Display => surface.child(panels::display(height, cx)),
        Panel::Mark => {
            let (_, marks) = view.marks.as_ref()?;
            surface.child(panels::mark(marks, session.current()?, page, height, cx))
        }
        Panel::Shortcuts => surface.child(panels::shortcuts(height, cx)),
        Panel::Chapters => {
            let list = view.chapters.as_ref()?;
            // Ends above the controls at the bottom.
            surface
                .h(px(height - 58.))
                .child(chapter_list::draw(list, session.current()?, cx))
        }
    };
    let panel = div()
        .absolute()
        .top(px(TOOLS_TOP))
        .right(px(PANEL_RIGHT))
        .occlude()
        .child(surface);
    Some(panel.into_any_element())
}
