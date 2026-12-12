import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'api_state.dart';
import 'comic_state.dart';
import 'library_state.dart';

/// Follows changes under the library folder on disk: the library listing and
/// the chapter list of every comic that changed load again, so new, removed
/// or renamed comics and chapters show up without a refresh. The app root
/// keeps it alive for the session. Folders that send no change events
/// (network shares) stay quiet; the chapter list's Refresh covers them.
final libraryWatchProvider = Provider<void>((ref) {
  final subscription = ref
      .watch(comicRdApiProvider)
      .watchLibraryChanges()
      .listen(
        (change) {
          ref.invalidate(rawLibraryComicsProvider);
          for (final comicPath in change.comicPaths) {
            ref.invalidate(comicChaptersProvider(comicPath));
          }
        },
        // A library that cannot be watched is not an error to show.
        onError: (Object _) {},
      );
  ref.onDispose(subscription.cancel);
});
