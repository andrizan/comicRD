//! The page source of a chapter (its file list, or its open archive) is made
//! once and shared; the pages themselves are never kept.
use comicrd_core::{ComicRdCore, OpenChapterPayload, PagePixelsRequest, TilePixels};
use image::{ImageBuffer, Rgba};
use std::fs;
use std::path::Path;
use std::sync::Barrier;
use std::sync::atomic::AtomicBool;
use tempfile::{TempDir, tempdir};

/// A library of one comic with `chapters` chapters of one page each.
fn library(chapters: usize) -> (TempDir, ComicRdCore, Vec<i64>) {
    let temp = tempdir().expect("tempdir");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    let folders = (1..=chapters)
        .map(|number| comic.join(format!("Chapter {number}")))
        .collect::<Vec<_>>();
    for folder in &folders {
        fs::create_dir_all(folder).expect("chapter");
        create_png(&folder.join("001.png"), 80, 40);
    }
    let core = ComicRdCore::open(temp.path().join("app-data")).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let ids = folders
        .iter()
        .map(|folder| {
            core.open_chapter_for_reading(OpenChapterPayload {
                comic_source_path: comic.to_string_lossy().to_string(),
                chapter_source_path: folder.to_string_lossy().to_string(),
            })
            .expect("open chapter")
        })
        .collect();
    (temp, core, ids)
}

fn create_png(path: &Path, width: u32, height: u32) {
    ImageBuffer::from_pixel(width, height, Rgba([10u8, 20, 30, 255]))
        .save(path)
        .expect("save png");
}

fn render(core: &ComicRdCore, chapter_id: i64) -> Vec<TilePixels> {
    let request = PagePixelsRequest {
        chapter_id,
        page_index: 0,
        width: 80,
        height: 40,
        tile_heights: vec![40],
        contain: false,
    };
    let mut tiles = Vec::new();
    core.render_page_pixels(request, &AtomicBool::new(false), &mut |tile| {
        tiles.push(tile);
    })
    .expect("render page")
    .expect("not cancelled");
    tiles
}

#[test]
fn pages_of_a_chapter_share_its_source() {
    let (_temp, core, ids) = library(1);
    let first = render(&core, ids[0]);
    assert_eq!(render(&core, ids[0]), first);
    assert_eq!(core.cache_stats_for_test().page_source_loads, 1);
}

#[test]
fn pages_read_side_by_side_share_one_source() {
    let (_temp, core, ids) = library(1);
    let start = Barrier::new(8);
    let pages = std::thread::scope(|scope| {
        let readers = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    render(&core, ids[0])
                })
            })
            .collect::<Vec<_>>();
        readers
            .into_iter()
            .map(|reader| reader.join().expect("reader"))
            .collect::<Vec<_>>()
    });
    assert!(pages.iter().all(|page| *page == pages[0]));
    assert_eq!(core.cache_stats_for_test().page_source_loads, 1);
}

#[test]
fn releasing_a_chapter_drops_its_source_and_no_other() {
    let (_temp, core, ids) = library(2);
    render(&core, ids[0]);
    render(&core, ids[1]);
    assert_eq!(core.cache_stats_for_test().page_source_loads, 2);

    core.release_chapter(ids[0]);
    render(&core, ids[1]);
    assert_eq!(core.cache_stats_for_test().page_source_loads, 2);
    render(&core, ids[0]);
    assert_eq!(core.cache_stats_for_test().page_source_loads, 3);
}

#[test]
fn two_chapters_keep_their_sources() {
    let (_temp, core, ids) = library(3);
    for id in &ids {
        render(&core, *id);
    }
    assert_eq!(core.cache_stats_for_test().page_source_loads, 3);
    // The two read last are still there; the first has to be listed again.
    render(&core, ids[1]);
    render(&core, ids[2]);
    assert_eq!(core.cache_stats_for_test().page_source_loads, 3);
    render(&core, ids[0]);
    assert_eq!(core.cache_stats_for_test().page_source_loads, 4);
}
