import 'package:comicrd_flutter/bridge_generated.dart' as bridge;
import 'package:comicrd_flutter/pages/comic_page.dart';
import 'package:comicrd_flutter/pages/library_page.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'support/fake_api.dart';
import 'support/router_host.dart';

const _longSummary =
    'A lighthouse keeper writes letters to a town that stopped answering. '
    'Each chapter opens one of them: the storm, the ferry, the night the '
    'light went out, and the door that was never opened. A long, quiet '
    'story about waiting, and about what the sea keeps. Every letter is '
    'answered at last, by someone who was never meant to read them, in a '
    'town that forgot it ever had a lighthouse at all.';

bridge.ComicMeta _meta({String summary = _longSummary}) => bridge.ComicMeta(
  series: 'Penjaga Senja',
  summary: summary,
  genres: const ['Drama', 'Mystery'],
  writer: 'A. Writer',
  artist: 'P. Artist',
  publisher: 'Night Press',
  year: 2024,
);

void main() {
  testWidgets('the comic page shows what ComicInfo.xml says', (tester) async {
    final api = FakeComicRdApi()..comicMeta[fakeFeaturedPath] = _meta();
    await pumpRoutedPage(
      tester,
      api: api,
      page: const ComicPage(comicPath: fakeFeaturedPath),
      size: const Size(1280, 1100),
    );

    expect(find.text('Drama'), findsOneWidget);
    expect(find.text('Mystery'), findsOneWidget);
    expect(
      find.text('Writer: A. Writer · Art: P. Artist · Night Press · 2024'),
      findsOneWidget,
    );
    // Long summaries fold to four lines with a toggle.
    expect(find.text('Show More'), findsOneWidget);
    await tester.tap(find.text('Show More'));
    await tester.pumpAndSettle();
    expect(find.text('Show Less'), findsOneWidget);
    // Read again on every visit.
    expect(api.refreshInfoCalls, [fakeFeaturedPath]);
  });

  testWidgets('a comic without ComicInfo.xml shows none of it', (tester) async {
    final api = FakeComicRdApi();
    await pumpRoutedPage(
      tester,
      api: api,
      page: const ComicPage(comicPath: fakeFeaturedPath),
    );

    expect(find.textContaining('Writer:'), findsNothing);
    expect(find.text('Show More'), findsNothing);
  });

  testWidgets('changed ComicInfo lists the chapters again', (tester) async {
    final api = FakeComicRdApi()..refreshInfoChanges = true;
    await pumpRoutedPage(
      tester,
      api: api,
      page: const ComicPage(comicPath: fakeFeaturedPath),
    );

    // Once for the page, once more after the titles changed.
    expect(
      api.chapterListCalls.where((path) => path == fakeFeaturedPath),
      hasLength(2),
    );
  });

  testWidgets('the library filters by genre, and a second tap clears it', (
    tester,
  ) async {
    // No history, so each title shows once (no continue-reading shelf).
    final api = FakeComicRdApi(
      history: const [],
      comics: [
        fakeComic('Penjaga Senja', genres: const ['Drama', 'Mystery']),
        fakeComic('Kota di Bawah Hujan', genres: const ['Mystery']),
        fakeComic('Atlas Kucing'),
      ],
    );
    await pumpRoutedPage(tester, api: api, page: const LibraryPage());

    // Most common first, each with its count.
    expect(find.text('Mystery'), findsOneWidget);
    expect(find.text('Drama'), findsOneWidget);
    expect(find.text('Atlas Kucing'), findsOneWidget);

    await tester.tap(find.text('Drama'));
    await tester.pumpAndSettle();
    expect(find.text('Penjaga Senja'), findsOneWidget);
    expect(find.text('Kota di Bawah Hujan'), findsNothing);
    expect(find.text('Atlas Kucing'), findsNothing);

    await tester.tap(find.text('Drama'));
    await tester.pumpAndSettle();
    expect(find.text('Atlas Kucing'), findsOneWidget);
    expect(find.text('Kota di Bawah Hujan'), findsOneWidget);
  });
}
