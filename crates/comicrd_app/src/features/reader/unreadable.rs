//! What stands in place of a chapter that cannot be read: which one it is,
//! why, and the way past it.

use comicrd_reader::{ChapterId, End, Target};
use comicrd_ui::{AppIcon, GlassButton, GlassPanel, TypeStyle, TypeStyled as _, reader_palette};
use gpui_kit::{prelude::*, *};

use super::session::ReaderSession;
use crate::{
    i18n::Strings,
    services::{
        ServicesExt as _,
        model::{ChapterContext, ChapterProblem, FileKind, PAGE_FORMATS},
    },
};

/// More kinds of files than this say nothing new.
const KINDS_SHOWN: usize = 5;

/// A chapter without a page to show.
#[derive(Clone, Debug)]
pub struct Unreadable {
    pub context: ChapterContext,
    pub problem: ChapterProblem,
}

impl Unreadable {
    /// The chapter that comes after it when read towards `end`, by id and
    /// title.
    pub fn beyond(&self, end: End) -> Option<(ChapterId, &str)> {
        let context = &self.context;
        let (id, title) = match end {
            End::Top => (context.prev_chapter_id, &context.prev_chapter_title),
            End::Bottom => (context.next_chapter_id, &context.next_chapter_title),
        };
        Some((id?, title.as_deref().unwrap_or_default()))
    }

    /// Why it cannot be read and, when its files are the reason, what could
    /// be.
    fn reason(&self, text: &Strings) -> (String, Option<String>) {
        match &self.problem {
            ChapterProblem::Failed(error) => (error.clone(), None),
            ChapterProblem::NoPages(kinds) if kinds.is_empty() => {
                (text.unreadable_empty.to_string(), None)
            }
            ChapterProblem::NoPages(kinds) => (
                (text.unreadable_formats_template)(&list_kinds(kinds, text)),
                Some((text.supported_formats_template)(
                    &PAGE_FORMATS.map(str::to_uppercase).join(", "),
                )),
            ),
        }
    }
}

/// "BIN (18), TXT (1)"
fn list_kinds(kinds: &[FileKind], text: &Strings) -> String {
    let kinds = kinds.iter().take(KINDS_SHOWN).map(|kind| {
        let name = if kind.extension.is_empty() {
            text.no_extension.to_string()
        } else {
            kind.extension.to_uppercase()
        };
        format!("{name} ({})", kind.files)
    });
    kinds.collect::<Vec<_>>().join(", ")
}

/// Draws the notice, with a way past the chapter towards each of `ends`.
pub fn draw(chapter: &Unreadable, ends: &[End], session: &Entity<ReaderSession>, cx: &App) -> Div {
    let text = cx.strings();
    let palette = reader_palette();
    let (reason, supported) = chapter.reason(text);
    let line = |style: TypeStyle, color: Hsla| {
        div()
            .max_w(px(560.))
            .text_center()
            .type_style(style)
            .text_color(color)
    };
    let small = |weight| TypeStyle::new(12.5, 18., weight);
    let past = ends.iter().filter_map(|&end| {
        let (id, title) = chapter.beyond(end)?;
        let (name, icon, label) = match end {
            End::Top => (
                "past-previous",
                AppIcon::ChevronsLeft,
                text.previous_chapter,
            ),
            End::Bottom => ("past-next", AppIcon::ChevronsRight, text.next_chapter),
        };
        let session = session.clone();
        Some(GlassPanel::pill().child(
            GlassButton::new(name, icon, format!("{label}: {title}")).on_press(move |_, cx| {
                session.update(cx, |session, cx| session.go(Target::Chapter(id), cx));
            }),
        ))
    });
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px_6()
        .child(AppIcon::CircleAlert.draw(px(22.), palette.amber))
        .child(
            line(small(FontWeight::BOLD), palette.muted)
                .mt_2()
                .child(text.unreadable_chapter),
        )
        .child(
            line(
                TypeStyle::new(17., 24., FontWeight::EXTRA_BOLD),
                palette.text,
            )
            .mt(px(2.))
            .truncate()
            .child(chapter.context.title.clone()),
        )
        .child(
            line(small(FontWeight::SEMIBOLD), palette.text)
                .mt_2()
                .line_clamp(2)
                .child(reason),
        )
        .children(supported.map(|supported| {
            line(small(FontWeight::MEDIUM), palette.muted)
                .mt(px(2.))
                .line_clamp(2)
                .child(supported)
        }))
        .child(
            div()
                .mt_4()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap_3()
                .children(past),
        )
}
