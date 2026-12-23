use comicrd_core::{
    ComicRdCore, OpenChapterPayload, PagePixels, PagePixelsRequest, RenderPageTilePayload,
};
use image::{ImageBuffer, Rgba};
use std::fs;
use std::io::Write;
use std::sync::atomic::AtomicBool;
use tempfile::tempdir;

#[test]
fn get_chapter_pages_lists_sorted_archive_images() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    fs::create_dir_all(&library).expect("library");
    let comic = library.join("Archive Comic.cbz");
    create_zip_with_png_entries(&comic, &[("10.png", 100, 50), ("2.png", 200, 80)]);

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let chapter_id = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: comic.to_string_lossy().to_string(),
            chapter_source_path: comic.to_string_lossy().to_string(),
        })
        .expect("open chapter");

    let pages = core.get_chapter_pages(chapter_id).expect("pages");

    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0].name, "2.png");
    assert_eq!(pages[0].width, Some(200));
    assert_eq!(pages[0].height, Some(80));
    assert_eq!(pages[1].name, "10.png");
    assert_eq!(pages[1].width, Some(100));
    assert_eq!(pages[1].height, Some(50));
}

#[test]
fn get_chapter_pages_returns_folder_image_dimensions() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    let chapter = comic.join("Chapter 1");
    fs::create_dir_all(&chapter).expect("chapter");
    create_png(chapter.join("10.png"), 100, 50);
    create_png(chapter.join("2.png"), 200, 80);

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let chapter_id = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: comic.to_string_lossy().to_string(),
            chapter_source_path: chapter.to_string_lossy().to_string(),
        })
        .expect("open chapter");

    let pages = core.get_chapter_pages(chapter_id).expect("pages");

    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0].name, "2.png");
    assert_eq!(pages[0].width, Some(200));
    assert_eq!(pages[0].height, Some(80));
    assert_eq!(pages[1].name, "10.png");
    assert_eq!(pages[1].width, Some(100));
    assert_eq!(pages[1].height, Some(50));
}

#[test]
fn get_chapter_pages_lists_nested_folder_images_to_depth_three() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    let chapter = comic.join("Chapter 1");
    let nested = chapter.join("images").join("inner");
    fs::create_dir_all(&nested).expect("nested images");
    create_png(nested.join("10.png"), 100, 50);
    create_png(nested.join("2.png"), 200, 80);
    create_png(chapter.join(".hidden.png"), 1, 1);
    fs::write(chapter.join("thumbs.db"), b"ignored").expect("ignored file");

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let chapter_id = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: comic.to_string_lossy().to_string(),
            chapter_source_path: chapter.to_string_lossy().to_string(),
        })
        .expect("open chapter");

    let pages = core.get_chapter_pages(chapter_id).expect("pages");

    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0].name, "2.png");
    assert_eq!(pages[0].width, Some(200));
    assert_eq!(pages[0].height, Some(80));
    assert_eq!(pages[1].name, "10.png");
    assert_eq!(pages[1].width, Some(100));
    assert_eq!(pages[1].height, Some(50));
}

#[test]
fn render_page_tile_returns_raw_image_bytes() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    let chapter = comic.join("Chapter 1");
    fs::create_dir_all(&chapter).expect("chapter");
    create_png(chapter.join("001.png"), 800, 400);

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let chapter_id = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: comic.to_string_lossy().to_string(),
            chapter_source_path: chapter.to_string_lossy().to_string(),
        })
        .expect("open chapter");

    let rendered = core
        .render_page_tile(RenderPageTilePayload {
            chapter_id,
            page_index: 0,
            tile_index: 0,
        })
        .expect("render page");

    assert_eq!(rendered.mime, "image/png");
    assert_eq!(rendered.width, 800);
    assert_eq!(rendered.height, 400);
    assert!(!rendered.bytes.is_empty());
    // Single-tile passthrough stays byte-identical to the source file.
    let source = fs::read(chapter.join("001.png")).expect("read source");
    assert_eq!(&*rendered.bytes, &source);
}

#[test]
fn render_page_tile_downscales_oversized_pages() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    let chapter = comic.join("Chapter 1");
    fs::create_dir_all(&chapter).expect("chapter");
    create_jpeg(chapter.join("001.jpg"), 3000, 4000);

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let chapter_id = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: comic.to_string_lossy().to_string(),
            chapter_source_path: chapter.to_string_lossy().to_string(),
        })
        .expect("open chapter");

    let rendered = core
        .render_page_tile(RenderPageTilePayload {
            chapter_id,
            page_index: 0,
            tile_index: 0,
        })
        .expect("render page");

    assert_eq!(rendered.mime, "image/jpeg");
    assert_eq!(rendered.width, 2048);
    // Tile 0 covers the first 2048 rows of the 2048x2731 fitted page.
    assert_eq!(rendered.height, 2048);
    assert!(!rendered.bytes.is_empty());
}

fn create_png(path: impl AsRef<std::path::Path>, width: u32, height: u32) {
    let image = ImageBuffer::from_pixel(width, height, Rgba([10u8, 20, 30, 255]));
    image.save(path).expect("save png");
}

/// Deterministic y-varying pattern: any shifted/missing/duplicated row
/// fails pixel-exact reassembly (flat colors would hide such bugs).
fn create_strip(path: impl AsRef<std::path::Path>, width: u32, height: u32) {
    let image = ImageBuffer::from_fn(width, height, |x, y| {
        Rgba([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8, 255])
    });
    image.save(path).expect("save strip");
}

fn open_chapter(core: &ComicRdCore, comic: &std::path::Path, chapter: &std::path::Path) -> i64 {
    core.open_chapter_for_reading(OpenChapterPayload {
        comic_source_path: comic.to_string_lossy().to_string(),
        chapter_source_path: chapter.to_string_lossy().to_string(),
    })
    .expect("open chapter")
}

#[test]
fn render_page_tiles_reassemble_pixel_exact() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    let chapter = comic.join("Chapter 1");
    fs::create_dir_all(&chapter).expect("chapter");
    create_strip(chapter.join("strip.png"), 1600, 5000);

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let chapter_id = open_chapter(&core, &comic, &chapter);

    let pages = core.get_chapter_pages(chapter_id).expect("pages");
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].tile_heights, vec![2048, 2048, 904]);

    let mut stacked = Vec::new();
    for (tile_index, expected_height) in [2048u32, 2048, 904].into_iter().enumerate() {
        let rendered = core
            .render_page_tile(RenderPageTilePayload {
                chapter_id,
                page_index: 0,
                tile_index,
            })
            .expect("render tile");
        assert_eq!(rendered.mime, "image/png");
        assert_eq!(rendered.width, 1600);
        assert_eq!(rendered.height, expected_height);
        // Tile texture bound: 2048x2048x4 = 16MB max decoded.
        assert!(rendered.width * rendered.height * 4 <= 16 * 1024 * 1024);
        let tile = image::load_from_memory(&rendered.bytes)
            .expect("decode tile")
            .to_rgb8();
        assert_eq!(tile.width(), 1600);
        assert_eq!(tile.height(), expected_height);
        stacked.extend_from_slice(tile.as_raw());
    }

    let original = image::open(chapter.join("strip.png"))
        .expect("open strip")
        .to_rgb8();
    assert_eq!(stacked.len(), original.as_raw().len());
    assert_eq!(stacked, original.as_raw().to_vec());
}

fn create_jpeg(path: impl AsRef<std::path::Path>, width: u32, height: u32) {
    let image = image::ImageBuffer::from_pixel(width, height, image::Rgb([10u8, 20, 30]));
    image.save(path).expect("save jpeg");
}

fn create_png_bytes(width: u32, height: u32) -> Vec<u8> {
    let image = ImageBuffer::from_pixel(width, height, Rgba([10u8, 20, 30, 255]));
    let mut cursor = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut cursor, image::ImageFormat::Png)
        .expect("encode png");
    cursor.into_inner()
}

fn create_zip_with_png_entries(path: impl AsRef<std::path::Path>, entries: &[(&str, u32, u32)]) {
    let file = fs::File::create(path).expect("create zip");
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    for (name, width, height) in entries {
        zip.start_file(name, options).expect("start file");
        zip.write_all(&create_png_bytes(*width, *height))
            .expect("write entry");
    }
    zip.finish().expect("finish zip");
}

#[test]
fn get_chapter_pages_skips_non_images_and_keeps_undecodable_entries() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    fs::create_dir_all(&library).expect("library");
    let comic = library.join("Mixed Comic.cbz");
    {
        let file = fs::File::create(&comic).expect("create zip");
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip.add_directory("extras/", options).expect("dir entry");
        zip.start_file("notes.txt", options).expect("start txt");
        zip.write_all(b"not a page").expect("write txt");
        zip.start_file("10.png", options).expect("start 10");
        zip.write_all(&create_png_bytes(200, 80)).expect("write 10");
        zip.start_file("5.png", options).expect("start 5");
        zip.write_all(b"not an image").expect("write 5");
        zip.start_file("2.png", options).expect("start 2");
        zip.write_all(&create_png_bytes(100, 50)).expect("write 2");
        zip.finish().expect("finish zip");
    }

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let chapter_id = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: comic.to_string_lossy().to_string(),
            chapter_source_path: comic.to_string_lossy().to_string(),
        })
        .expect("open chapter");

    let pages = core.get_chapter_pages(chapter_id).expect("pages");
    let names: Vec<&str> = pages.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["2.png", "5.png", "10.png"]);
    assert_eq!((pages[0].width, pages[0].height), (Some(100), Some(50)));
    assert_eq!(pages[0].tile_heights, vec![50]);
    assert_eq!(
        (pages[1].width, pages[1].height),
        (None, None),
        "undecodable page keeps unknown size"
    );
    assert_eq!(pages[1].tile_heights, vec![0]);
    assert_eq!((pages[2].width, pages[2].height), (Some(200), Some(80)));
    assert_eq!(pages[2].tile_heights, vec![80]);
}

#[test]
fn get_comic_thumbnail_fits_cover_and_caches_on_disk_and_in_memory() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    fs::create_dir_all(&comic).expect("comic");
    create_png(comic.join("cover.png"), 400, 200);
    let comic_path = comic.to_string_lossy().to_string();

    let core = ComicRdCore::open(&app_data).expect("open core");
    let first = core
        .get_comic_thumbnail(&comic_path, 100, 100)
        .expect("thumbnail");
    assert!(!first.is_empty());
    let decoded = image::load_from_memory(&first)
        .expect("decode thumbnail")
        .to_rgb8();
    assert_eq!(
        (decoded.width(), decoded.height()),
        (100, 50),
        "fits inside 100x100 keeping aspect"
    );
    let center = decoded.get_pixel(50, 25);
    for (channel, expected) in center.0.iter().zip([10u8, 20, 30]) {
        assert!(
            (*channel as i32 - expected as i32).abs() <= 4,
            "solid cover must stay solid after resize + jpeg: {center:?}"
        );
    }

    let thumbnails_dir = app_data.join("thumbnails");
    let cached_files = || {
        fs::read_dir(&thumbnails_dir)
            .expect("thumbnails dir")
            .count()
    };
    assert_eq!(cached_files(), 1, "cover cached on disk once");

    let second = core
        .get_comic_thumbnail(&comic_path, 100, 100)
        .expect("thumbnail again");
    assert!(
        std::sync::Arc::ptr_eq(&first, &second),
        "second call is a memory-cache hit"
    );

    // A fresh core (new process) serves the disk copy instead of regenerating.
    drop(core);
    let core = ComicRdCore::open(&app_data).expect("reopen core");
    let from_disk = core
        .get_comic_thumbnail(&comic_path, 100, 100)
        .expect("thumbnail from disk");
    assert_eq!(*from_disk, *first);
    assert_eq!(cached_files(), 1);
}

#[test]
fn render_page_tile_passthrough_counts_single_load_then_hit() {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    let chapter = comic.join("Chapter 1");
    fs::create_dir_all(&chapter).expect("chapter");
    create_png(chapter.join("001.png"), 800, 400);

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let chapter_id = open_chapter(&core, &comic, &chapter);

    let before = core.cache_stats_for_test();
    let rendered = core
        .render_page_tile(RenderPageTilePayload {
            chapter_id,
            page_index: 0,
            tile_index: 0,
        })
        .expect("render page");
    // Pass-through stays byte-identical to the source file (no decode).
    let source = fs::read(chapter.join("001.png")).expect("read source");
    assert_eq!(&*rendered.bytes, &source);
    let after_miss = core.cache_stats_for_test();
    assert_eq!(after_miss.page_bytes_loads - before.page_bytes_loads, 1);

    core.render_page_tile(RenderPageTilePayload {
        chapter_id,
        page_index: 0,
        tile_index: 0,
    })
    .expect("render page again");
    let after_hit = core.cache_stats_for_test();
    assert_eq!(after_hit.page_bytes_loads - after_miss.page_bytes_loads, 0);
    assert_eq!(after_hit.page_bytes_cache_hits - after_miss.page_bytes_cache_hits, 1);
}

/// The page's own bytes, and none of them kept.
#[test]
fn read_page_hands_out_the_file_and_caches_nothing() {
    let temp = tempdir().expect("tempdir");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    let chapter = comic.join("Chapter 1");
    fs::create_dir_all(&chapter).expect("chapter");
    create_strip(chapter.join("2.png"), 40, 60);
    create_strip(chapter.join("10.png"), 50, 70);
    let core = ComicRdCore::open(temp.path().join("app-data")).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let chapter_id = open_chapter(&core, &comic, &chapter);

    let second = core.read_page(chapter_id, 1).expect("the second page");
    assert_eq!(second, fs::read(chapter.join("10.png")).unwrap());
    assert!(core.read_page(chapter_id, 2).is_err());
    assert_eq!(core.cache_stats_for_test().page_bytes_loads, 0);
}

/// A folder chapter holding the one page `write_page` puts at `001.<ext>`.
fn open_single_page(
    extension: &str,
    write_page: impl FnOnce(&std::path::Path),
) -> (tempfile::TempDir, ComicRdCore, i64) {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    let comic = library.join("Comic A");
    let chapter = comic.join("Chapter 1");
    fs::create_dir_all(&chapter).expect("chapter");
    write_page(&chapter.join(format!("001.{extension}")));

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let chapter_id = open_chapter(&core, &comic, &chapter);
    (temp, core, chapter_id)
}

fn page_request(
    chapter_id: i64,
    width: u32,
    height: u32,
    tile_heights: &[u32],
) -> PagePixelsRequest {
    PagePixelsRequest {
        chapter_id,
        page_index: 0,
        width,
        height,
        tile_heights: tile_heights.to_vec(),
        contain: false,
    }
}

fn render_pixels(core: &ComicRdCore, request: PagePixelsRequest) -> PagePixels {
    core.render_page_pixels(request, &AtomicBool::new(false))
        .expect("render page pixels")
        .expect("not cancelled")
}

/// The point of rendering a page in one go: its tiles are one picture cut in
/// rows, with nothing lost or blended at the cuts, whether the page was
/// scaled down or went out as it is.
#[test]
fn render_page_pixels_tiles_are_one_page_cut_in_rows() {
    let (_temp, core, chapter_id) = open_single_page("png", |path| create_strip(path, 800, 3000));

    // (size asked for, tiles on screen) -> (size returned, rows per tile)
    let cases: [((u32, u32), Vec<u32>, (u32, u32), Vec<u32>); 4] = [
        // Larger than asked for: scaled down to it and cut where asked.
        ((700, 2625), vec![1024, 1024, 577], (700, 2625), vec![1024, 1024, 577]),
        // Smaller than asked for: as it is (the GPU scales it up), cut in
        // the same proportions.
        ((1000, 3750), vec![1024, 1024, 1024, 678], (800, 3000), vec![819, 819, 820, 542]),
        // Its own size.
        ((800, 3000), vec![1024, 1976], (800, 3000), vec![1024, 1976]),
        // Not larger on both sides: as it is, too.
        ((700, 3000), vec![1024, 1976], (800, 3000), vec![1024, 1976]),
    ];
    for ((width, height), tile_heights, returned, rows) in cases {
        let whole = render_pixels(&core, page_request(chapter_id, width, height, &[height]));
        assert_eq!((whole.width, whole.height), returned, "asked for {width}x{height}");
        assert_eq!(whole.tiles.len(), 1);
        assert_eq!(whole.tiles[0].bgra.len(), (returned.0 * returned.1 * 4) as usize);

        let cut = render_pixels(&core, page_request(chapter_id, width, height, &tile_heights));
        assert_eq!((cut.width, cut.height), returned);
        assert_eq!(
            cut.tiles.iter().map(|tile| (tile.width, tile.height)).collect::<Vec<_>>(),
            rows.iter().map(|&tile| (returned.0, tile)).collect::<Vec<_>>(),
            "asked for {width}x{height}"
        );
        let joined = cut
            .tiles
            .iter()
            .flat_map(|tile| tile.bgra.iter().copied())
            .collect::<Vec<_>>();
        assert!(joined == whole.tiles[0].bgra, "{width}x{height}: tiles differ from the page");
    }

    // What goes out as it is, is the picture itself.
    let own = render_pixels(&core, page_request(chapter_id, 800, 3000, &[3000]));
    let larger = render_pixels(&core, page_request(chapter_id, 1000, 3750, &[3750]));
    assert!(larger.tiles[0].bgra == own.tiles[0].bgra);
}

#[test]
fn render_page_pixels_are_bgra_and_untouched_at_the_pages_own_size() {
    let (_temp, core, chapter_id) = open_single_page("png", |path| create_strip(path, 800, 3000));

    let page = render_pixels(&core, page_request(chapter_id, 800, 3000, &[2048, 952]));
    // create_strip at (x, y): R = x, G = y, B = x + y (all mod 256).
    let expected = |x: usize, y: usize| {
        vec![((x + y) % 256) as u8, (y % 256) as u8, (x % 256) as u8, 255]
    };
    let at = |tile: usize, x: usize, y: usize| {
        let start = (y * 800 + x) * 4;
        page.tiles[tile].bgra[start..start + 4].to_vec()
    };
    assert_eq!(at(0, 0, 0), expected(0, 0));
    assert_eq!(at(0, 799, 2047), expected(799, 2047));
    assert_eq!(at(1, 0, 0), expected(0, 2048));
    assert_eq!(at(1, 799, 951), expected(799, 2999));
}

/// Colour JPEGs at their own size are decoded straight into their tiles, all
/// other pages take the general path: the pixels are those of the decoded
/// picture either way, and only size and cut depend on what was asked for.
#[test]
fn render_page_pixels_of_every_kind_of_jpeg_are_those_of_the_picture() {
    let picture = |x: u32, y: u32| (x * 4 + y) as u8;
    let mut gray = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut gray)
        .encode_image(&ImageBuffer::from_fn(61, 83, |x, y| image::Luma([picture(x, y)])))
        .expect("encode gray");
    let colour = include_bytes!("fixtures/page_420_restart.jpg");
    // The decoder fills up what is missing of a file that ends early.
    let cut_short = &colour[..colour.len() * 3 / 4];

    for (what, bytes) in [
        ("4:2:0", &colour[..]),
        ("progressive", include_bytes!("fixtures/page_progressive.jpg")),
        ("cmyk", include_bytes!("fixtures/page_cmyk.jpg")),
        ("gray", &gray),
        ("cut short", cut_short),
    ] {
        let mut expected = image::load_from_memory(bytes).expect(what).to_rgba8().into_raw();
        expected.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel.swap(0, 2));

        let (_temp, core, chapter_id) =
            open_single_page("jpg", |path| fs::write(path, bytes).expect("write page"));
        let page = render_pixels(&core, page_request(chapter_id, 61, 83, &[40, 43]));
        assert_eq!((page.width, page.height), (61, 83), "{what}");
        assert_eq!(
            page.tiles.iter().map(|tile| (tile.width, tile.height)).collect::<Vec<_>>(),
            [(61, 40), (61, 43)],
            "{what}"
        );
        let joined: Vec<u8> = page.tiles.iter().flat_map(|tile| tile.bgra.clone()).collect();
        assert!(joined == expected, "{what}: other pixels than the picture's");

        let smaller = render_pixels(&core, page_request(chapter_id, 30, 41, &[20, 21]));
        assert_eq!((smaller.width, smaller.height), (30, 41), "{what}");
    }
}

#[test]
fn render_page_pixels_stops_when_cancelled() {
    let (_temp, core, chapter_id) = open_single_page("png", |path| create_png(path, 800, 400));

    let cancelled = core
        .render_page_pixels(page_request(chapter_id, 400, 200, &[200]), &AtomicBool::new(true))
        .expect("a cancelled render is not an error");
    assert_eq!(cancelled, None);
}

#[test]
fn render_page_pixels_contain_keeps_the_shape_and_never_scales_up() {
    let contained = |width: u32, height: u32| {
        let (_temp, core, chapter_id) =
            open_single_page("png", |path| create_png(path, width, height));
        let page = render_pixels(
            &core,
            PagePixelsRequest {
                contain: true,
                ..page_request(chapter_id, 900, 1300, &[1300])
            },
        );
        assert_eq!(page.tiles.len(), 1);
        assert_eq!((page.tiles[0].width, page.tiles[0].height), (page.width, page.height));
        assert_eq!(page.tiles[0].bgra.len(), (page.width * page.height * 4) as usize);
        (page.width, page.height)
    };
    // Smaller than the box: as it is.
    assert_eq!(contained(200, 100), (200, 100));
    // Too wide, then too tall: scaled down into the box.
    assert_eq!(contained(2000, 1000), (900, 450));
    assert_eq!(contained(1000, 2600), (500, 1300));
}

#[test]
fn render_page_pixels_refuses_tiles_that_do_not_add_up() {
    let (_temp, core, chapter_id) = open_single_page("png", |path| create_png(path, 800, 400));
    let render = |request| core.render_page_pixels(request, &AtomicBool::new(false));

    assert!(render(page_request(chapter_id, 400, 200, &[100, 99])).is_err());
    assert!(render(page_request(chapter_id, 400, 200, &[200, 0])).is_err());
    assert!(render(page_request(chapter_id, 400, 200, &[])).is_err());
    assert!(render(page_request(chapter_id, 0, 200, &[200])).is_err());
    assert!(render(PagePixelsRequest {
        contain: true,
        ..page_request(chapter_id, 400, 200, &[100, 100])
    })
    .is_err());
    // A page that is not there.
    assert!(render(PagePixelsRequest {
        page_index: 1,
        ..page_request(chapter_id, 400, 200, &[200])
    })
    .is_err());
    assert!(render(page_request(chapter_id, 400, 200, &[100, 100])).is_ok());
}

#[test]
fn render_page_pixels_fails_on_a_corrupt_page() {
    let (_temp, core, chapter_id) = open_single_page("png", |path| {
        fs::write(path, b"not an image at all").expect("write corrupt page")
    });

    let error = core
        .render_page_pixels(page_request(chapter_id, 400, 200, &[200]), &AtomicBool::new(false))
        .expect_err("a corrupt page cannot be rendered");
    assert!(error.contains("failed decoding page"), "{error}");
}

#[test]
fn render_page_pixels_of_an_animated_gif_is_its_first_frame() {
    use image::codecs::gif::GifEncoder;
    use image::Frame;

    let (_temp, core, chapter_id) = open_single_page("gif", |path| {
        let frame = |color: [u8; 4]| Frame::new(ImageBuffer::from_pixel(16, 8, Rgba(color)));
        let mut encoder = GifEncoder::new(fs::File::create(path).expect("create gif"));
        encoder
            .encode_frames([frame([255, 0, 0, 255]), frame([0, 0, 255, 255])])
            .expect("encode gif");
    });

    let page = render_pixels(&core, page_request(chapter_id, 16, 8, &[8]));
    // Red, as BGRA; the palette may be a shade off.
    let pixel = &page.tiles[0].bgra[..4];
    assert!(pixel[2] > 200 && pixel[0] < 50 && pixel[1] < 50, "{pixel:?}");
}

/// Fixture entries: archive path and file bytes.
type ArchiveEntries<'a> = [(&'a str, Vec<u8>)];

/// Entries of a cb7/cbt fixture: two pages out of order, a nested page, and
/// the noise readers must skip (a text file, macOS metadata, a dotfile).
fn mixed_archive_entries() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("10.png", create_png_bytes(200, 80)),
        ("notes.txt", b"not a page".to_vec()),
        ("__MACOSX/._2.png", b"resource fork".to_vec()),
        ("sub/.hidden.png", create_png_bytes(10, 10)),
        ("2.png", create_png_bytes(100, 50)),
        ("sub/3.png", create_png_bytes(120, 60)),
    ]
}

fn create_cb7(path: &std::path::Path, entries: &ArchiveEntries) {
    let mut writer = sevenz_rust2::ArchiveWriter::create(path).expect("create 7z");
    for (name, bytes) in entries {
        writer
            .push_archive_entry(
                sevenz_rust2::ArchiveEntry::new_file(name),
                Some(std::io::Cursor::new(bytes.clone())),
            )
            .expect("push 7z entry");
    }
    writer.finish().expect("finish 7z");
}

fn create_cbt(path: &std::path::Path, entries: &ArchiveEntries) {
    let file = fs::File::create(path).expect("create tar");
    let mut builder = tar::Builder::new(file);
    for (name, bytes) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, name, bytes.as_slice())
            .expect("append tar entry");
    }
    builder.finish().expect("finish tar");
}

fn assert_mixed_archive_reads(file_name: &str, create: fn(&std::path::Path, &ArchiveEntries)) {
    let temp = tempdir().expect("tempdir");
    let app_data = temp.path().join("app-data");
    let library = temp.path().join("library");
    fs::create_dir_all(&library).expect("library");
    let comic = library.join(file_name);
    create(&comic, &mixed_archive_entries());

    let core = ComicRdCore::open(&app_data).expect("open core");
    core.set_setting(
        "library_source_input",
        &serde_json::to_string(&library).unwrap(),
    )
    .expect("set library source");
    let chapter_id = core
        .open_chapter_for_reading(OpenChapterPayload {
            comic_source_path: comic.to_string_lossy().to_string(),
            chapter_source_path: comic.to_string_lossy().to_string(),
        })
        .expect("open chapter");

    let pages = core.get_chapter_pages(chapter_id).expect("pages");
    let names: Vec<&str> = pages.iter().map(|p| p.name.as_str()).collect();
    // Same order and names as zip/rar: natural sort over the entry paths.
    assert_eq!(names, ["2.png", "10.png", "sub/3.png"], "{file_name}");
    assert_eq!((pages[0].width, pages[0].height), (Some(100), Some(50)));
    assert_eq!((pages[1].width, pages[1].height), (Some(200), Some(80)));
    assert_eq!((pages[2].width, pages[2].height), (Some(120), Some(60)));

    let rendered = core
        .render_page_tile(RenderPageTilePayload {
            chapter_id,
            page_index: 1,
            tile_index: 0,
        })
        .expect("render page");
    assert_eq!((rendered.width, rendered.height), (200, 80), "{file_name}");
    assert!(!rendered.bytes.is_empty());

    // Closing the chapter deletes its extracted session.
    let sessions = app_data.join("rar-sessions");
    assert!(sessions.join(format!("chapter-{chapter_id}")).exists());
    core.evict_chapter_pages(chapter_id, Vec::new());
    assert!(!sessions.join(format!("chapter-{chapter_id}")).exists());
}

#[test]
fn cb7_chapters_list_render_and_clean_up_like_cbr() {
    assert_mixed_archive_reads("Seven Comic.cb7", create_cb7);
}

#[test]
fn cbt_chapters_list_render_and_clean_up_like_cbr() {
    assert_mixed_archive_reads("Tar Comic.cbt", create_cbt);
}
