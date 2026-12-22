use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use comicrd_core as core;

use crate::frb_generated::StreamSink;

static CORE: RwLock<Option<Arc<core::ComicRdCore>>> = RwLock::new(None);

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawComic {
    pub title: String,
    pub source_path: String,
    pub source_type: String,
    pub date_modified: i64,
    pub chapter_count: i64,
    pub read_chapter_count: i64,
    pub in_progress_chapter_count: i64,
    pub size_bytes: i64,
    /// From ComicInfo.xml (empty until the comic was scanned or opened).
    pub genres: Vec<String>,
}

/// What ComicInfo.xml says about a comic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComicMeta {
    pub series: Option<String>,
    pub summary: Option<String>,
    pub genres: Vec<String>,
    pub writer: Option<String>,
    pub artist: Option<String>,
    pub publisher: Option<String>,
    pub year: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Library {
    pub id: i64,
    pub path: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanSummary {
    pub comics: u32,
    pub chapters: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanProgress {
    pub processed: u32,
    pub total: u32,
    pub current_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryScanStatus {
    pub running: bool,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub last_summary: Option<ScanSummary>,
    pub progress: Option<ScanProgress>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageInfo {
    pub index: u32,
    pub name: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub tile_heights: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingProgress {
    pub chapter_id: i64,
    pub last_page: i64,
    pub total_pages: i64,
    pub is_read: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageBookmark {
    pub id: i64,
    pub chapter_id: i64,
    pub page: i64,
    pub created_at: i64,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Favorite {
    pub id: i64,
    pub comic_source_path: String,
    pub comic_title: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenChapterPayload {
    pub comic_source_path: String,
    pub chapter_source_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveProgressPayload {
    pub chapter_id: i64,
    pub last_page: i64,
    pub total_pages: i64,
    pub is_read: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavePageBookmarkPayload {
    pub chapter_id: i64,
    pub page: i64,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageTile {
    pub page_index: u32,
    pub tile_index: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefetchTilesPayload {
    pub chapter_id: i64,
    pub tiles: Vec<PageTile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderPageTilePayload {
    pub chapter_id: i64,
    pub page_index: u32,
    pub tile_index: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedPage {
    pub bytes: Vec<u8>,
    pub mime: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibrarySourceStatus {
    pub configured: bool,
    pub path: String,
    pub exists: bool,
    pub is_dir: bool,
    pub readable: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LibraryStorageStats {
    pub total_size_bytes: i64,
    pub comic_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingEntry {
    pub key: String,
    pub value_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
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

impl From<SortBy> for core::SortBy {
    fn from(value: SortBy) -> Self {
        match value {
            SortBy::Name => Self::Name,
            SortBy::FolderDate => Self::FolderDate,
        }
    }
}

impl From<SortDir> for core::SortDir {
    fn from(value: SortDir) -> Self {
        match value {
            SortDir::Asc => Self::Asc,
            SortDir::Desc => Self::Desc,
        }
    }
}

impl From<core::RawComic> for RawComic {
    fn from(value: core::RawComic) -> Self {
        Self {
            title: value.title,
            source_path: value.source_path,
            source_type: value.source_type,
            date_modified: value.date_modified,
            chapter_count: value.chapter_count,
            read_chapter_count: value.read_chapter_count,
            in_progress_chapter_count: value.in_progress_chapter_count,
            size_bytes: value.size_bytes,
            genres: value.genres,
        }
    }
}

impl From<core::ComicMeta> for ComicMeta {
    fn from(value: core::ComicMeta) -> Self {
        Self {
            series: value.series,
            summary: value.summary,
            genres: value.genres,
            writer: value.writer,
            artist: value.artist,
            publisher: value.publisher,
            year: value.year,
        }
    }
}

impl From<core::Library> for Library {
    fn from(value: core::Library) -> Self {
        Self {
            id: value.id,
            path: value.path,
            created_at: value.created_at,
            updated_at: value.updated_at,
        }
    }
}

impl From<core::OptimizeDatabaseResult> for OptimizeDatabaseResult {
    fn from(value: core::OptimizeDatabaseResult) -> Self {
        Self {
            database_size_before: value.database_size_before,
            database_size_after: value.database_size_after,
            removed_comics: value.removed_comics,
            removed_chapters: value.removed_chapters,
            removed_reading_progress: value.removed_reading_progress,
            removed_page_bookmarks: value.removed_page_bookmarks,
            removed_chapter_bookmarks: value.removed_chapter_bookmarks,
            removed_favorites: value.removed_favorites,
            removed_thumbnails: value.removed_thumbnails,
            removed_thumbnail_bytes: value.removed_thumbnail_bytes,
            skipped_library_count: value.skipped_library_count,
        }
    }
}

impl From<core::ScanSummary> for ScanSummary {
    fn from(value: core::ScanSummary) -> Self {
        Self {
            comics: value.comics as u32,
            chapters: value.chapters as u32,
        }
    }
}

impl From<core::ScanProgress> for ScanProgress {
    fn from(value: core::ScanProgress) -> Self {
        Self {
            processed: value.processed as u32,
            total: value.total as u32,
            current_path: value.current_path,
        }
    }
}

impl From<core::LibraryScanStatus> for LibraryScanStatus {
    fn from(value: core::LibraryScanStatus) -> Self {
        Self {
            running: value.running,
            started_at: value.started_at,
            finished_at: value.finished_at,
            last_summary: value.last_summary.map(Into::into),
            progress: value.progress.map(Into::into),
            error: value.error,
        }
    }
}

impl From<core::RawChapter> for RawChapter {
    fn from(value: core::RawChapter) -> Self {
        Self {
            title: value.title,
            chapter_index: value.chapter_index,
            source_path: value.source_path,
            source_type: value.source_type,
            date_modified: value.date_modified,
            page_count: value.page_count,
            is_read: value.is_read,
            last_page: value.last_page,
            total_pages: value.total_pages,
            size_bytes: value.size_bytes,
            progress_updated_at: value.progress_updated_at,
        }
    }
}

impl From<core::PageInfo> for PageInfo {
    fn from(value: core::PageInfo) -> Self {
        Self {
            index: value.index as u32,
            name: value.name,
            width: value.width,
            height: value.height,
            tile_heights: value.tile_heights,
        }
    }
}

impl From<core::ChapterContext> for ChapterContext {
    fn from(value: core::ChapterContext) -> Self {
        Self {
            chapter_id: value.chapter_id,
            comic_id: value.comic_id,
            comic_source_path: value.comic_source_path,
            chapter_source_path: value.chapter_source_path,
            comic_title: value.comic_title,
            title: value.title,
            chapter_index: value.chapter_index,
            chapter_position: value.chapter_position,
            chapter_total: value.chapter_total,
            prev_chapter_id: value.prev_chapter_id,
            prev_chapter_title: value.prev_chapter_title,
            next_chapter_id: value.next_chapter_id,
            next_chapter_title: value.next_chapter_title,
        }
    }
}

impl From<core::ReadingProgress> for ReadingProgress {
    fn from(value: core::ReadingProgress) -> Self {
        Self {
            chapter_id: value.chapter_id,
            last_page: value.last_page,
            total_pages: value.total_pages,
            is_read: value.is_read,
        }
    }
}

impl From<core::PageBookmark> for PageBookmark {
    fn from(value: core::PageBookmark) -> Self {
        Self {
            id: value.id,
            chapter_id: value.chapter_id,
            page: value.page,
            created_at: value.created_at,
            note: value.note,
        }
    }
}

impl From<core::Favorite> for Favorite {
    fn from(value: core::Favorite) -> Self {
        Self {
            id: value.id,
            comic_source_path: value.comic_source_path,
            comic_title: value.comic_title,
            created_at: value.created_at,
        }
    }
}

impl From<core::ReadingHistoryEntry> for ReadingHistoryEntry {
    fn from(value: core::ReadingHistoryEntry) -> Self {
        Self {
            comic_source_path: value.comic_source_path,
            comic_title: value.comic_title,
            chapter_title: value.chapter_title,
            chapter_source_path: value.chapter_source_path,
            chapter_id: value.chapter_id,
            last_page: value.last_page,
            total_pages: value.total_pages,
            is_read: value.is_read,
            updated_at: value.updated_at,
        }
    }
}

impl From<OpenChapterPayload> for core::OpenChapterPayload {
    fn from(value: OpenChapterPayload) -> Self {
        Self {
            comic_source_path: value.comic_source_path,
            chapter_source_path: value.chapter_source_path,
        }
    }
}

impl From<SaveProgressPayload> for core::SaveProgressPayload {
    fn from(value: SaveProgressPayload) -> Self {
        Self {
            chapter_id: value.chapter_id,
            last_page: value.last_page,
            total_pages: value.total_pages,
            is_read: value.is_read,
        }
    }
}

impl From<SavePageBookmarkPayload> for core::SavePageBookmarkPayload {
    fn from(value: SavePageBookmarkPayload) -> Self {
        Self {
            chapter_id: value.chapter_id,
            page: value.page,
            note: value.note,
        }
    }
}

impl From<PageTile> for core::PageTile {
    fn from(value: PageTile) -> Self {
        Self {
            page_index: value.page_index as usize,
            tile_index: value.tile_index as usize,
        }
    }
}

impl From<PrefetchTilesPayload> for core::PrefetchTilesPayload {
    fn from(value: PrefetchTilesPayload) -> Self {
        Self {
            chapter_id: value.chapter_id,
            tiles: value.tiles.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<RenderPageTilePayload> for core::RenderPageTilePayload {
    fn from(value: RenderPageTilePayload) -> Self {
        Self {
            chapter_id: value.chapter_id,
            page_index: value.page_index as usize,
            tile_index: value.tile_index as usize,
        }
    }
}

impl From<core::RenderedPage> for RenderedPage {
    fn from(value: core::RenderedPage) -> Self {
        Self {
            bytes: (*value.bytes).clone(),
            mime: value.mime,
            width: value.width,
            height: value.height,
        }
    }
}

impl From<core::LibrarySourceStatus> for LibrarySourceStatus {
    fn from(value: core::LibrarySourceStatus) -> Self {
        Self {
            configured: value.configured,
            path: value.path,
            exists: value.exists,
            is_dir: value.is_dir,
            readable: value.readable,
            error: value.error,
        }
    }
}

impl From<core::LibraryStorageStats> for LibraryStorageStats {
    fn from(value: core::LibraryStorageStats) -> Self {
        Self {
            total_size_bytes: value.total_size_bytes,
            comic_count: value.comic_count,
        }
    }
}

impl From<core::SettingEntry> for SettingEntry {
    fn from(value: core::SettingEntry) -> Self {
        Self {
            key: value.key,
            value_json: value.value_json,
        }
    }
}

fn core() -> Result<Arc<core::ComicRdCore>, String> {
    CORE.read()
        .map_err(|_| "core lock poisoned".to_string())?
        .clone()
        .ok_or_else(|| "ComicRD core has not been initialized".to_string())
}

pub fn init_app(app_data_dir: String) -> Result<(), String> {
    crate::malloc::return_large_buffers_to_system();
    let core = core::ComicRdCore::open(PathBuf::from(app_data_dir))?;
    *CORE.write().map_err(|_| "core lock poisoned".to_string())? = Some(Arc::new(core));
    Ok(())
}

pub fn shutdown_app() -> Result<(), String> {
    let core_arc = {
        CORE.read()
            .map_err(|_| "core lock poisoned".to_string())?
            .clone()
    };
    if let Some(core) = core_arc {
        core.shutdown();
    }
    *CORE.write().map_err(|_| "core lock poisoned".to_string())? = None;
    Ok(())
}

pub fn check_library_source() -> Result<LibrarySourceStatus, String> {
    core()?.check_library_source().map(Into::into)
}

pub fn add_library(path: String) -> Result<i64, String> {
    core()?.add_library(&path)
}

pub fn list_libraries() -> Result<Vec<Library>, String> {
    Ok(core()?
        .list_libraries()?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub fn start_scan_libraries() -> Result<bool, String> {
    core()?.start_scan_libraries()
}

pub fn cancel_scan_libraries() -> Result<(), String> {
    core()?.cancel_scan_libraries()
}

pub fn get_library_scan_status() -> Result<LibraryScanStatus, String> {
    Ok(core()?.get_library_scan_status().into())
}

pub fn list_library_comics_raw(
    sort_by: SortBy,
    sort_dir: SortDir,
) -> Result<Vec<RawComic>, String> {
    Ok(core()?
        .list_library_comics_raw(sort_by.into(), sort_dir.into())?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub fn get_comic_thumbnail(
    source_path: String,
    max_width: u32,
    max_height: u32,
) -> Result<Vec<u8>, String> {
    let bytes = core()?.get_comic_thumbnail(&source_path, max_width, max_height)?;
    Ok((*bytes).clone())
}

pub fn get_library_storage_stats() -> Result<LibraryStorageStats, String> {
    Ok(core()?.get_library_storage_stats()?.into())
}

pub fn list_comics_with_progress() -> Result<Vec<String>, String> {
    core()?.list_comics_with_progress()
}

pub fn list_reading_history() -> Result<Vec<ReadingHistoryEntry>, String> {
    Ok(core()?
        .list_reading_history()?
        .into_iter()
        .map(Into::into)
        .collect())
}

/// Reads the ComicInfo.xml of a comic and its chapters where it changed;
/// true when titles, the summary or the genres changed (list them again).
pub fn refresh_comic_info(comic_source_path: String) -> Result<bool, String> {
    core()?.refresh_comic_info(&comic_source_path)
}

/// What ComicInfo.xml says about a comic, once it was read.
pub fn get_comic_info(comic_source_path: String) -> Result<Option<ComicMeta>, String> {
    Ok(core()?.get_comic_info(&comic_source_path)?.map(Into::into))
}

pub fn list_comic_chapters_raw(comic_source_path: String) -> Result<Vec<RawChapter>, String> {
    Ok(core()?
        .list_comic_chapters_raw(&comic_source_path)?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub fn purge_caches() -> Result<(), String> {
    core()?.purge_caches();
    Ok(())
}

pub fn database_size_bytes() -> Result<i64, String> {
    Ok(core()?.database_size_bytes())
}

pub fn optimize_database() -> Result<OptimizeDatabaseResult, String> {
    Ok(core()?.optimize_database()?.into())
}

pub fn open_chapter_for_reading(payload: OpenChapterPayload) -> Result<i64, String> {
    core()?.open_chapter_for_reading(payload.into())
}

pub fn get_chapter_context(chapter_id: i64) -> Result<Option<ChapterContext>, String> {
    Ok(core()?.get_chapter_context(chapter_id)?.map(Into::into))
}

pub fn get_chapter_pages(chapter_id: i64) -> Result<Vec<PageInfo>, String> {
    Ok(core()?
        .get_chapter_pages(chapter_id)?
        .into_iter()
        .map(Into::into)
        .collect())
}

/// Which chapters the reader has open; tile work for any other chapter is
/// dropped. Synchronous on purpose: it has to take effect ahead of the queue of
/// renders it is meant to cut short, which an async call would wait behind.
#[flutter_rust_bridge::frb(sync)]
pub fn set_reader_chapters(chapter_ids: Vec<i64>) -> Result<(), String> {
    core()?.set_reader_chapters(chapter_ids);
    Ok(())
}

pub fn render_page_tile(payload: RenderPageTilePayload) -> Result<RenderedPage, String> {
    core()?.render_page_tile(payload.into()).map(Into::into)
}

pub fn prefetch_tiles(payload: PrefetchTilesPayload) -> Result<(), String> {
    core()?.prefetch_tiles(payload.into())
}

pub fn evict_chapter_pages(chapter_id: i64, keep_pages: Vec<u32>) -> Result<(), String> {
    let keep: Vec<usize> = keep_pages.into_iter().map(|p| p as usize).collect();
    core()?.evict_chapter_pages(chapter_id, keep);
    Ok(())
}

pub fn save_progress(payload: SaveProgressPayload) -> Result<(), String> {
    core()?.save_progress(payload.into())
}

pub fn get_progress(chapter_id: i64) -> Result<Option<ReadingProgress>, String> {
    Ok(core()?.get_progress(chapter_id)?.map(Into::into))
}

pub fn list_page_bookmarks(chapter_id: i64) -> Result<Vec<PageBookmark>, String> {
    Ok(core()?
        .list_page_bookmarks(chapter_id)?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub fn add_page_bookmark(payload: SavePageBookmarkPayload) -> Result<i64, String> {
    core()?.add_page_bookmark(payload.into())
}

pub fn remove_page_bookmark(bookmark_id: i64) -> Result<(), String> {
    core()?.remove_page_bookmark(bookmark_id)
}

/// Marks chapters of a comic read or unread from the chapter list; "Continue"
/// and the history keep following what was read in the reader.
pub fn set_chapters_read(
    comic_source_path: String,
    chapter_source_paths: Vec<String>,
    read: bool,
) -> Result<(), String> {
    core()?.set_chapters_read(&comic_source_path, &chapter_source_paths, read)
}

/// Forgets every chapter's reading progress of a comic.
pub fn reset_comic_progress(comic_source_path: String) -> Result<(), String> {
    core()?.reset_comic_progress(&comic_source_path)
}

/// What changed under the library folder on disk.
pub struct LibraryChange {
    /// Comics appeared, vanished or were renamed: list the library again.
    pub listing_changed: bool,
    /// Comics whose chapters (or pages) changed, as listing paths.
    pub comic_paths: Vec<String>,
}

/// Streams changes under the library folder for the rest of the session; the
/// watch follows the folder when the library setting changes. Folders that
/// send no change events (network shares) simply stay quiet.
pub fn watch_library_changes(sink: StreamSink<LibraryChange>) -> Result<(), String> {
    core()?.watch_library(Arc::new(move |change: core::LibraryChange| {
        let _ = sink.add(LibraryChange {
            listing_changed: change.listing_changed,
            comic_paths: change.comic_paths,
        });
    }))
}

pub fn list_favorites() -> Result<Vec<Favorite>, String> {
    Ok(core()?
        .list_favorites()?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub fn add_favorite(comic_source_path: String) -> Result<i64, String> {
    core()?.add_favorite(&comic_source_path)
}

pub fn remove_favorite(comic_source_path: String) -> Result<(), String> {
    core()?.remove_favorite(&comic_source_path)
}

pub fn is_favorited(comic_source_path: String) -> Result<bool, String> {
    core()?.is_favorited(&comic_source_path)
}

pub fn add_bookmark(
    chapter_source_path: String,
    comic_source_path: String,
) -> Result<i64, String> {
    core()?.add_bookmark(&chapter_source_path, &comic_source_path)
}

pub fn remove_bookmark(chapter_source_path: String) -> Result<(), String> {
    core()?.remove_bookmark(&chapter_source_path)
}

pub fn list_bookmarks(comic_source_path: String) -> Result<Vec<String>, String> {
    core()?.list_bookmarks(&comic_source_path)
}

pub fn list_settings() -> Result<Vec<SettingEntry>, String> {
    Ok(core()?
        .list_settings()?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub fn get_setting(key: String) -> Result<Option<String>, String> {
    core()?.get_setting(&key)
}

pub fn set_setting(key: String, value_json: String) -> Result<(), String> {
    core()?.set_setting(&key, &value_json)
}

pub fn export_database_backup(output_path: String) -> Result<(), String> {
    core()?.export_database_backup(PathBuf::from(output_path))
}

pub fn import_database_backup(input_path: String) -> Result<(), String> {
    core()?.import_database_backup(PathBuf::from(input_path))
}

pub fn open_containing_folder(path: String) -> Result<(), String> {
    let path = PathBuf::from(path);
    let target = if path.is_dir() {
        path.as_path()
    } else {
        path.parent().unwrap_or(path.as_path())
    };
    open_path(target)
}

#[cfg(target_os = "windows")]
fn open_path(path: &std::path::Path) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(path)
        .spawn()
        .map_err(|e| format!("failed opening folder: {e}"))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn open_path(path: &std::path::Path) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(path)
        .spawn()
        .map_err(|e| format!("failed opening folder: {e}"))?;
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_path(path: &std::path::Path) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map_err(|e| format!("failed opening folder: {e}"))?;
    Ok(())
}
