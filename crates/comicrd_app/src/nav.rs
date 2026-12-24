//! Which page is on screen.
//!
//! The pages form a small tree, not a history: closing the reader always leads
//! to the comic it was reading, closing a comic to the library, whatever way
//! the user came in. The library's tab is a setting, so it is not part of the
//! route.

use gpui_kit::{App, Context};

use crate::services::ServicesExt as _;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Library,
    /// A comic's chapters, by the comic's path.
    Comic(String),
    /// A chapter, by the id the core reads it by.
    Reader(i64),
    Settings,
}

#[derive(Default)]
pub struct Navigator {
    route: Route,
}

impl Navigator {
    pub fn route(&self) -> &Route {
        &self.route
    }

    /// Also tells about a route that is on screen already: who shows it knows
    /// whether there is anything to do.
    fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        self.route = route;
        cx.notify();
    }
}

/// Going places from any feature.
pub trait Navigate {
    fn go(&mut self, route: Route);
}

impl Navigate for App {
    fn go(&mut self, route: Route) {
        let nav = self.services().nav.clone();
        nav.update(self, |nav, cx| nav.go(route, cx));
    }
}
