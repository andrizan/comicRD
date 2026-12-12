use comicrd_core::{ComicRdCore, OpenChapterPayload, SaveProgressPayload};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

/// A library with one comic of four folder chapters, none opened yet.
fn library_with_chapters(root: &Path) -> (ComicRdCore, PathBuf, Vec<String>) {
    let library = root.join("library");
    let comic = library.join("Comic A");
    let mut chapters = Vec::new();
    for number in 1..=4 {
        let chapter = comic.join(format!("Chapter {number}"));
        fs::create_dir_all(&chapter).expect("chapter");
        fs::write(chapter.join("001.png"), b"").expect("page");
        fs::write(chapter.join("002.png"), b"").expect("page");
        chapters.push(chapter.to_string_lossy().to_string());
    }
    let core = ComicRdCore::open(root.join("app-data")).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    (core, comic, chapters)
}

fn read_flags(core: &ComicRdCore, comic: &Path) -> Vec<(bool, i64)> {
    core.list_comic_chapters_raw(&comic.to_string_lossy())
        .expect("list chapters")
        .into_iter()
        .map(|chapter| (chapter.is_read, chapter.progress_updated_at))
        .collect()
}

#[test]
fn marking_unopened_chapters_read_leaves_history_and_continue_alone() {
    let temp = tempdir().expect("tempdir");
    let (core, comic, chapters) = library_with_chapters(temp.path());
    let comic_path = comic.to_string_lossy().to_string();

    core.set_chapters_read(&comic_path, &chapters[..2], true)
        .expect("mark read");

    // Read, but at time 0: "Continue" (newest time) ignores them.
    assert_eq!(
        read_flags(&core, &comic),
        vec![(true, 0), (true, 0), (false, 0), (false, 0)]
    );
    assert!(core.list_reading_history().expect("history").is_empty());
    assert_eq!(
        core.list_comics_with_progress().expect("with progress"),
        vec![comic_path]
    );
}

#[test]
fn marking_read_keeps_the_chapter_last_read_in_history() {
    let temp = tempdir().expect("tempdir");
    let (core, comic, chapters) = library_with_chapters(temp.path());
    let comic_path = comic.to_string_lossy().to_string();
    let chapter_3 = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: comic_path.clone(),
            chapter_source_path: chapters[2].clone(),
        })
        .expect("open chapter 3");
    core.save_progress(SaveProgressPayload {
        chapter_id: chapter_3,
        last_page: 1,
        total_pages: 2,
        is_read: false,
    })
    .expect("save progress");
    let read_at = read_flags(&core, &comic)[2].1;
    assert!(read_at > 0);

    // Everything read, chapter 3 included: its time stays, the others get 0.
    core.set_chapters_read(&comic_path, &chapters, true)
        .expect("mark all read");

    assert_eq!(
        read_flags(&core, &comic),
        vec![(true, 0), (true, 0), (true, read_at), (true, 0)]
    );
    let history = core.list_reading_history().expect("history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].chapter_title, "Chapter 3");
}

#[test]
fn marking_unread_drops_marks_but_keeps_reading_history() {
    let temp = tempdir().expect("tempdir");
    let (core, comic, chapters) = library_with_chapters(temp.path());
    let comic_path = comic.to_string_lossy().to_string();
    let chapter_2 = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: comic_path.clone(),
            chapter_source_path: chapters[1].clone(),
        })
        .expect("open chapter 2");
    core.save_progress(SaveProgressPayload {
        chapter_id: chapter_2,
        last_page: 1,
        total_pages: 2,
        is_read: true,
    })
    .expect("save progress");
    let read_at = read_flags(&core, &comic)[1].1;
    core.set_chapters_read(&comic_path, &chapters[..1], true)
        .expect("mark chapter 1 read");

    core.set_chapters_read(&comic_path, &chapters[..2], false)
        .expect("mark unread");

    let listed = core
        .list_comic_chapters_raw(&comic_path)
        .expect("list chapters");
    // Chapter 1 was only marked: gone. Chapter 2 was read: back to page 1,
    // unread, still the chapter history and "Continue" point at.
    assert_eq!(
        (listed[0].is_read, listed[0].progress_updated_at),
        (false, 0)
    );
    assert_eq!(
        (
            listed[1].is_read,
            listed[1].last_page,
            listed[1].progress_updated_at
        ),
        (false, 0, read_at)
    );
    let history = core.list_reading_history().expect("history");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].chapter_title, "Chapter 2");
}

#[test]
fn resetting_a_comic_forgets_all_of_its_progress() {
    let temp = tempdir().expect("tempdir");
    let (core, comic, chapters) = library_with_chapters(temp.path());
    let comic_path = comic.to_string_lossy().to_string();
    let chapter_1 = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: comic_path.clone(),
            chapter_source_path: chapters[0].clone(),
        })
        .expect("open chapter 1");
    core.save_progress(SaveProgressPayload {
        chapter_id: chapter_1,
        last_page: 1,
        total_pages: 2,
        is_read: true,
    })
    .expect("save progress");
    core.set_chapters_read(&comic_path, &chapters[1..], true)
        .expect("mark rest read");

    core.reset_comic_progress(&comic_path).expect("reset");

    assert!(read_flags(&core, &comic)
        .iter()
        .all(|&(read, at)| !read && at == 0));
    assert!(core.list_reading_history().expect("history").is_empty());
    assert!(core
        .list_comics_with_progress()
        .expect("with progress")
        .is_empty());
}
