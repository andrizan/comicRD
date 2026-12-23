//! What the app remembers for as long as it runs, and no longer.

use std::collections::HashMap;

use gpui_kit::Context;

#[derive(Default)]
pub struct Session {
    /// The chapter opened last in each comic, by the comic's path.
    last_opened: HashMap<String, String>,
}

impl Session {
    pub fn last_opened(&self, comic: &str) -> Option<&str> {
        self.last_opened.get(comic).map(String::as_str)
    }

    pub fn remember_opened(&mut self, comic: &str, chapter: &str, cx: &mut Context<Self>) {
        self.last_opened
            .insert(comic.to_string(), chapter.to_string());
        cx.notify();
    }

    /// The comic's progress was reset: it starts over.
    pub fn forget_opened(&mut self, comic: &str, cx: &mut Context<Self>) {
        if self.last_opened.remove(comic).is_some() {
            cx.notify();
        }
    }
}
