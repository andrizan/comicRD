//! The data the core hands out and takes in.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Name,
    FolderDate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RawComic {
    pub title: String,
    pub source_path: String,
    pub source_type: String,
    pub date_modified: i64,
    pub chapter_count: i64,
    pub read_chapter_count: i64,
    pub in_progress_chapter_count: i64,
    pub size_bytes: i64,
    /// From ComicInfo.xml, once the comic was scanned or opened.
    pub genres: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Library {
    pub id: i64,
    pub path: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OptimizeDatabaseResult {
    pub database_size_before: i64,
    pub database_size_after: i64,
    pub removed_comics: i64,
    pub removed_chapters: i64,
    pub removed_reading_progress: i64,
    pub removed_page_bookmarks: i64,
    pub removed_chapter_bookmarks: i64,
    pub removed_favorites: i64,
    pub removed_thumbnails: i64,
    pub removed_thumbnail_bytes: i64,
    pub skipped_library_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanSummary {
    pub comics: usize,
    pub chapters: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScanProgress {
    pub processed: usize,
    pub total: usize,
    pub current_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LibraryScanStatus {
    pub running: bool,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub last_summary: Option<ScanSummary>,
    pub progress: Option<ScanProgress>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RawChapter {
    pub title: String,
    pub chapter_index: i64,
    pub source_path: String,
    pub source_type: String,
    pub date_modified: i64,
    pub page_count: i64,
    pub is_read: bool,
    pub last_page: i64,
    pub total_pages: i64,
    pub size_bytes: i64,
    pub progress_updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PageInfo {
    pub index: usize,
    pub name: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// The files of one kind in a chapter, told by their extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileKind {
    /// In lower case and without the dot; empty for files that have none.
    pub extension: String,
    pub files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChapterContext {
    pub chapter_id: i64,
    pub comic_id: i64,
    pub comic_source_path: String,
    pub chapter_source_path: String,
    pub comic_title: String,
    pub title: String,
    pub chapter_index: i64,
    pub chapter_position: i64,
    pub chapter_total: i64,
    pub prev_chapter_id: Option<i64>,
    pub prev_chapter_title: Option<String>,
    pub next_chapter_id: Option<i64>,
    pub next_chapter_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReadingProgress {
    pub chapter_id: i64,
    pub last_page: i64,
    pub total_pages: i64,
    pub is_read: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PageBookmark {
    pub id: i64,
    pub chapter_id: i64,
    pub page: i64,
    pub created_at: i64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Favorite {
    pub id: i64,
    pub comic_source_path: String,
    pub comic_title: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReadingHistoryEntry {
    pub comic_source_path: String,
    pub comic_title: String,
    pub chapter_title: String,
    pub chapter_source_path: String,
    pub chapter_id: i64,
    pub last_page: i64,
    pub total_pages: i64,
    pub is_read: bool,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OpenChapterPayload {
    pub comic_source_path: String,
    pub chapter_source_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SaveProgressPayload {
    pub chapter_id: i64,
    pub last_page: i64,
    pub total_pages: i64,
    pub is_read: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavePageBookmarkPayload {
    pub chapter_id: i64,
    pub page: i64,
    pub note: Option<String>,
}

/// Pixels of one page tile, ready to upload: BGRA, 8 bits per channel,
/// straight alpha, rows tightly packed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TilePixels {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// One page to render with [`ComicRdCore::render_page_pixels`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagePixelsRequest {
    pub chapter_id: i64,
    pub page_index: usize,
    /// Size on screen in device pixels. A picture larger than this on both
    /// sides comes back scaled down to exactly this size; any other picture
    /// comes back as it is, for the GPU to scale. Nothing is scaled up here.
    pub width: u32,
    pub height: u32,
    /// Heights of the tiles on screen, top to bottom; they add up to
    /// `height`. A page that comes back at another height is cut in the same
    /// proportions.
    pub tile_heights: Vec<u32>,
    /// Keep the picture's own shape inside `width` x `height` instead of
    /// filling it: for pages whose size was not known up front. One tile,
    /// never scaled up.
    pub contain: bool,
}

/// The pixels of a page, cut into tiles from top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagePixels {
    /// The size of the pixels returned, which the tiles add up to: the size
    /// asked for when the page was scaled down, else the picture's own
    /// (with `contain`, its own shape fitted into the box).
    pub width: u32,
    pub height: u32,
    /// As many as were asked for, each as tall as its share of `height`.
    pub tiles: Vec<TilePixels>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LibrarySourceStatus {
    pub configured: bool,
    pub path: String,
    pub exists: bool,
    pub is_dir: bool,
    pub readable: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SettingEntry {
    pub key: String,
    pub value_json: String,
}
