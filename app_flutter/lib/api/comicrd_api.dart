import 'dart:typed_data';

import 'package:flutter_rust_bridge/flutter_rust_bridge.dart'
    as frb
    show Int64List;
import 'package:path_provider/path_provider.dart';

import '../bridge_generated.dart' as bridge;

class ComicRdApi {
  const ComicRdApi();

  Future<void> init({String? appDataDir}) async {
    await bridge.RustLib.init();
    final resolvedDir =
        appDataDir ?? (await getApplicationSupportDirectory()).path;
    await bridge.initApp(appDataDir: resolvedDir);
  }

  Future<void> shutdown() async {
    await bridge.shutdownApp();
    bridge.RustLib.dispose();
  }

  Future<bridge.LibrarySourceStatus> checkLibrarySource() =>
      bridge.checkLibrarySource();

  Future<int> addLibrary(String path) => bridge.addLibrary(path: path);

  Future<List<bridge.Library>> listLibraries() => bridge.listLibraries();

  Future<bool> startScanLibraries() => bridge.startScanLibraries();

  Future<void> cancelScanLibraries() => bridge.cancelScanLibraries();

  Future<bridge.LibraryScanStatus> getLibraryScanStatus() =>
      bridge.getLibraryScanStatus();

  Future<List<bridge.RawComic>> listLibraryComicsRaw({
    required bridge.SortBy sortBy,
    required bridge.SortDir sortDir,
  }) => bridge.listLibraryComicsRaw(sortBy: sortBy, sortDir: sortDir);

  Future<bridge.LibraryStorageStats> getLibraryStorageStats() =>
      bridge.getLibraryStorageStats();

  Future<Uint8List> getComicThumbnail(
    String sourcePath, {
    int maxWidth = 200,
    int maxHeight = 300,
  }) => bridge.getComicThumbnail(
    sourcePath: sourcePath,
    maxWidth: maxWidth,
    maxHeight: maxHeight,
  );

  Future<List<String>> listComicsWithProgress() =>
      bridge.listComicsWithProgress();

  Future<List<bridge.ReadingHistoryEntry>> listReadingHistory() =>
      bridge.listReadingHistory();

  Future<List<bridge.RawChapter>> listComicChaptersRaw(
    String comicSourcePath,
  ) => bridge.listComicChaptersRaw(comicSourcePath: comicSourcePath);

  Future<void> purgeCaches() => bridge.purgeCaches();

  Future<int> databaseSizeBytes() => bridge.databaseSizeBytes();

  Future<bridge.OptimizeDatabaseResult> optimizeDatabase() =>
      bridge.optimizeDatabase();

  Future<int> openChapterForReading(bridge.OpenChapterPayload payload) =>
      bridge.openChapterForReading(payload: payload);

  Future<bridge.ChapterContext?> getChapterContext(int chapterId) =>
      bridge.getChapterContext(chapterId: chapterId);

  Future<List<bridge.PageInfo>> getChapterPages(int chapterId) =>
      bridge.getChapterPages(chapterId: chapterId);

  Future<bridge.RenderedPage> renderPageTile(
    bridge.RenderPageTilePayload payload,
  ) => bridge.renderPageTile(payload: payload);

  Future<void> prefetchTiles(bridge.PrefetchTilesPayload payload) =>
      bridge.prefetchTiles(payload: payload);

  /// Which chapters the reader has open; Rust drops queued tile work for any
  /// other chapter. Synchronous so it lands ahead of the queue it cuts short.
  void setReaderChapters(List<int> chapterIds) =>
      bridge.setReaderChapters(chapterIds: frb.Int64List.fromList(chapterIds));

  Future<void> evictChapterPages({
    required int chapterId,
    required List<int> keepPages,
  }) => bridge.evictChapterPages(chapterId: chapterId, keepPages: keepPages);

  Future<void> saveProgress(bridge.SaveProgressPayload payload) =>
      bridge.saveProgress(payload: payload);

  Future<bridge.ReadingProgress?> getProgress(int chapterId) =>
      bridge.getProgress(chapterId: chapterId);

  Future<List<bridge.PageBookmark>> listPageBookmarks({
    required int chapterId,
  }) => bridge.listPageBookmarks(chapterId: chapterId);

  Future<int> addPageBookmark(bridge.SavePageBookmarkPayload payload) =>
      bridge.addPageBookmark(payload: payload);

  Future<void> removePageBookmark({required int bookmarkId}) =>
      bridge.removePageBookmark(bookmarkId: bookmarkId);

  /// Marks chapters read or unread from the chapter list; "Continue" and the
  /// history keep following what was read in the reader.
  Future<void> setChaptersRead({
    required String comicSourcePath,
    required List<String> chapterSourcePaths,
    required bool read,
  }) => bridge.setChaptersRead(
    comicSourcePath: comicSourcePath,
    chapterSourcePaths: chapterSourcePaths,
    read: read,
  );

  /// Reads ComicInfo.xml where it changed; true when what the comic page or
  /// the chapter list shows changed.
  Future<bool> refreshComicInfo({required String comicSourcePath}) =>
      bridge.refreshComicInfo(comicSourcePath: comicSourcePath);

  Future<bridge.ComicMeta?> getComicInfo({required String comicSourcePath}) =>
      bridge.getComicInfo(comicSourcePath: comicSourcePath);

  /// Changes under the library folder on disk, for the rest of the session.
  Stream<bridge.LibraryChange> watchLibraryChanges() =>
      bridge.watchLibraryChanges();

  /// Forgets every chapter's reading progress of a comic.
  Future<void> resetComicProgress({required String comicSourcePath}) =>
      bridge.resetComicProgress(comicSourcePath: comicSourcePath);

  Future<List<bridge.Favorite>> listFavorites() => bridge.listFavorites();

  Future<int> addFavorite({required String comicSourcePath}) =>
      bridge.addFavorite(comicSourcePath: comicSourcePath);

  Future<void> removeFavorite({required String comicSourcePath}) =>
      bridge.removeFavorite(comicSourcePath: comicSourcePath);

  Future<bool> isFavorited({required String comicSourcePath}) =>
      bridge.isFavorited(comicSourcePath: comicSourcePath);

  Future<int> addBookmark({
    required String chapterSourcePath,
    required String comicSourcePath,
  }) => bridge.addBookmark(
    chapterSourcePath: chapterSourcePath,
    comicSourcePath: comicSourcePath,
  );

  Future<void> removeBookmark({required String chapterSourcePath}) =>
      bridge.removeBookmark(chapterSourcePath: chapterSourcePath);

  Future<List<String>> listBookmarks({required String comicSourcePath}) =>
      bridge.listBookmarks(comicSourcePath: comicSourcePath);

  Future<List<bridge.SettingEntry>> listSettings() => bridge.listSettings();

  Future<String?> getSetting(String key) => bridge.getSetting(key: key);

  Future<void> setSetting(String key, String valueJson) =>
      bridge.setSetting(key: key, valueJson: valueJson);

  Future<void> exportDatabaseBackup(String outputPath) =>
      bridge.exportDatabaseBackup(outputPath: outputPath);

  Future<void> importDatabaseBackup(String inputPath) =>
      bridge.importDatabaseBackup(inputPath: inputPath);

  Future<void> openContainingFolder(String path) =>
      bridge.openContainingFolder(path: path);
}
