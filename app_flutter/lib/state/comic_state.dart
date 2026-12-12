import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../bridge_generated.dart' as bridge;
import 'api_state.dart';

final comicChaptersProvider =
    FutureProvider.family<List<bridge.RawChapter>, String>((ref, comicPath) {
      return ref.watch(comicRdApiProvider).listComicChaptersRaw(comicPath);
    });

/// What ComicInfo.xml says about a comic (null until it was read).
final comicInfoProvider = FutureProvider.family<bridge.ComicMeta?, String>((
  ref,
  comicPath,
) {
  return ref.watch(comicRdApiProvider).getComicInfo(comicSourcePath: comicPath);
});

final chapterBookmarksProvider = FutureProvider.family<List<String>, String>((
  ref,
  comicPath,
) {
  return ref
      .watch(comicRdApiProvider)
      .listBookmarks(comicSourcePath: comicPath);
});

final comicReadingHistoryProvider =
    FutureProvider.family<List<bridge.ReadingHistoryEntry>, String>((
      ref,
      comicPath,
    ) async {
      final history = await ref.watch(comicRdApiProvider).listReadingHistory();
      return history
          .where((entry) => entry.comicSourcePath == comicPath)
          .toList();
    });

/// The chapter reading resumes from, shared by the "Continue" button, the
/// highlighted row and the list's auto-scroll so they never disagree.
///
/// That is the chapter last read: the one opened last in this session, else
/// the one whose progress was written most recently, finished or not. Two
/// chapters written in the same second (scrolling out of one into the next
/// writes both) resolve to the later one. It deliberately never skips ahead
/// to "the next unread chapter", and half-read chapters older than the last
/// one play no part: either is what made Continue point somewhere other than
/// where reading actually stopped.
bridge.RawChapter? resumeChapter(
  List<bridge.RawChapter> chapters,
  String? lastOpenedPath,
) {
  if (chapters.isEmpty) {
    return null;
  }
  bridge.RawChapter? last;
  if (lastOpenedPath != null) {
    for (final chapter in chapters) {
      if (chapter.sourcePath == lastOpenedPath) {
        last = chapter;
        break;
      }
    }
  }
  if (last == null) {
    for (final chapter in chapters) {
      if (chapter.progressUpdatedAt <= 0) {
        continue;
      }
      if (last == null ||
          chapter.progressUpdatedAt > last.progressUpdatedAt ||
          (chapter.progressUpdatedAt == last.progressUpdatedAt &&
              chapter.chapterIndex > last.chapterIndex)) {
        last = chapter;
      }
    }
  }
  if (last == null) {
    return chapters.firstWhere(
      (chapter) => !chapter.isRead,
      orElse: () => chapters.first,
    );
  }
  return last;
}

class ComicStats {
  const ComicStats({
    required this.totalSize,
    required this.chapterCount,
    required this.readCount,
    required this.inProgressCount,
    required this.continueChapterTitle,
  });

  final int totalSize;
  final int chapterCount;
  final int readCount;
  final int inProgressCount;
  final String? continueChapterTitle;

  int get effectiveReadCount => readCount + inProgressCount;
}

final comicStatsProvider = Provider.family<ComicStats, String>((
  ref,
  comicPath,
) {
  final chapters = ref.watch(comicChaptersProvider(comicPath)).asData?.value;
  if (chapters == null) {
    return const ComicStats(
      totalSize: 0,
      chapterCount: 0,
      readCount: 0,
      inProgressCount: 0,
      continueChapterTitle: null,
    );
  }
  final totalSize = chapters.fold<int>(
    0,
    (sum, chapter) => sum + chapter.sizeBytes.toInt(),
  );
  final readCount = chapters.where((chapter) => chapter.isRead).length;
  final inProgressCount = chapters
      .where((chapter) => chapter.lastPage > 0 && !chapter.isRead)
      .length;

  final lastOpened = ref.watch(lastOpenedChapterProvider)[comicPath];
  final continueTitle = resumeChapter(chapters, lastOpened)?.title;
  return ComicStats(
    totalSize: totalSize,
    chapterCount: chapters.length,
    readCount: readCount,
    inProgressCount: inProgressCount,
    continueChapterTitle: continueTitle,
  );
});

final comicFavoritedProvider = FutureProvider.family<bool, String>(
  (ref, comicPath) =>
      ref.watch(comicRdApiProvider).isFavorited(comicSourcePath: comicPath),
);

List<bridge.RawChapter> filterAndSortChapters({
  required List<bridge.RawChapter> chapters,
  required List<String> chapterBookmarks,
  required ComicPreferences preferences,
}) {
  final bookmarkSet = chapterBookmarks.toSet();
  final query = preferences.query.trim().toLowerCase();
  var filtered = chapters.where((chapter) {
    final matchesQuery =
        query.isEmpty ||
        chapter.title.toLowerCase().contains(query) ||
        chapter.sourcePath.toLowerCase().contains(query);
    final matchesTab = switch (preferences.selectedTab) {
      ChapterTab.all => true,
      ChapterTab.bookmarks => bookmarkSet.contains(chapter.sourcePath),
    };
    return matchesQuery && matchesTab;
  }).toList();
  filtered.sort((a, b) {
    final order = switch (preferences.sortBy) {
      ChapterSortBy.name => a.title.toLowerCase().compareTo(
        b.title.toLowerCase(),
      ),
      ChapterSortBy.folderDate => a.dateModified.compareTo(b.dateModified),
      ChapterSortBy.chapterIndex => a.chapterIndex.compareTo(b.chapterIndex),
    };
    return preferences.sortDir == bridge.SortDir.asc ? order : -order;
  });
  return filtered;
}

final comicScrollKeyProvider = Provider.family<String, String>(
  (ref, comicPath) => 'comic:$comicPath',
);

final comicPreferencesProvider =
    NotifierProvider<ComicPreferencesNotifier, Map<String, ComicPreferences>>(
      ComicPreferencesNotifier.new,
    );

final lastOpenedChapterProvider =
    NotifierProvider<LastOpenedChapterNotifier, Map<String, String>>(
      LastOpenedChapterNotifier.new,
    );

enum ChapterSortBy { chapterIndex, name, folderDate }

enum ChapterTab { all, bookmarks }

class ComicPreferences {
  const ComicPreferences({
    this.query = '',
    this.sortBy = ChapterSortBy.chapterIndex,
    this.sortDir = bridge.SortDir.asc,
    this.selectedTab = ChapterTab.all,
  });

  final String query;
  final ChapterSortBy sortBy;
  final bridge.SortDir sortDir;
  final ChapterTab selectedTab;

  ComicPreferences copyWith({
    String? query,
    ChapterSortBy? sortBy,
    bridge.SortDir? sortDir,
    ChapterTab? selectedTab,
  }) => ComicPreferences(
    query: query ?? this.query,
    sortBy: sortBy ?? this.sortBy,
    sortDir: sortDir ?? this.sortDir,
    selectedTab: selectedTab ?? this.selectedTab,
  );
}

class ComicPreferencesNotifier extends Notifier<Map<String, ComicPreferences>> {
  static const _maxSize = 200;
  final _hydratedComics = <String>{};

  @override
  Map<String, ComicPreferences> build() => const {};

  ComicPreferences preferencesFor(String comicPath) =>
      state[comicPath] ?? const ComicPreferences();

  void hydrateFromSettings(String comicPath, Map<String, String> values) {
    if (!_hydratedComics.add(comicPath)) {
      return;
    }
    update(
      comicPath,
      preferencesFor(comicPath).copyWith(
        sortBy: _decodeChapterSortBy(values['chapter_sort_by']),
        sortDir: _decodeSortDir(values['chapter_sort_dir']),
      ),
    );
  }

  void update(String comicPath, ComicPreferences preferences) {
    final updated = {...state, comicPath: preferences};
    if (updated.length > _maxSize) {
      final keys = updated.keys.toList();
      for (var i = 0; i < keys.length - _maxSize; i++) {
        updated.remove(keys[i]);
        _hydratedComics.remove(keys[i]);
      }
    }
    state = updated;
  }

  void setQuery(String comicPath, String query) {
    update(comicPath, preferencesFor(comicPath).copyWith(query: query));
  }

  void setSort(String comicPath, ChapterSortBy sortBy, bridge.SortDir sortDir) {
    update(
      comicPath,
      preferencesFor(comicPath).copyWith(sortBy: sortBy, sortDir: sortDir),
    );
  }

  void setSelectedTab(String comicPath, ChapterTab selectedTab) {
    update(
      comicPath,
      preferencesFor(comicPath).copyWith(selectedTab: selectedTab),
    );
  }

  ChapterSortBy _decodeChapterSortBy(String? value) {
    return switch (value) {
      'name' => ChapterSortBy.name,
      'folder_date' => ChapterSortBy.folderDate,
      _ => ChapterSortBy.chapterIndex,
    };
  }

  bridge.SortDir _decodeSortDir(String? value) {
    return switch (value) {
      'asc' => bridge.SortDir.asc,
      'desc' => bridge.SortDir.desc,
      _ => bridge.SortDir.asc,
    };
  }
}

class LastOpenedChapterNotifier extends Notifier<Map<String, String>> {
  static const _maxSize = 200;

  @override
  Map<String, String> build() => const {};

  String? sourcePathFor(String comicPath) => state[comicPath];

  /// Drops the chapter remembered for [comicPath] (its progress was reset).
  void forget(String comicPath) {
    if (!state.containsKey(comicPath)) return;
    state = {...state}..remove(comicPath);
  }

  void remember(String comicPath, String chapterSourcePath) {
    final updated = {...state, comicPath: chapterSourcePath};
    if (updated.length > _maxSize) {
      final keys = updated.keys.toList();
      for (var i = 0; i < keys.length - _maxSize; i++) {
        updated.remove(keys[i]);
      }
    }
    state = updated;
  }
}
