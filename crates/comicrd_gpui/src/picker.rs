//! Just enough of a library screen to choose a chapter: comics on the left,
//! chapters on the right.

use std::sync::Arc;

use comicrd_core::{ComicRdCore, OpenChapterPayload, RawChapter, RawComic, SortBy, SortDir};
use gpui_kit::component::{
    ActiveTheme as _,
    button::Button,
    input::{Input, InputEvent, InputState},
};
use gpui_kit::{prelude::*, *};

pub enum PickerEvent {
    Open(i64),
}

pub struct Picker {
    core: Arc<ComicRdCore>,
    search: Entity<InputState>,
    comics: Vec<RawComic>,
    /// Indices into `comics` that match the search.
    shown: Vec<usize>,
    comic: Option<RawComic>,
    chapters: Vec<RawChapter>,
    message: Option<SharedString>,
    loading: Option<Task<()>>,
    _search: Subscription,
}

impl EventEmitter<PickerEvent> for Picker {}

impl Picker {
    pub fn new(core: Arc<ComicRdCore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search comics"));
        let subscription = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.filter(cx);
            }
        });
        let mut this = Self {
            core,
            search,
            comics: Vec::new(),
            shown: Vec::new(),
            comic: None,
            chapters: Vec::new(),
            message: None,
            loading: None,
            _search: subscription,
        };
        this.load_comics(cx);
        this
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_lowercase();
        self.shown = (0..self.comics.len())
            .filter(|&at| self.comics[at].title.to_lowercase().contains(query.trim()))
            .collect();
        cx.notify();
    }

    fn load_comics(&mut self, cx: &mut Context<Self>) {
        let core = self.core.clone();
        let list = cx
            .background_executor()
            .spawn(async move { core.list_library_comics_raw(SortBy::FolderDate, SortDir::Desc) });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let result = list.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(comics) => {
                        this.message = None;
                        this.comics = comics;
                    }
                    Err(error) => this.message = Some(error.into()),
                }
                this.filter(cx);
            })
            .ok();
        }));
    }

    /// Lists the chosen comic's chapters again, for fresh read marks.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if let Some(comic) = self.comic.clone() {
            self.load_chapters(comic, cx);
        }
    }

    fn load_chapters(&mut self, comic: RawComic, cx: &mut Context<Self>) {
        let core = self.core.clone();
        let path = comic.source_path.clone();
        if self.comic.as_ref().map(|open| &open.source_path) != Some(&path) {
            self.chapters.clear();
        }
        self.comic = Some(comic);
        let list = cx
            .background_executor()
            .spawn(async move { core.list_comic_chapters_raw(&path) });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let result = list.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(chapters) => this.chapters = chapters,
                    Err(error) => this.message = Some(error.into()),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn open(&mut self, chapter: usize, cx: &mut Context<Self>) {
        let Some(comic) = &self.comic else { return };
        let payload = OpenChapterPayload {
            comic_source_path: comic.source_path.clone(),
            chapter_source_path: self.chapters[chapter].source_path.clone(),
        };
        let core = self.core.clone();
        let open = cx
            .background_executor()
            .spawn(async move { core.open_chapter_for_reading(payload) });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let result = open.await;
            this.update(cx, |this, cx| match result {
                Ok(id) => cx.emit(PickerEvent::Open(id)),
                Err(error) => {
                    this.message = Some(error.into());
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    fn choose_library(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.first() else { return };
            let value = serde_json::json!(path.to_string_lossy()).to_string();
            this.update(cx, |this, cx| {
                if let Err(error) = this.core.set_setting("library_source_input", &value) {
                    this.message = Some(error.into());
                    cx.notify();
                    return;
                }
                this.comic = None;
                this.chapters.clear();
                this.load_comics(cx);
            })
            .ok();
        })
        .detach();
    }

    fn row(
        &self,
        id: (&'static str, usize),
        label: String,
        note: Option<&'static str>,
        selected: bool,
        cx: &App,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        div()
            .id(id)
            .h(px(36.))
            .w_full()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .hover(|style| style.bg(theme.muted))
            .when(selected, |this| this.bg(theme.accent))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .children(note.map(|note| {
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(note)
            }))
    }
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (background, foreground, border) = (theme.background, theme.foreground, theme.border);
        let comics = uniform_list(
            "comics",
            self.shown.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|at| {
                        let comic = this.comics[this.shown[at]].clone();
                        let selected = this
                            .comic
                            .as_ref()
                            .is_some_and(|open| open.source_path == comic.source_path);
                        this.row(("comic", at), comic.title.clone(), None, selected, cx)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.load_chapters(comic.clone(), cx);
                            }))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .size_full();
        let chapters = uniform_list(
            "chapters",
            self.chapters.len(),
            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|at| {
                        let chapter = &this.chapters[at];
                        let note = if chapter.is_read {
                            Some("read")
                        } else if chapter.total_pages > 0 {
                            Some("reading")
                        } else {
                            None
                        };
                        this.row(("chapter", at), chapter.title.clone(), note, false, cx)
                            .on_click(cx.listener(move |this, _, _, cx| this.open(at, cx)))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .size_full();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(background)
            .text_color(foreground)
            .child(
                div()
                    .flex_none()
                    .p_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(border)
                    .child(div().w(px(320.)).child(Input::new(&self.search)))
                    .child(
                        Button::new("library")
                            .outline()
                            .label("Choose library folder")
                            .on_click(cx.listener(|this, _, _, cx| this.choose_library(cx))),
                    )
                    .children(self.message.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .w(relative(0.5))
                            .h_full()
                            .border_r_1()
                            .border_color(border)
                            .child(comics),
                    )
                    .child(div().w(relative(0.5)).h_full().child(chapters)),
            )
    }
}
