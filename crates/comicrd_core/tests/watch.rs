use comicrd_core::{ComicRdCore, LibraryChange};
use std::fs;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::tempdir;

fn set_library(core: &ComicRdCore, library: &Path) {
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(library).unwrap(),
    )
    .expect("set library source");
}

/// Waits (up to 10 s) for a reported change that satisfies `wanted`.
fn wait_for(changes: &Receiver<LibraryChange>, wanted: impl Fn(&LibraryChange) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = Vec::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match changes.recv_timeout(left) {
            Ok(change) if wanted(&change) => return,
            Ok(change) => seen.push(change),
            Err(_) => break,
        }
    }
    panic!("expected change never came; saw {seen:?}");
}

#[test]
fn the_watch_reports_new_comics_and_chapters_and_follows_the_folder() {
    let temp = tempdir().expect("tempdir");
    let library = temp.path().join("library");
    let comic_a = library.join("Comic A");
    fs::create_dir_all(comic_a.join("Chapter 1")).expect("chapter 1");
    fs::write(comic_a.join("Chapter 1").join("001.png"), b"").expect("page");

    let core = ComicRdCore::open(temp.path().join("app-data")).expect("open core");
    set_library(&core, &library);
    let (sender, changes) = channel();
    core.watch_library(Arc::new(move |change| {
        let _ = sender.send(change);
    }))
    .expect("watch library");
    let comic_a_path = comic_a.to_string_lossy().to_string();
    assert_eq!(
        core.list_comic_chapters_raw(&comic_a_path)
            .expect("chapters")
            .len(),
        1
    );

    // A new comic: the listing changed.
    let comic_b = library.join("Comic B");
    fs::create_dir_all(&comic_b).expect("comic b");
    let comic_b_path = comic_b.to_string_lossy().to_string();
    wait_for(&changes, |change| {
        change.listing_changed && change.comic_paths.contains(&comic_b_path)
    });

    // A new chapter inside a comic: that comic changed, and its chapter list
    // shows the chapter right away (the cached discovery was dropped).
    fs::create_dir_all(comic_a.join("Chapter 2")).expect("chapter 2");
    fs::write(comic_a.join("Chapter 2").join("001.png"), b"").expect("page");
    wait_for(&changes, |change| {
        change.comic_paths.contains(&comic_a_path)
    });
    assert_eq!(
        core.list_comic_chapters_raw(&comic_a_path)
            .expect("chapters")
            .len(),
        2
    );

    // Pointing the library elsewhere moves the watch with it.
    let other = temp.path().join("other");
    fs::create_dir_all(&other).expect("other library");
    set_library(&core, &other);
    while changes.try_recv().is_ok() {}
    let comic_c = other.join("Comic C");
    fs::create_dir_all(&comic_c).expect("comic c");
    let comic_c_path = comic_c.to_string_lossy().to_string();
    wait_for(&changes, |change| {
        change.comic_paths.contains(&comic_c_path)
    });
}
