//! Data that is loaded, shown, and loaded again.

use gpui_kit::{Context, Task};

use super::lanes::Reply;

/// A value a store loads from the core.
///
/// While it is loaded again the previous value stays on screen, and it stays
/// when loading fails, so a refresh never blanks a page. Asking again replaces
/// a request that is still running: the last one asked for is the one that
/// counts.
pub struct Query<T> {
    value: Option<T>,
    error: Option<String>,
    running: Option<Task<()>>,
}

impl<T> Default for Query<T> {
    fn default() -> Self {
        Self {
            value: None,
            error: None,
            running: None,
        }
    }
}

impl<T: 'static> Query<T> {
    /// The last value loaded, even while a newer one is on its way.
    pub fn value(&self) -> Option<&T> {
        self.value.as_ref()
    }

    /// Why the last load failed. Cleared by the next one that succeeds.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    #[cfg(test)]
    fn is_loading(&self) -> bool {
        self.running.is_some()
    }

    /// Nothing to show yet, and the answer is still open.
    pub fn is_first_load(&self) -> bool {
        self.value.is_none() && self.error.is_none()
    }

    /// Sets the value without loading, replacing a running request.
    pub fn set(&mut self, value: T) {
        self.running = None;
        self.error = None;
        self.value = Some(value);
    }

    /// Shows `value` until the running request answers. Once there has been an
    /// answer it is too late: what was loaded is never replaced by this.
    /// Returns whether it is shown.
    pub fn show_meanwhile(&mut self, value: T) -> bool {
        let shown = self.is_first_load();
        if shown {
            self.value = Some(value);
        }
        shown
    }

    /// Loads the query `field` of the store from `reply` and notifies the
    /// store when it arrives. `then` runs after a successful load.
    pub fn load<S: 'static>(
        store: &mut S,
        field: fn(&mut S) -> &mut Self,
        reply: Reply<T>,
        cx: &mut Context<S>,
        then: impl FnOnce(&mut S, &mut Context<S>) + 'static,
    ) {
        let running = cx.spawn(async move |this, cx| {
            let result = reply.await;
            this.update(cx, |store, cx| {
                let query = field(store);
                query.running = None;
                match result {
                    Ok(value) => {
                        query.value = Some(value);
                        query.error = None;
                        then(store, cx);
                    }
                    Err(error) => {
                        log::warn!("loading failed: {error}");
                        query.error = Some(error);
                    }
                }
                cx.notify();
            })
            .ok();
        });
        field(store).running = Some(running);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{AppContext as _, Entity, TestAppContext};

    use super::*;

    #[derive(Default)]
    struct Store {
        number: Query<u32>,
        loads: u32,
    }

    /// Asks the store for `result`, which takes `ms` to arrive.
    fn ask(store: &Entity<Store>, ms: u64, result: Result<u32, &str>, cx: &mut TestAppContext) {
        let result = result.map_err(str::to_string);
        store.update(cx, |store, cx| {
            let executor = cx.background_executor().clone();
            let reply = cx.background_executor().spawn(async move {
                executor.timer(Duration::from_millis(ms)).await;
                result
            });
            Query::load(
                store,
                |store| &mut store.number,
                reply,
                cx,
                |store, _| store.loads += 1,
            );
        });
    }

    fn wait(ms: u64, cx: &mut TestAppContext) {
        cx.executor().advance_clock(Duration::from_millis(ms));
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn the_last_request_is_the_one_that_counts(cx: &mut TestAppContext) {
        let store = cx.new(|_| Store::default());
        ask(&store, 100, Ok(1), cx);
        ask(&store, 10, Ok(2), cx);
        wait(200, cx);
        store.read_with(cx, |store, _| {
            assert_eq!(store.number.value(), Some(&2));
            assert_eq!(store.loads, 1);
            assert!(!store.number.is_loading());
        });
    }

    #[gpui_kit::test]
    fn a_stopgap_is_shown_until_the_answer_and_never_after_it(cx: &mut TestAppContext) {
        let store = cx.new(|_| Store::default());
        ask(&store, 100, Ok(2), cx);
        store.update(cx, |store, _| {
            assert!(store.number.show_meanwhile(1));
            assert_eq!(store.number.value(), Some(&1));
            assert!(store.number.is_loading(), "the request goes on");
        });
        wait(200, cx);
        store.update(cx, |store, _| {
            assert_eq!(store.number.value(), Some(&2));
            assert!(!store.number.show_meanwhile(1));
            assert_eq!(store.number.value(), Some(&2));
        });
    }

    #[gpui_kit::test]
    fn the_old_value_stays_while_loading_and_when_loading_fails(cx: &mut TestAppContext) {
        let store = cx.new(|_| Store::default());
        store.read_with(cx, |store, _| assert!(store.number.is_first_load()));
        ask(&store, 10, Ok(1), cx);
        wait(20, cx);
        ask(&store, 50, Err("disk gone"), cx);
        store.read_with(cx, |store, _| {
            assert!(store.number.is_loading());
            assert_eq!(store.number.value(), Some(&1));
        });
        wait(60, cx);
        store.read_with(cx, |store, _| {
            assert_eq!(store.number.value(), Some(&1));
            assert_eq!(store.number.error(), Some("disk gone"));
        });
        ask(&store, 10, Ok(3), cx);
        wait(20, cx);
        store.read_with(cx, |store, _| {
            assert_eq!(store.number.value(), Some(&3));
            assert_eq!(store.number.error(), None);
        });
    }
}
