import 'package:comicrd_flutter/bridge_generated.dart' as bridge;
import 'package:comicrd_flutter/state/api_state.dart';
import 'package:comicrd_flutter/state/comic_state.dart';
import 'package:comicrd_flutter/state/library_state.dart';
import 'package:comicrd_flutter/state/library_watch_state.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_api.dart';

void main() {
  test(
    'a change on disk reloads the listing and the changed comic only',
    () async {
      final api = FakeComicRdApi();
      final container = ProviderContainer(
        overrides: [comicRdApiProvider.overrideWithValue(api)],
      );
      addTearDown(container.dispose);
      container.read(libraryWatchProvider);
      for (final comic in ['A', 'B']) {
        container.listen(comicChaptersProvider(comic), (_, _) {});
        await container.read(comicChaptersProvider(comic).future);
      }
      container.listen(rawLibraryComicsProvider, (_, _) {});
      await container.read(rawLibraryComicsProvider.future);
      final listingsBefore = api.listComicsCalls;
      api.chapterListCalls.clear();

      api.libraryChanges.add(
        const bridge.LibraryChange(listingChanged: false, comicPaths: ['A']),
      );
      await Future<void>.delayed(Duration.zero);
      await container.read(comicChaptersProvider('A').future);
      await container.read(comicChaptersProvider('B').future);
      await container.read(rawLibraryComicsProvider.future);

      expect(api.chapterListCalls, ['A']);
      expect(api.listComicsCalls, listingsBefore + 1);
    },
  );
}
