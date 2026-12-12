import 'package:comicrd_flutter/pages/comic_page.dart';
import 'package:comicrd_flutter/utils/forui_theme.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import 'support/fake_api.dart';
import 'support/router_host.dart';

// The fake comic: chapters 1-2 read, 3 half read (the one "Continue" opens),
// 4-5 unread.
Future<void> _pump(WidgetTester tester, FakeComicRdApi api) {
  return pumpRoutedPage(
    tester,
    api: api,
    page: const ComicPage(comicPath: fakeFeaturedPath),
    // Tall enough for every row and the menus under them.
    size: const Size(1280, 1400),
  );
}

String _path(int chapter) => '$fakeFeaturedPath/Chapter $chapter';

/// The ⋯ button on one chapter row.
Finder _rowMenu(int chapter) => find.descendant(
  of: find
      .ancestor(of: find.text('Chapter $chapter'), matching: find.byType(Row))
      .first,
  matching: find.byIcon(AppIcons.more),
);

Future<void> _openRowMenu(WidgetTester tester, int chapter) async {
  await tester.ensureVisible(_rowMenu(chapter));
  await tester.pumpAndSettle();
  await tester.tap(_rowMenu(chapter));
  await tester.pumpAndSettle();
}

/// Rows below the fold are built (cache extent) but offstage.
Finder _finished() => find.text('Finished', skipOffstage: false);

void main() {
  testWidgets('a chapter row marks itself read from its menu', (tester) async {
    final api = FakeComicRdApi();
    await _pump(tester, api);
    expect(_finished(), findsNWidgets(2));

    await _openRowMenu(tester, 4);
    expect(find.text('Mark as Unread'), findsNothing);
    await tester.tap(find.text('Mark as Read'));
    await tester.pumpAndSettle();

    expect(api.markCalls.single.chapters, [_path(4)]);
    expect(api.markCalls.single.read, isTrue);
    expect(_finished(), findsNWidgets(3));
    expect(find.text('Mark as Read'), findsNothing, reason: 'menu closed');
    // "Continue" still follows the chapter read last.
    expect(find.text('Continue Chapter 3'), findsOneWidget);
  });

  testWidgets('right-clicking a row opens the same menu', (tester) async {
    final api = FakeComicRdApi();
    await _pump(tester, api);

    await tester.tap(find.text('Chapter 1'), buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Mark as Unread'));
    await tester.pumpAndSettle();

    expect(api.markCalls.single.chapters, [_path(1)]);
    expect(api.markCalls.single.read, isFalse);
    expect(_finished(), findsOneWidget);
  });

  testWidgets('"Mark Previous as Read" marks every earlier chapter', (
    tester,
  ) async {
    final api = FakeComicRdApi();
    await _pump(tester, api);

    await _openRowMenu(tester, 5);
    await tester.tap(find.text('Mark Previous as Read'));
    await tester.pumpAndSettle();

    expect(api.markCalls.single.chapters, [
      _path(1),
      _path(2),
      _path(3),
      _path(4),
    ]);
    expect(api.markCalls.single.read, isTrue);
    expect(_finished(), findsNWidgets(4));
  });

  testWidgets('selection mode marks the picked chapters, then ends', (
    tester,
  ) async {
    final api = FakeComicRdApi();
    await _pump(tester, api);

    await tester.tap(find.byIcon(AppIcons.listChecks));
    await tester.pumpAndSettle();
    expect(find.text('0 selected'), findsOneWidget);
    // In selection mode a tap picks the row instead of opening it.
    for (final chapter in [4, 5]) {
      await tester.ensureVisible(find.text('Chapter $chapter'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Chapter $chapter'));
      await tester.pumpAndSettle();
    }
    expect(find.text('2 selected'), findsOneWidget);
    expect(find.text('reader:7'), findsNothing);

    await tester.tap(find.text('Mark as Read'));
    await tester.pumpAndSettle();

    expect(api.markCalls.single.chapters.toSet(), {_path(4), _path(5)});
    expect(api.markCalls.single.read, isTrue);
    expect(find.textContaining('selected'), findsNothing);
    expect(_finished(), findsNWidgets(4));
  });

  testWidgets('Esc leaves selection mode before it leaves the page', (
    tester,
  ) async {
    await _pump(tester, FakeComicRdApi());

    await tester.tap(find.byIcon(AppIcons.listChecks));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Select All'));
    await tester.pumpAndSettle();
    expect(find.text('5 selected'), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();

    expect(find.textContaining('selected'), findsNothing);
    expect(find.text('Chapter 1'), findsOneWidget);
  });

  testWidgets('the comic menu marks everything read', (tester) async {
    final api = FakeComicRdApi();
    await _pump(tester, api);

    await tester.tap(find.byIcon(AppIcons.more).first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Mark All as Read'));
    await tester.pumpAndSettle();

    expect(api.markCalls.single.chapters, [
      for (var i = 1; i <= 5; i++) _path(i),
    ]);
    expect(_finished(), findsNWidgets(5));
    expect(find.text('Continue Chapter 3'), findsOneWidget);
  });

  testWidgets('resetting progress asks first', (tester) async {
    final api = FakeComicRdApi();
    await _pump(tester, api);

    Future<void> openReset() async {
      await tester.tap(find.byIcon(AppIcons.more).first);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Reset Progress'));
      await tester.pumpAndSettle();
    }

    await openReset();
    expect(find.text('Reset reading progress?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(api.resetProgressCalls, isEmpty);

    await openReset();
    await tester.tap(find.text('Reset Progress').last);
    await tester.pumpAndSettle();

    expect(api.resetProgressCalls, [fakeFeaturedPath]);
    expect(_finished(), findsNothing);
    expect(find.text('Page 8 of 20'), findsNothing);
  });
}
