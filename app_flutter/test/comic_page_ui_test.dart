import 'package:comicrd_flutter/bridge_generated.dart' as bridge;
import 'package:comicrd_flutter/pages/comic_page.dart';
import 'package:comicrd_flutter/utils/forui_theme.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import 'support/fake_api.dart';
import 'support/router_host.dart';

Future<void> _pump(WidgetTester tester, FakeComicRdApi api) {
  return pumpRoutedPage(
    tester,
    api: api,
    page: const ComicPage(comicPath: fakeFeaturedPath),
  );
}

void main() {
  testWidgets('header summarises chapters, size, progress and last read', (
    tester,
  ) async {
    await _pump(tester, FakeComicRdApi());

    expect(find.text('Penjaga Senja'), findsOneWidget);
    expect(find.text('5 chapters'), findsOneWidget);
    expect(find.text('60%'), findsOneWidget);
    expect(find.text('3 of 5 chapters finished'), findsOneWidget);
    expect(find.textContaining('Chapter 27 ·'), findsOneWidget);
    expect(find.text('Remove Favorite'), findsOneWidget);
  });

  testWidgets('the in-progress chapter row resumes reading', (tester) async {
    final api = FakeComicRdApi();
    await _pump(tester, api);

    expect(find.text('Page 8 of 20'), findsOneWidget);
    expect(find.text('Finished'), findsNWidgets(2));

    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();

    expect(api.openedChapters, hasLength(1));
    expect(
      api.openedChapters.single.chapterSourcePath,
      '$fakeFeaturedPath/Chapter 3',
    );
    expect(find.text('reader:7'), findsOneWidget);
  });

  // Pages deleted since the last scan leave a stale page count behind, so the
  // warm-up asks for pages that are gone.
  testWidgets('a chapter still opens when warming its pages fails', (
    tester,
  ) async {
    final api = FakeComicRdApi()..prefetchError = 'page index out of range';
    await _pump(tester, api);

    await tester.tap(find.text('Continue'));
    await tester.pumpAndSettle();

    expect(find.text('reader:7'), findsOneWidget);
  });

  testWidgets(
    'continues from the chapter last read, not an old half-read one',
    (tester) async {
      // Chapter 1 was abandoned on page 5 long ago. Reading since then ran
      // through 2-4 and into 5, which is only on page 0: the row and the button
      // must both point at 5.
      final api = FakeComicRdApi(
        chapters: {
          fakeFeaturedPath: [
            fakeChapter(
              fakeFeaturedPath,
              1,
              lastPage: 5,
              progressUpdatedAt: 100,
            ),
            fakeChapter(
              fakeFeaturedPath,
              2,
              isRead: true,
              progressUpdatedAt: 200,
            ),
            fakeChapter(
              fakeFeaturedPath,
              3,
              isRead: true,
              progressUpdatedAt: 250,
            ),
            fakeChapter(
              fakeFeaturedPath,
              4,
              isRead: true,
              progressUpdatedAt: 300,
            ),
            fakeChapter(fakeFeaturedPath, 5, progressUpdatedAt: 300),
          ],
        },
      );
      // Tall enough that chapter 5's row is built (the list is virtualised).
      await pumpRoutedPage(
        tester,
        api: api,
        page: const ComicPage(comicPath: fakeFeaturedPath),
        size: const Size(1280, 1500),
      );

      expect(find.text('Continue Chapter 5'), findsOneWidget);
      // The highlighted row's own button, not the one under the cover.
      await tester.tap(find.text('Continue'));
      await tester.pumpAndSettle();

      expect(
        api.openedChapters.single.chapterSourcePath,
        '$fakeFeaturedPath/Chapter 5',
      );
    },
  );

  testWidgets('keeps pointing at the chapter last read even when finished', (
    tester,
  ) async {
    final api = FakeComicRdApi(
      chapters: {
        fakeFeaturedPath: [
          fakeChapter(
            fakeFeaturedPath,
            1,
            isRead: true,
            progressUpdatedAt: 100,
          ),
          fakeChapter(
            fakeFeaturedPath,
            2,
            isRead: true,
            progressUpdatedAt: 200,
          ),
          fakeChapter(
            fakeFeaturedPath,
            3,
            isRead: true,
            progressUpdatedAt: 300,
          ),
          fakeChapter(fakeFeaturedPath, 4),
          fakeChapter(fakeFeaturedPath, 5),
        ],
      },
    );
    await _pump(tester, api);

    // Chapter 3 is the last one read; 4 is merely the next unread.
    expect(find.text('Continue Chapter 3'), findsOneWidget);
    expect(find.text('Continue Chapter 4'), findsNothing);
    await tester.tap(find.text('Continue Chapter 3'));
    await tester.pumpAndSettle();

    expect(
      api.openedChapters.single.chapterSourcePath,
      '$fakeFeaturedPath/Chapter 3',
    );
  });

  testWidgets('"Start from Beginning" opens the first chapter', (tester) async {
    final api = FakeComicRdApi();
    await _pump(tester, api);

    await tester.tap(find.text('Start from Beginning'));
    await tester.pumpAndSettle();

    expect(
      api.openedChapters.single.chapterSourcePath,
      '$fakeFeaturedPath/Chapter 1',
    );
    expect(find.text('reader:7'), findsOneWidget);
  });

  testWidgets('bookmark tab filters to bookmarked chapters', (tester) async {
    await _pump(tester, FakeComicRdApi());

    await tester.tap(find.text('Bookmarks'));
    await tester.pumpAndSettle();

    expect(find.text('Chapter 3'), findsOneWidget);
    expect(find.text('Chapter 1'), findsNothing);
  });

  testWidgets('bookmark button adds a chapter bookmark', (tester) async {
    final api = FakeComicRdApi();
    await _pump(tester, api);

    await tester.tap(find.byIcon(AppIcons.bookmark).first);
    await tester.pumpAndSettle();

    expect(api.addBookmarkCalls, ['$fakeFeaturedPath/Chapter 1']);
  });

  testWidgets('sort field and direction persist the chapter order', (
    tester,
  ) async {
    final api = FakeComicRdApi();
    await _pump(tester, api);

    await tester.tap(find.byIcon(AppIcons.sort));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Name'));
    await tester.pumpAndSettle();
    expect(api.savedSettings['chapter_sort_by'], '"name"');
    expect(api.savedSettings['chapter_sort_dir'], '"asc"');

    await tester.tap(find.byIcon(AppIcons.arrowUp));
    await tester.pumpAndSettle();
    expect(api.savedSettings['chapter_sort_by'], '"name"');
    expect(api.savedSettings['chapter_sort_dir'], '"desc"');
    // The buttons resized with their new state; let the overlay timers fire
    // before the tree is torn down.
    await tester.pump(const Duration(seconds: 1));
  });

  testWidgets('chapter toolbar shares the heading row and omits the prefix', (
    tester,
  ) async {
    // The test font makes every label far wider than in the app, so the
    // window must be wide for the toolbar to fit beside the heading.
    await pumpRoutedPage(
      tester,
      api: FakeComicRdApi(),
      page: const ComicPage(comicPath: fakeFeaturedPath),
      size: const Size(2200, 900),
    );

    // The sort button reads "Chapter" too; the heading comes first.
    final heading = tester.getCenter(find.text('Chapter').first);
    final filter = tester.getCenter(find.byType(TextField));
    expect((heading.dy - filter.dy).abs(), lessThan(1));
    expect(find.textContaining('Sort'), findsNothing);
    // Refresh sits with the chapter controls, on the same row.
    final refresh = tester.getCenter(find.byIcon(AppIcons.refresh));
    expect((refresh.dy - filter.dy).abs(), lessThan(1));
    await tester.pumpAndSettle(const Duration(milliseconds: 200));
  });

  List<bridge.RawChapter> chaptersUpTo(int last) => [
    for (var index = 1; index <= last; index++)
      fakeChapter(fakeFeaturedPath, index),
  ];

  testWidgets('the chapter list refresh button reads the folder again', (
    tester,
  ) async {
    final api = FakeComicRdApi(chapters: {fakeFeaturedPath: chaptersUpTo(2)});
    await _pump(tester, api);
    expect(find.text('Chapter 3'), findsNothing);

    // A chapter downloaded while the page is open.
    api.chapters[fakeFeaturedPath] = chaptersUpTo(3);
    await tester.tap(find.byIcon(AppIcons.refresh));
    await tester.pumpAndSettle();

    expect(api.purgeCalls, 1);
    expect(find.text('Chapter 3'), findsOneWidget);
    await tester.pumpAndSettle(const Duration(milliseconds: 200));
  });

  testWidgets('coming back to the comic lists chapters added meanwhile', (
    tester,
  ) async {
    final api = FakeComicRdApi(chapters: {fakeFeaturedPath: chaptersUpTo(2)});
    await _pump(tester, api);
    expect(find.text('Chapter 3'), findsNothing);

    // Back to another screen, a chapter lands in the folder, then the comic
    // is opened again: its list must not be the one cached on the first
    // visit.
    final router = GoRouter.of(tester.element(find.byType(ComicPage)));
    router.go('/settings');
    await tester.pumpAndSettle();
    api.chapters[fakeFeaturedPath] = chaptersUpTo(3);
    router.go('/');
    await tester.pumpAndSettle();

    expect(find.text('Chapter 3'), findsOneWidget);
  });

  testWidgets('more menu copies the path and the chip copies it too', (
    tester,
  ) async {
    final copied = mockClipboard(tester);
    await _pump(tester, FakeComicRdApi());

    // The comic's menu comes first; every chapter row has its own ⋯ too.
    await tester.tap(find.byIcon(AppIcons.more).first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Copy Path'));
    await tester.pumpAndSettle();

    await tester.tap(find.byIcon(AppIcons.copyPath).last);
    await tester.pumpAndSettle();

    expect(copied, [fakeFeaturedPath, fakeFeaturedPath]);
  });
}
