//! The settings page's state over a real library.

use gpui_kit::TestAppContext;

use super::support::Library;
use crate::features::settings::store::SettingsStore;

#[gpui_kit::test]
fn counts_every_comic_in_the_folder(cx: &mut TestAppContext) {
    let library = Library::new();
    library.comic("Paper Ocean", &[("Chapter 1", 1)]);
    library.comic("Twilight Keeper", &[("Chapter 1", 1)]);
    library.open(cx);
    let store = cx.update(SettingsStore::new);
    store.update(cx, |store, cx| store.reload(cx));
    cx.run_until_parked();
    // Neither was scanned or opened, so the database knows of none.
    store.read_with(cx, |store, _| assert_eq!(store.titles(), Some(2)));
}
