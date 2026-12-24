//! The bar at the top: what is being read on the left, marks, display and full
//! screen on the right.

use comicrd_ui::{
    AppIcon, GlassButton, GlassIconButton, GlassPanel, Marked, TypeStyle, TypeStyled as _,
    reader_palette,
};
use gpui_kit::{prelude::*, *};

use super::{
    marks::MarkLevel,
    session::ChapterInfo,
    view::{Panel, ReaderView},
};
use crate::{page::PressExt as _, services::ServicesExt as _};

pub struct TopBar<'a> {
    pub chapter: Option<&'a ChapterInfo>,
    pub panel: Option<Panel>,
    pub marks: MarkLevel,
    pub fullscreen: bool,
    pub width: f32,
}

impl TopBar<'_> {
    pub fn draw(&self, cx: &Context<ReaderView>) -> Div {
        let text = cx.strings();
        let show_labels = self.width >= 808.;
        div()
            .flex()
            .items_start()
            .justify_between()
            .gap_4()
            .px_6()
            .pt_5()
            .child(div().flex().flex_1().min_w_0().child(self.draw_title(cx)))
            .child(
                GlassPanel::pill()
                    .flex()
                    .flex_none()
                    .items_center()
                    .p(px(6.))
                    .child(
                        GlassButton::new("mark", AppIcon::Bookmark, text.mark_panel)
                            .show_label(show_labels)
                            .active(self.panel == Some(Panel::Mark))
                            .marked(match self.marks {
                                MarkLevel::None => Marked::None,
                                MarkLevel::Some => Marked::Some,
                                MarkLevel::All => Marked::All,
                            })
                            .on_press(cx.press(|this, _, cx| this.toggle_panel(Panel::Mark, cx))),
                    )
                    .child(
                        div().ml_1().child(
                            GlassButton::new("display", AppIcon::Sliders, text.display_panel)
                                .show_label(show_labels)
                                .active(self.panel == Some(Panel::Display))
                                .on_press(
                                    cx.press(|this, _, cx| this.toggle_panel(Panel::Display, cx)),
                                ),
                        ),
                    )
                    .child(
                        div()
                            .w(px(1.))
                            .h(px(24.))
                            .mx_2()
                            .bg(reader_palette().fill_hover),
                    )
                    .child(
                        GlassIconButton::new(
                            "fullscreen",
                            if self.fullscreen {
                                AppIcon::Minimize
                            } else {
                                AppIcon::Maximize
                            },
                            text.fullscreen,
                        )
                        .active(self.fullscreen)
                        .on_press(|window, _| window.toggle_fullscreen()),
                    ),
            )
    }

    fn draw_title(&self, cx: &Context<ReaderView>) -> impl IntoElement + use<> {
        let text = cx.strings();
        let line = |style: TypeStyle, color: Hsla| div().type_style(style).text_color(color);
        let comic = self
            .chapter
            .map_or_else(|| text.app_name.to_string(), |it| it.comic_title.clone());
        let title = self
            .chapter
            .map_or_else(|| text.chapter.to_string(), |it| it.title.clone());
        // Apart from the title, so that a long one never hides it.
        let place = self
            .chapter
            .filter(|chapter| chapter.total > 0)
            .map(|chapter| format!(" ({}/{})", chapter.number, chapter.total));
        GlassPanel::pill()
            .max_w(px(540.))
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .p(px(6.))
            .pr(px(22.))
            .child(
                GlassIconButton::new("close", AppIcon::ChevronLeft, text.close)
                    .icon_size(px(20.))
                    .filled()
                    .on_press(cx.press(|this, window, cx| this.close(window, cx))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        line(
                            TypeStyle::new(14., 20., FontWeight::EXTRA_BOLD),
                            reader_palette().text,
                        )
                        .truncate()
                        .child(comic),
                    )
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .child(
                                line(TypeStyle::SMALL, reader_palette().muted)
                                    .min_w_0()
                                    .truncate()
                                    .child(title),
                            )
                            .children(place.map(|place| {
                                line(TypeStyle::SMALL, reader_palette().muted)
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .child(place)
                            })),
                    ),
            )
    }
}
