//! Covers: cut to shape from the first page, kept in memory and on disk.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ColorType, DynamicImage};

use crate::ComicRdCore;
use crate::archive::folder::{image_entries_in_dir, image_entries_in_dir_shallow, is_cover};
use crate::archive::{archive_image_bytes, archive_image_entries};
use crate::comic::chapters::discover_chapter_entries_for_comic;
use crate::imaging::resize::fir_resize;

const THUMBNAIL_CACHE_CAP: usize = 64;

const DEFAULT_THUMBNAIL_QUALITY: u8 = 85;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ThumbnailKey {
    source_path: String,
    max_width: u32,
    max_height: u32,
}

#[derive(Default)]
pub(crate) struct ThumbnailCache {
    state: Mutex<ThumbnailCacheState>,
}

#[derive(Default)]
struct ThumbnailCacheState {
    entries: HashMap<ThumbnailKey, Arc<Vec<u8>>>,
    order: VecDeque<ThumbnailKey>,
    /// Bytes in the on-disk cache, tracked so the cap check is O(1) per
    /// write instead of a full directory scan. `None` until first measured.
    disk_bytes: Option<u64>,
}

impl ThumbnailCacheState {
    fn touch(&mut self, key: &ThumbnailKey) {
        self.order.retain(|k| k != key);
        self.order.push_back(key.clone());
    }

    fn remember(&mut self, key: ThumbnailKey, bytes: Arc<Vec<u8>>) {
        self.entries.insert(key.clone(), bytes);
        self.touch(&key);
        while self.order.len() > THUMBNAIL_CACHE_CAP {
            let Some(old_key) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&old_key);
        }
    }
}

impl ThumbnailCache {
    fn lock_state(&self) -> Result<MutexGuard<'_, ThumbnailCacheState>, String> {
        self.state
            .lock()
            .map_err(|_| "thumbnail cache lock poisoned".to_string())
    }

    pub(crate) fn get(
        &self,
        source_path: &str,
        max_width: u32,
        max_height: u32,
    ) -> Option<Arc<Vec<u8>>> {
        let key = ThumbnailKey {
            source_path: source_path.to_string(),
            max_width,
            max_height,
        };
        let mut state = self.lock_state().ok()?;
        let bytes = state.entries.get(&key).cloned()?;
        state.touch(&key);
        Some(bytes)
    }

    pub(crate) fn insert(
        &self,
        source_path: &str,
        max_width: u32,
        max_height: u32,
        bytes: Arc<Vec<u8>>,
    ) -> Result<(), String> {
        let key = ThumbnailKey {
            source_path: source_path.to_string(),
            max_width,
            max_height,
        };
        let mut state = self.lock_state()?;
        state.remember(key, bytes);
        Ok(())
    }

    /// Account for a thumbnail just written to disk and trim the directory
    /// only when the running total exceeds the cap. The directory is scanned
    /// once per process (first write) and again only by a trim; every other
    /// write is a counter bump. The total is approximate under concurrent
    /// writes; a trim re-measures it exactly.
    pub(crate) fn record_disk_write(
        &self,
        thumbnail_dir: &Path,
        written: u64,
    ) -> Result<(), String> {
        self.record_disk_write_with_cap(thumbnail_dir, written, MAX_DISK_CACHE_BYTES)
    }

    fn record_disk_write_with_cap(
        &self,
        thumbnail_dir: &Path,
        written: u64,
        max_bytes: u64,
    ) -> Result<(), String> {
        let tracked = {
            let mut state = self.lock_state()?;
            state.disk_bytes = state.disk_bytes.map(|total| total + written);
            state.disk_bytes
        };
        // Scans and deletes run outside the lock (plain IO); the scan
        // already includes the file just written.
        let total = match tracked {
            Some(total) => total,
            None => disk_cache_bytes(thumbnail_dir)?,
        };
        let total = if total > max_bytes {
            trim_disk_cache(thumbnail_dir, max_bytes)?
        } else {
            total
        };
        self.lock_state()?.disk_bytes = Some(total);
        Ok(())
    }

    /// Drop the tracked disk total after files were removed behind the
    /// cache's back (orphan purge); the next write re-measures.
    pub(crate) fn forget_disk_usage(&self) {
        if let Ok(mut state) = self.lock_state() {
            state.disk_bytes = None;
        }
    }
}

impl ComicRdCore {
    pub fn get_comic_thumbnail(
        &self,
        source_path: &str,
        max_width: u32,
        max_height: u32,
    ) -> Result<Arc<Vec<u8>>, String> {
        if let Some(cached) = self.thumbnail_cache.get(source_path, max_width, max_height) {
            return Ok(cached);
        }

        if let Some(bytes) =
            read_disk_thumbnail(&self.thumbnail_dir, source_path, max_width, max_height)
        {
            let shared = Arc::new(bytes);
            self.thumbnail_cache
                .insert(source_path, max_width, max_height, Arc::clone(&shared))?;
            return Ok(shared);
        }

        let bytes = generate_thumbnail_bytes(source_path, max_width, max_height)?;
        if !bytes.is_empty() {
            match write_disk_thumbnail(
                &self.thumbnail_dir,
                source_path,
                max_width,
                max_height,
                &bytes,
            ) {
                Ok(()) => {
                    if let Err(e) = self
                        .thumbnail_cache
                        .record_disk_write(&self.thumbnail_dir, bytes.len() as u64)
                    {
                        eprintln!("failed trimming thumbnail disk cache: {e}");
                    }
                }
                Err(e) => eprintln!("failed writing thumbnail to disk cache: {e}"),
            }
            self.thumbnail_cache
                .insert(source_path, max_width, max_height, Arc::clone(&bytes))?;
        }
        Ok(bytes)
    }
}

/// Load the first suitable image bytes for a comic source.
///
/// For folder comics this first tries root-level images, one named like a
/// cover before the others. If the folder has none, it falls back to the first
/// page of the earliest chapter that contains images.
/// For archive comics this reads the first image entry in natural order.
///
/// Returns an empty `Vec` when the source has no usable images at all (empty
/// folder, no chapter with images, or empty archive). This lets callers treat
/// "no content" as a silent fallback rather than an error.
pub(crate) fn load_cover_image_bytes(source_path: &str) -> Result<Vec<u8>, String> {
    let path = Path::new(source_path);
    if !path.exists() {
        // The comic source was moved or deleted after the library was listed.
        // Treat this as a silent fallback so the UI can show a placeholder
        // thumbnail instead of an error.
        return Ok(Vec::new());
    }
    if path.is_dir() {
        let root_images = image_entries_in_dir_shallow(path);
        let cover = root_images.iter().find(|image| is_cover(image));
        if let Some(cover) = cover.or(root_images.first()) {
            return std::fs::read(cover).map_err(|e| format!("failed reading cover image: {e}"));
        }

        // Fall back to the first readable page of chapter 1 (or the first
        // chapter that actually contains images).
        let chapters = discover_chapter_entries_for_comic(source_path)?;
        for chapter in chapters {
            if let Ok(bytes) = first_page_bytes(&chapter.source_path, &chapter.source_type) {
                return Ok(bytes);
            }
        }
        Ok(Vec::new())
    } else {
        let entries = archive_image_entries(path)?;
        let Some(first) = entries.first() else {
            return Ok(Vec::new());
        };
        archive_image_bytes(path, first)
    }
}

/// Read the first image page from a chapter source (folder or archive).
fn first_page_bytes(source_path: &str, source_type: &str) -> Result<Vec<u8>, String> {
    match source_type {
        "folder" => {
            let path = Path::new(source_path);
            let entries = image_entries_in_dir(path);
            let Some(first) = entries.first() else {
                return Err("no images found in chapter folder".to_string());
            };
            std::fs::read(first).map_err(|e| format!("failed reading chapter page: {e}"))
        }
        _ => {
            let path = Path::new(source_path);
            let entries = archive_image_entries(path)?;
            let Some(first) = entries.first() else {
                return Err("no images found in chapter archive".to_string());
            };
            archive_image_bytes(path, first)
        }
    }
}

/// `img` cut to the shape of `max_width` x `max_height`, scaled down to that
/// size and never up. A page that is too tall keeps its top, where a webtoon
/// begins; one that is too wide keeps its middle. With covers at 2:3, that top
/// is as long as one ordinary page, which is 1.42 to 1.5 times as high as wide.
///
/// A card fills itself with the cover and hides what sticks out. Fitting the
/// whole page into the box instead left the first page of a webtoon, 720 x
/// 5360, only 40 pixels wide, and the card stretched those.
fn fill_thumbnail(img: &DynamicImage, max_width: u32, max_height: u32) -> DynamicImage {
    let (orig_w, orig_h) = (u64::from(img.width()), u64::from(img.height()));
    let (box_w, box_h) = (u64::from(max_width.max(1)), u64::from(max_height.max(1)));
    let (crop_w, crop_h) = if orig_w * box_h > orig_h * box_w {
        ((orig_h * box_w / box_h).max(1), orig_h)
    } else {
        (orig_w, (orig_w * box_h / box_w).max(1))
    };
    // Neither side is larger than the image's own, so they fit a u32.
    let (crop_w, crop_h) = (crop_w as u32, crop_h as u32);
    let cut = img.crop_imm((img.width() - crop_w) / 2, 0, crop_w, crop_h);

    let new_w = crop_w.min(max_width.max(1));
    let new_h = crop_h.min(max_height.max(1));
    if (new_w, new_h) == (crop_w, crop_h) {
        return cut;
    }
    // SIMD fast path shared with the reader (5x cheaper than the image
    // crate); exotic pixel types (16-bit) keep the image-crate fallback.
    fir_resize(&cut, new_w, new_h)
        .unwrap_or_else(|| cut.resize_exact(new_w, new_h, FilterType::Triangle))
}

/// Generate a JPEG thumbnail for a comic source.
///
/// Returns an empty `Arc<Vec<u8>>` when the source has no usable cover image
/// (empty folder, no chapter with images, or empty archive). Callers should
/// treat this as a silent fallback and skip cache writes.
pub(crate) fn generate_thumbnail_bytes(
    source_path: &str,
    max_width: u32,
    max_height: u32,
) -> Result<Arc<Vec<u8>>, String> {
    let cover_bytes = load_cover_image_bytes(source_path)?;
    if cover_bytes.is_empty() {
        return Ok(Arc::new(Vec::new()));
    }
    let img = image::load_from_memory(&cover_bytes)
        .map_err(|e| format!("failed decoding cover image: {e}"))?;
    let thumbnail = fill_thumbnail(&img, max_width, max_height);

    let rgb = thumbnail.to_rgb8();
    let mut output = Vec::new();
    JpegEncoder::new_with_quality(&mut output, DEFAULT_THUMBNAIL_QUALITY)
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ColorType::Rgb8.into(),
        )
        .map_err(|e| format!("failed encoding thumbnail: {e}"))?;

    Ok(Arc::new(output))
}

const MAX_DISK_CACHE_BYTES: u64 = 200 * 1024 * 1024;

fn fnv1a_64(data: &str) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    const FNV_PRIME: u64 = 0x100000001b3;
    let mut hash = FNV_OFFSET;
    for b in data.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// The `c` (cropped) keeps covers written before they were cut to shape from
/// being served; those go when the cache is trimmed.
fn disk_cache_filename(source_path: &str, max_width: u32, max_height: u32) -> String {
    format!(
        "{}x{}c-{:016x}.jpg",
        max_width,
        max_height,
        fnv1a_64(source_path)
    )
}

pub(crate) fn read_disk_thumbnail(
    thumbnail_dir: &Path,
    source_path: &str,
    max_width: u32,
    max_height: u32,
) -> Option<Vec<u8>> {
    let path = thumbnail_dir.join(disk_cache_filename(source_path, max_width, max_height));
    if !path.is_file() {
        return None;
    }
    fs::read(&path).ok()
}

pub(crate) fn write_disk_thumbnail(
    thumbnail_dir: &Path,
    source_path: &str,
    max_width: u32,
    max_height: u32,
    bytes: &[u8],
) -> Result<(), String> {
    fs::create_dir_all(thumbnail_dir).map_err(|e| format!("failed creating thumbnail dir: {e}"))?;
    let path = thumbnail_dir.join(disk_cache_filename(source_path, max_width, max_height));
    fs::write(&path, bytes).map_err(|e| format!("failed writing thumbnail: {e}"))?;
    Ok(())
}

/// Regular files in the cache dir as (path, size, mtime).
fn disk_cache_entries(
    thumbnail_dir: &Path,
) -> Result<Vec<(std::path::PathBuf, u64, SystemTime)>, String> {
    let mut entries = Vec::new();
    for entry in
        fs::read_dir(thumbnail_dir).map_err(|e| format!("failed reading thumbnail dir: {e}"))?
    {
        let entry = entry.map_err(|e| format!("failed reading dir entry: {e}"))?;
        let meta = entry
            .metadata()
            .map_err(|e| format!("failed reading metadata: {e}"))?;
        if meta.is_file() {
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            entries.push((entry.path(), meta.len(), modified));
        }
    }
    Ok(entries)
}

fn disk_cache_bytes(thumbnail_dir: &Path) -> Result<u64, String> {
    Ok(disk_cache_entries(thumbnail_dir)?
        .iter()
        .map(|(_, size, _)| *size)
        .sum())
}

/// Delete the oldest files until the dir fits `max_bytes`. Returns the
/// bytes left on disk.
fn trim_disk_cache(thumbnail_dir: &Path, max_bytes: u64) -> Result<u64, String> {
    let mut entries = disk_cache_entries(thumbnail_dir)?;
    let mut total: u64 = entries.iter().map(|(_, size, _)| *size).sum();
    if total <= max_bytes {
        return Ok(total);
    }

    entries.sort_by_key(|entry| entry.2);
    for (path, size, _) in entries {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
    Ok(total)
}

/// Delete cached thumbnail files whose source path is not in
/// `valid_source_paths`. Returns the number of files removed and the bytes
/// freed. Used by database optimization so deleted comics do not leave junk
/// cover images behind.
pub(crate) fn purge_orphan_thumbnails(
    thumbnail_dir: &Path,
    valid_source_paths: &HashSet<String>,
) -> Result<(usize, u64), String> {
    let valid_hashes: HashSet<u64> = valid_source_paths
        .iter()
        .map(|path| fnv1a_64(path))
        .collect();

    let mut removed = 0usize;
    let mut freed_bytes = 0u64;
    for entry in
        fs::read_dir(thumbnail_dir).map_err(|e| format!("failed reading thumbnail dir: {e}"))?
    {
        let entry = entry.map_err(|e| format!("failed reading dir entry: {e}"))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some((dimensions, hash_hex)) = name.split_once('-') else {
            continue;
        };
        if !dimensions.contains('x') || !hash_hex.ends_with(".jpg") {
            continue;
        }
        let Some(hash_hex) = hash_hex.strip_suffix(".jpg") else {
            continue;
        };
        let Ok(hash) = u64::from_str_radix(hash_hex, 16) else {
            continue;
        };
        if valid_hashes.contains(&hash) {
            continue;
        }
        let meta = entry.metadata().ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        if fs::remove_file(entry.path()).is_ok() {
            removed += 1;
            freed_bytes += size;
        }
    }
    Ok((removed, freed_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_cache_stores_and_evicts() {
        let cache = ThumbnailCache::default();
        let key = "comic/one";
        let bytes = Arc::new(vec![1, 2, 3]);
        cache.insert(key, 200, 300, Arc::clone(&bytes)).unwrap();
        assert_eq!(cache.get(key, 200, 300), Some(bytes));
        assert!(cache.get(key, 100, 100).is_none());
    }

    #[test]
    fn fill_thumbnail_is_as_large_as_the_box_whatever_the_page_looks_like() {
        // A webtoon's first page, a spread, a square and an ordinary cover.
        for (width, height) in [(720, 5360), (1200, 576), (1080, 1080), (850, 1277)] {
            let img = DynamicImage::new_rgb8(width, height);
            let thumb = fill_thumbnail(&img, 200, 300);
            assert_eq!(
                (thumb.width(), thumb.height()),
                (200, 300),
                "{width}x{height}"
            );
        }
    }

    #[test]
    fn fill_thumbnail_shows_the_top_of_a_tall_page_and_the_middle_of_a_wide_one() {
        let red = image::Rgb([255u8, 0, 0]);
        let blue = image::Rgb([0u8, 0, 255]);
        let tall = image::ImageBuffer::from_fn(100, 900, |_, y| if y < 200 { red } else { blue });
        let wide =
            image::ImageBuffer::from_fn(
                900,
                100,
                |x, _| {
                    if (300..600).contains(&x) { red } else { blue }
                },
            );
        for img in [tall, wide] {
            let thumb = fill_thumbnail(&DynamicImage::ImageRgb8(img), 50, 50).to_rgb8();
            assert!(thumb.pixels().all(|pixel| *pixel == red));
        }
    }

    #[test]
    fn fill_thumbnail_keeps_the_proportions() {
        // A square of 400 pixels at the top, centred, on a tall page and on a
        // wide one. It has to come out as a square, not squeezed or stretched.
        for (width, height, side) in [(800, 5360, 100), (1200, 600, 200)] {
            let left = (width - 400) / 2;
            let img = image::ImageBuffer::from_fn(width, height, |x, y| {
                let inside = (left..left + 400).contains(&x) && y < 400;
                image::Rgb([if inside { 255u8 } else { 0 }; 3])
            });
            let thumb = fill_thumbnail(&DynamicImage::ImageRgb8(img), 200, 300).to_rgb8();
            let bright = |x, y| thumb.get_pixel(x, y).0[0] > 127;
            let across = (0..200).filter(|x| bright(*x, 10)).count();
            let down = (0..300).filter(|y| bright(100, *y)).count();
            assert_eq!((across, down), (side, side), "{width}x{height}");
        }
    }

    #[test]
    fn fill_thumbnail_does_not_upscale() {
        let img = DynamicImage::new_rgb8(50, 50);
        let thumb = fill_thumbnail(&img, 100, 100);
        assert_eq!((thumb.width(), thumb.height()), (50, 50));
        let thumb = fill_thumbnail(&img, 200, 300);
        assert_eq!((thumb.width(), thumb.height()), (33, 50));
    }

    #[test]
    fn fill_thumbnail_falls_back_for_16bit_pixels() {
        let img = DynamicImage::ImageRgb16(image::ImageBuffer::from_pixel(
            400,
            200,
            image::Rgb([1000u16, 2000, 3000]),
        ));
        let thumb = fill_thumbnail(&img, 100, 100);
        assert_eq!((thumb.width(), thumb.height()), (100, 100));
    }

    #[test]
    fn fill_thumbnail_keeps_solid_color() {
        let img = DynamicImage::ImageRgb8(image::ImageBuffer::from_pixel(
            400,
            200,
            image::Rgb([10u8, 20, 30]),
        ));
        let thumb = fill_thumbnail(&img, 100, 100).to_rgb8();
        assert!(thumb.pixels().all(|p| {
            p.0.iter()
                .zip([10u8, 20, 30])
                .all(|(c, e)| (*c as i32 - e as i32).abs() <= 1)
        }));
    }

    #[test]
    fn fill_thumbnail_never_yields_zero_dimension() {
        for (width, height) in [(1000, 1), (1, 1000)] {
            let img = DynamicImage::new_rgb8(width, height);
            let thumb = fill_thumbnail(&img, 200, 300);
            assert_eq!(thumb.width(), 1);
            assert_eq!(thumb.height(), 1);
        }
    }

    #[test]
    fn trim_disk_cache_removes_oldest_until_under_cap() {
        let dir = tempdir();
        let dir = Path::new(&dir);
        for (i, source) in ["/library/A", "/library/B", "/library/C"]
            .iter()
            .enumerate()
        {
            write_disk_thumbnail(dir, source, 200, 300, &[0u8; 100]).unwrap();
            set_mtime(dir, source, 1 + i as u64);
        }
        assert_eq!(
            trim_disk_cache(dir, 1000).unwrap(),
            300,
            "under cap: nothing removed"
        );
        assert_eq!(
            trim_disk_cache(dir, 250).unwrap(),
            200,
            "oldest file removed"
        );
        assert!(read_disk_thumbnail(dir, "/library/A", 200, 300).is_none());
        assert!(read_disk_thumbnail(dir, "/library/C", 200, 300).is_some());
    }

    #[test]
    fn record_disk_write_measures_once_then_counts() {
        let dir = tempdir();
        let dir = Path::new(&dir);
        let cache = ThumbnailCache::default();
        write_disk_thumbnail(dir, "/library/A", 200, 300, &[0u8; 100]).unwrap();
        cache.record_disk_write(dir, 100).unwrap();
        assert_eq!(cache.lock_state().unwrap().disk_bytes, Some(100));
        // Counted, not re-scanned: no file was written for this call.
        cache.record_disk_write(dir, 50).unwrap();
        assert_eq!(cache.lock_state().unwrap().disk_bytes, Some(150));
        cache.forget_disk_usage();
        assert_eq!(cache.lock_state().unwrap().disk_bytes, None);
    }

    #[test]
    fn record_disk_write_trims_only_when_over_cap() {
        let dir = tempdir();
        let dir = Path::new(&dir);
        let cache = ThumbnailCache::default();
        for (i, source) in ["/library/A", "/library/B", "/library/C"]
            .iter()
            .enumerate()
        {
            write_disk_thumbnail(dir, source, 200, 300, &[0u8; 100]).unwrap();
            set_mtime(dir, source, 1 + i as u64);
        }
        // First write of the process measures the dir (300 bytes) and trims
        // because it is over the 250-byte cap: the oldest file goes.
        cache.record_disk_write_with_cap(dir, 100, 250).unwrap();
        assert_eq!(cache.lock_state().unwrap().disk_bytes, Some(200));
        assert!(read_disk_thumbnail(dir, "/library/A", 200, 300).is_none());
        assert!(read_disk_thumbnail(dir, "/library/B", 200, 300).is_some());

        // Under the cap: no scan, no deletion, just counting.
        write_disk_thumbnail(dir, "/library/D", 200, 300, &[0u8; 50]).unwrap();
        set_mtime(dir, "/library/D", 10);
        cache.record_disk_write_with_cap(dir, 50, 250).unwrap();
        assert_eq!(cache.lock_state().unwrap().disk_bytes, Some(250));
        assert!(read_disk_thumbnail(dir, "/library/B", 200, 300).is_some());

        // Over the cap again: trim drops the next-oldest and re-measures.
        write_disk_thumbnail(dir, "/library/E", 200, 300, &[0u8; 100]).unwrap();
        set_mtime(dir, "/library/E", 11);
        cache.record_disk_write_with_cap(dir, 100, 250).unwrap();
        assert_eq!(cache.lock_state().unwrap().disk_bytes, Some(250));
        assert!(read_disk_thumbnail(dir, "/library/B", 200, 300).is_none());
        assert!(read_disk_thumbnail(dir, "/library/E", 200, 300).is_some());
    }

    /// Explicit mtimes: same-tick writes would make "oldest" ambiguous.
    fn set_mtime(dir: &Path, source: &str, secs: u64) {
        std::fs::File::options()
            .write(true)
            .open(dir.join(disk_cache_filename(source, 200, 300)))
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs))
            .unwrap();
    }

    #[test]
    fn load_cover_returns_empty_for_empty_folder() {
        let dir = tempdir();
        let result = load_cover_image_bytes(dir.to_str().unwrap()).unwrap();
        assert!(result.is_empty(), "expected empty bytes for empty folder");
    }

    #[test]
    fn load_cover_returns_empty_for_missing_path() {
        let dir = tempdir();
        let missing = dir.join("does-not-exist");
        let result = load_cover_image_bytes(missing.to_str().unwrap()).unwrap();
        assert!(
            result.is_empty(),
            "expected empty bytes for missing source path"
        );
    }

    #[test]
    fn load_cover_returns_empty_for_folder_with_empty_chapter() {
        let dir = tempdir();
        std::fs::create_dir(dir.join("Chapter 1")).unwrap();
        let result = load_cover_image_bytes(dir.to_str().unwrap()).unwrap();
        assert!(
            result.is_empty(),
            "expected empty bytes when chapters have no images"
        );
    }

    #[test]
    fn generate_thumbnail_returns_empty_for_empty_folder() {
        let dir = tempdir();
        let result = generate_thumbnail_bytes(dir.to_str().unwrap(), 200, 300).unwrap();
        assert!(
            result.is_empty(),
            "expected empty thumbnail for empty folder"
        );
    }

    #[test]
    fn purge_orphan_thumbnails_removes_only_stale_cover_files() {
        let dir = tempdir();
        let dir = Path::new(&dir);
        let keep_path = "/library/Comic Keep";
        let stale_path = "/library/Comic Deleted";
        let valid: HashSet<String> = [keep_path.to_string()].into();

        write_disk_thumbnail(dir, keep_path, 200, 300, b"keep-cover").unwrap();
        write_disk_thumbnail(dir, stale_path, 200, 300, b"stale-cover").unwrap();
        write_disk_thumbnail(dir, stale_path, 400, 600, b"stale-cover-2").unwrap();

        let (removed, freed) = purge_orphan_thumbnails(dir, &valid).unwrap();
        assert_eq!(removed, 2, "stale covers must be removed");
        assert!(freed > 0, "freed bytes must count removed cover files");
        assert!(
            read_disk_thumbnail(dir, keep_path, 200, 300).is_some(),
            "valid cover must be kept"
        );
        assert!(
            read_disk_thumbnail(dir, stale_path, 200, 300).is_none(),
            "stale cover must be gone"
        );
        assert!(
            read_disk_thumbnail(dir, stale_path, 400, 600).is_none(),
            "second stale cover must be gone"
        );
    }

    #[test]
    fn purge_orphan_thumbnails_ignores_non_thumbnail_files() {
        let dir = tempdir();
        let dir = Path::new(&dir);
        let junk = dir.join("readme.txt");
        std::fs::write(&junk, b"junk").unwrap();
        let valid: HashSet<String> = HashSet::new();

        let (removed, _freed) = purge_orphan_thumbnails(dir, &valid).unwrap();
        assert_eq!(removed, 0);
        assert!(junk.exists(), "non-thumbnail files must be untouched");
    }

    fn tempdir() -> std::path::PathBuf {
        let base = std::env::temp_dir().join(format!(
            "comicrd_thumb_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        base
    }
}
