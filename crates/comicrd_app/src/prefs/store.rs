//! The settings in use, and the only place that changes them.

use gpui_kit::Context;

use super::{PrefKey, Prefs};
use crate::services::backend::Backend;

pub struct PrefsStore {
    prefs: Prefs,
    backend: Backend,
}

impl PrefsStore {
    pub fn new(prefs: Prefs, backend: Backend) -> Self {
        Self { prefs, backend }
    }

    pub fn get(&self) -> &Prefs {
        &self.prefs
    }

    /// Applies `change`, stores every setting it touched and announces it.
    pub fn update(&mut self, change: impl FnOnce(&mut Prefs), cx: &mut Context<Self>) {
        let before = self.prefs.clone();
        change(&mut self.prefs);
        if self.prefs == before {
            return;
        }
        for key in PrefKey::ALL {
            if key.encode(&self.prefs) != key.encode(&before) {
                self.backend.save_pref(key, &self.prefs, cx);
            }
        }
        cx.notify();
    }

    /// Takes over settings that are stored some other way: a restored backup,
    /// or a library folder that is saved together with its registration.
    pub fn replace(&mut self, prefs: Prefs, cx: &mut Context<Self>) {
        self.prefs = prefs;
        cx.notify();
    }
}
