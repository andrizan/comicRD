# Agent Instructions

This repository is the Flutter + Rust rewrite of ComicRD. Follow these project-specific instructions in addition to the system and developer instructions.

Run shell commands directly (no wrapper). Examples: `cargo test`, `flutter analyze`, `git status --short`.

## Architecture

Keep the target layout intact:

```text
comicrd_flutter/
├── app_flutter/              # Flutter desktop UI
│   ├── lib/
│   │   ├── api/
│   │   ├── pages/
│   │   ├── routes/
│   │   ├── state/
│   │   ├── widgets/
│   │   └── bridge_generated.dart
│   └── pubspec.yaml
│
├── crates/
│   ├── comicrd_core/         # Reusable Rust core
│   └── comicrd_bridge/       # flutter_rust_bridge wrapper
└── flutter_rust_bridge.yaml
```

Do not reintroduce Tauri, React, WebView, TanStack, Zustand, Tailwind, or Tauri command APIs into this rewrite.

## Ownership Boundaries

- `comicrd_core` owns filesystem scanning, ZIP/CBZ reading, SQLite, metadata, reader progress, bookmarks, history, backup/import, image decoding/resizing, cache, prefetch, and business rules.
- `comicrd_bridge` owns the Flutter Rust Bridge API surface and conversion DTOs.
- `app_flutter` owns routes, Riverpod state, theme, localization, widgets, keyboard/desktop UI behavior, and rendering through Flutter.

`comicrd_core` must stay reusable and must not depend on Flutter, Tauri, or generated bridge code.

## Data Source Rules

### Listing Pustaka: Raw Filesystem is Primary

The library listing (`list_library_comics_raw`) uses **raw filesystem** as the primary source, NOT the database.

- Listing walks the library root directory at **depth 1 only** (shallow walk).
- **Never traverse subfolders** (chapter directories) during listing. This would cause O(N*M) filesystem operations.
- Each top-level entry (folder or archive) = one comic in the listing.
- Chapter counts and read progress are read from the DB **only if already scanned**. If not scanned, return `0/0/0`.

### DB is for Progress, Not Listing

The SQLite database stores:
- Chapter metadata (after scan)
- Reading progress (after opening chapters)
- Bookmarks, favorites, history

The DB is **NOT** used to enumerate comics for the library listing. The filesystem is the source of truth for "what comics exist."

Bookmarking a page also bookmarks its chapter: `ComicRdCore::add_page_bookmark` writes both in one transaction, and the reader refreshes `chapterBookmarksProvider` afterwards. Removing a page bookmark leaves the chapter bookmark alone. Test fakes (`FakeComicRdApi.addPageBookmark`) mirror this rule. The reader's Mark button shows an amber dot while some of its three toggles (page bookmark, chapter bookmark, favorite) are on and turns solid amber, without the dot, once all three are.

### Scan vs Listing

- **Listing** (tab Pustaka): shallow FS walk + DB progress lookup. Fast, no subfolder traversal.
- **Scan** (explicit user action): deep FS walk, upserts comics/chapters into DB. Slow, runs in background thread.
- **Opening a comic**: discovers chapters on-demand, upserts into DB. One-time cost per comic.
- **Chapter list freshness**: `comicChaptersProvider` lives for the session, so the comic page lists chapters again on every visit (the kept list stays on screen meanwhile); otherwise chapters added, removed or renamed on disk never showed up. Rust reuses a cached chapter discovery only while the comic folder's modified time still matches (and for at most 60 s), one `stat` per listing. A modified time less than 1 s old is never trusted: the kernel stamps it from a coarse clock, so a second change in the same tick keeps the same time (git's racily clean rule). The Refresh button in the chapter toolbar purges the caches and lists again.
- **Library watch**: `ComicRdCore::watch_library` watches the library folder recursively (`notify`; a burst is reported after 0.8 s of quiet, at least every 3 s), clears the listing cache and the changed comics' chapter discovery, then reports `LibraryChange { listing_changed, comic_paths }`. The bridge streams it (`watch_library_changes`); `libraryWatchProvider`, kept alive by `ComicRdApp`, invalidates `rawLibraryComicsProvider` and `comicChaptersProvider(comic)` for the changed comics. The watch moves when `library_source_input` changes. Network shares and some FUSE mounts send no events, so the Refresh button stays. Test fakes used with `ComicRdApp` must implement `watchLibraryChanges`.

### ComicInfo.xml

- `ComicInfo.xml` (folder file or archive entry, any supported archive) is read by `refresh_comic_info`: during a scan (every comic), when the comic page opens (in the background, every visit) and on the chapter list's Refresh. Only sources whose modified time changed are read again, one small read each, outside the DB lock; metadata never fails a scan or blocks reading. In the Rust app's core it also relinks a comic or chapter that was renamed, so its progress is back as soon as its page opens; it answers true then, and the app reloads progress and marks too.
- `comic_info` keeps one row per source (comic folder or chapter, all-NULL for "none"); `comic_meta` keeps what a comic shows: its own ComicInfo.xml, else the first chapter's, field by field. The library listing carries `genres` from `comic_meta` (the genre chips filter on it); the comic page shows genres, credits and the summary through `get_comic_info`.
- A chapter whose file name is only a number ("012", "12.5") and whose ComicInfo.xml has a Title is listed as "Ch. 12 — <Title>" (`chapter_display_title`), in the chapter list, the reader's title and History alike. Other names stay as they are.

### Cache FS Entries

Cache the top-level FS entries in `LibraryListCache` with a 30-second TTL.

**IMPORTANT:** The cache stores BOTH filesystem entries AND database counts (chapter_count, read_chapter_count, in_progress_chapter_count). Any operation that changes DB data that affects counts MUST clear the cache.

Invalidate cache on:
- `scan_libraries()` — FS structure changes
- `add_library()` — FS structure changes
- `import_database_backup()` — DB changes
- `save_progress()` — DB read/in_progress counts change
- `optimize_database()` — deletes stale comics/chapters, changes counts

## Bridge Rules

When public bridge structs or bridge functions change, regenerate FRB output from the repository root:

```bash
flutter_rust_bridge_codegen generate --config-file flutter_rust_bridge.yaml
```

Generated files are expected to be committed:

```text
crates/comicrd_bridge/src/frb_generated.rs
app_flutter/lib/api.dart
app_flutter/lib/frb_generated.dart
app_flutter/lib/frb_generated.io.dart
```

Flutter UI code should call `ComicRdApi` in:

```text
app_flutter/lib/api/comicrd_api.dart
```

Avoid calling generated bridge functions directly from page/widgets/state code.

### Bridge Data Minimization

- Don't send redundant fields across the bridge (e.g., `key` that duplicates `source_path`).
- Don't send per-item fields that are constant across all items (e.g., `library_path`).
- Don't send fields that Flutter never reads (e.g., `updated_at` on settings).
- Remove dead bridge functions and structs promptly.

## Reader Image Pipeline

The vertical/webtoon reader must use a metadata-first, bytes-on-demand pipeline.

### Reader Contract

- Rust must provide the full page list for an opened chapter up front: `index`, `name`, and best-effort `width`/`height`.
- Rust must natural-sort page entries (`2.png` before `10.png`).
- Folder chapter page discovery may recurse to max depth 3, but library listing must remain depth 1.
- Ignore hidden/system entries such as dotfiles, `__MACOSX`, `thumbs.db`, and `desktop.ini`.
- Flutter must build the reader with `_ExactTotalSliverList` inside a `CustomScrollView` (same laziness as `ListView.builder`), not `Column`, `ListView(children: [...])`, or any eager all-page widget tree. Do NOT revert to plain `ListView.builder`/`SliverVariedExtentList` with the default delegate: variable-height slivers estimate `maxScrollExtent` from laid-out children, so the scrollbar thumb jumps every frame. The custom delegate reports the precomputed exact total instead.
- Flutter must use Rust-provided width/height for stable placeholders and item extents (`itemExtentBuilder`) so scrollbar, resume, progress, and current-page tracking do not depend on image decode timing.
- Flutter must request image bytes only when a page item is built or prefetched. Do not load all image bytes for a chapter into Dart memory.
- `renderPageTile(chapterId, pageIndex, tileIndex)` is the on-demand page-byte API. It must read only the requested page bytes and return dimensions/mime/bytes for that tile.
- Keep `renderedTileProvider` auto-disposed so Dart tile bytes are released when tile widgets leave the builder/cache extent.

### Tile Rules

Tall pages are split into stacked tiles so no single GPU texture exceeds 2048x2048 decoded (16MB):

- Rust is the sole source of truth for tile layout. `PageInfo.tile_heights` carries fitted pixel heights per tile, top-to-bottom; Flutter must never recompute splits (Rust `f32` rounding could disagree with Dart `double` by a row).
- Tile cap is `TILE_MAX_HEIGHT = 2048`. Fitted width is `min(original, 2048)` (integer-only, exact parity on both sides). GIFs and unknown-size pages always yield a single tile (animation preserved).
- One tile = one `ListView` item (flattened via `flattenTiles`), never a `Column` of tiles. The tile grid is fixed at list time; zoom only scales display and must never re-tile.
- `pageGap` applies only after the last tile of a page. Zero gap/padding between tiles of one page, or seams appear.
- Progress, bookmarks, and the page indicator stay page-based (`tile → page` maps by stored index). The DB schema does not know tiles.
- Prefetch/evict operate on tile windows (`current - 2` through `current + 2` tiles); eviction stays page-based (`evictChapterPages` drops all tiles of pages outside the window).

### Continuous Chapter Strip (Unlimited Scroll)

With unlimited scroll on, neighbouring chapters are chained into one scroll view instead of replacing each other:

- Crossing a chapter boundary by scrolling must never navigate (`context.go('/reader/..')`), reload, or reset the scroll position. The chapters live in a `ReaderStrip` (`state/reader_state.dart`); the route's `chapterId` is only the chapter the reader was opened at.
- Tiles are addressed strip-wide (`ReaderStrip.locate`), but every chapter keeps its own Rust-provided tile grid and page list. Still one list item per tile: the first page of a chapter that follows another carries a fixed-height (`_transitionExtent`) "finished / next chapter" header inside its item, so the item extent is header + tile + gap.
- Neighbour chapters load metadata only (page list, never bytes) once the viewport is within `_preloadViewports` viewport heights of that end of the strip; the next chapter also once the viewport centre passes the middle of the last chapter. Three screens pass in under 0.2 s of fast scrolling, and the page list queues behind the tile renders that scroll started, so a fast scroll was held at the strip's end until it arrived. A chapter that fails to load or has no pages is not retried automatically.
- There is a single unlimited-scroll switch; it chains both directions. Do not reintroduce a separate "scroll up" setting (its stored `unlimited_scroll_up` key is deleted on open).
- Prepending (scroll up) must keep what is on screen in place: apply the exact shift with `ScrollPosition.correctBy` in the same frame as the new strip, and only once scrolling is idle (a running animation would undo the correction).
- The chapter under the viewport centre is the active one. The top bar, page bar, marks, progress and "last opened" follow it immediately: scrolling on into the next chapter writes the previous chapter as read and the new one at once (no debounce), even if a fast scroll skipped its last page.
- The prefetch window is the same `current - 2` through `current + 2` tiles, now over the whole strip and split per chapter; chapters the window left get one `evictChapterPages(id, [])`. Rust still caps page sources at 2, so do not widen the window to keep a third chapter warm.
- The prev/next chapter buttons and arrow keys jump inside the strip when the target is already chained in; only an unloaded target goes through the route (which resets the strip).
- The scrollbar (`_ChapterScrollbar`) spans only the chapter in view but behaves like a stock one: a click on the track scrolls one screen towards it, animated (the same step as PageDown), and pressing the thumb only grabs it. Never move the page to the pointer on press: holding the thumb for the tap timeout fired `onTapDown` and the page jumped before the drag began.
- The route's `chapterId` is only where the session started, not the chapter being read. Closing or switching sets `_leaving`, releases the strip and must never rebuild one from the route's chapter: `build` still watches that chapter's provider, and a strip rebuilt from it was saved by `dispose` with the real chapter's page, overwriting the session's starting chapter and making it the "last read" one (it sent Continue back to a chapter read days earlier). Only the active chapter is ever written on close, and exactly once.
- `ReaderSaveGuard` (the exit-time write) is cleared once progress is saved, so closing the app never replays a stale chapter with a fresh timestamp.
- Leaving the reader (`_close`, and `_switchChapter` when the target is not in the strip) changes the route first and never awaits the bridge: saving progress, the running prefetch and `evictChapterPages` all queue behind page decodes in the same thread pool, so waiting for them left the reader up, blank, for as long as that backlog took. Remember the chapter synchronously, start the save without awaiting it (invalidate the progress providers through the `ProviderContainer`, not `ref`, when it lands), and let `dispose`/`didUpdateWidget` release the strip.

### Format Rules

- Folder pages: read metadata up front, then read only the requested page file on demand.
- ZIP/CBZ pages: list archive entries up front, then read only the requested entry on demand.
- RAR/CBR, 7Z/CB7 and TAR/CBT pages: first page access extracts image entries once into a bounded session dir (`<app-data>/rar-sessions/chapter-<id>`, at most 2 live sessions following the page-source LRU); subsequent reads and dimension probes serve from disk. 7z and tar stream every page to disk in one pass (`extract_images_in_one_pass`: solid 7z blocks and tar only read front to back). Do not switch to loading all archive entries into memory.
- Extracted session dirs (RAR/CBR, 7Z/CB7, TAR/CBT) are deleted on `evictChapterPages(chapter_id, [])` (reader close/switch), when the page-source LRU evicts the chapter, and swept wholesale on startup (crash orphans re-extract on demand).

- The page list of a chapter is stored in the database (`chapter_pages`). `get_chapter_pages` serves it while the source still looks the same, an archive by modified time and size (one `stat`), a folder by a fingerprint of every page's path, size and modified time (one `stat` per page), and then opens no archive and starts no extraction. A modified time less than 1 s old, or in the future, is never trusted or stored. Only names and sizes are stored; the tile layout is worked out again on the way out.
- A chapter is extracted by one request at a time (`ensure_rar_session`): two requests used to extract into the same session dir, and the one that finished second deleted it. Removing a chapter's session dir goes through `PageCache::remove_session_dir`, which waits for a running extraction of that chapter and leaves the dir alone when a session was registered meanwhile.

### Cache And Prefetch Policy

The reader image pipeline must keep raw image/page data bounded around the current viewport:

- Prefetch/keep only a small range around the current viewport. The current policy is `current - 2` through `current + 2` tiles.
- Flutter must ask Rust to evict other raw pages for the chapter as the active range changes and on reader close/chapter switch.
- Rust caches up to 2 page sources and 16 raw tile byte entries.
- Use `Arc<Vec<u8>>` for cached image bytes to avoid deep copies on Rust cache hits.
- Tile work is gated on the chapters the reader has open (`set_reader_chapters`, a **sync** bridge call). The reader publishes its strip's chapter ids whenever the strip changes and withdraws them (empty list) the moment it closes or switches route, before navigating. `render_page_tile`/`prefetch_tiles` for any other chapter return at once. Without it, a fast scroll over a dozen chapters left ~600 queued renders (~5.5 s measured on real archives) that every later bridge call, including the next screen's, waited behind; with it the pool is free ~0.1 s after closing. Keep the call sync: an async one would queue behind the very work it cancels. Only the reader that last published may withdraw (`_gateOwner`), since a closing reader can still be disposing when the next one opens.
- Tile requests for one page that overlap in time (visible widgets plus a prefetch) share a single decode through `PageCache::page_work`; the decoded page is freed as soon as the last request is out, so this does not widen the cache. A batched prefetch encodes its tiles in parallel (`encode_tiles`).
- `open_chapter_for_reading` visits every chapter of the comic, so keep it free of per-page work: discovery uses `dir_has_images` (no sorting, no per-file `stat`) and a chapter whose stored modified time still matches keeps its stored size. Do not reintroduce a full walk of every chapter folder there; scans refresh sizes.
- The workspace optimises dependencies in the dev profile (`[profile.dev.package."*"]`): `flutter run` builds the bridge without `--release`, and unoptimised image decoding made one JPEG page take ~9 s to open.
- Never hold the DB (`conn`) mutex across filesystem IO, image decode/resize/encode, or archive scans. Resolve DB rows under a short scoped lock, drop the guard, then do slow work (`render_page_tile`, `prefetch_tiles`, `get_chapter_pages` follow this; `PageCache`/`ThumbnailCache` have their own mutexes).

Do not expand reader raw-image cache, Flutter provider retention, or prefetch windows beyond this policy unless the user explicitly changes the memory policy.

## Flutter State Rules

### Provider Architecture

- `rawLibraryComicsProvider` (FutureProvider): fetches raw comics from Rust. Only watches sort preferences and source status.
- `filteredLibraryComicsProvider` (sync Provider): filters by query + viewMode. Sync, no async cascade.
- `libraryComicsProvider` (sync Provider): combines filtered list + pagination state.
- `libraryPaginationProvider` (Notifier<int>): tracks visible count, independent of filtering.

**Do not** make the filtering provider watch the raw provider's `.future` — this causes async cascade where every query change triggers a loading state.

### Resuming A Comic

- "Continue", the highlighted chapter row and the chapter list's auto-scroll all go through `resumeChapter` (`state/comic_state.dart`). Do not give one of them its own rule: when the button and the row disagree, Continue appears to jump to an old half-read chapter.
- The rule is the chapter last read: last opened in this session, else the most recently written progress (same-second ties go to the later chapter), finished or not. Never skip ahead to "the next unread chapter", and ignore half-read chapters older than the last one.
- Marking chapters read or unread from the chapter list (`set_chapters_read`: row ⋯ menu, right-click, selection mode, "Mark All as Read") never changes what "Continue" and History follow. A chapter without progress gets a row with `updated_at = 0`, which `list_reading_history` and `resumeChapter` skip; a chapter with progress keeps its time. Marking unread removes `updated_at = 0` rows and rewinds read ones to page 1 without touching their time. Only "Reset Progress" (`reset_comic_progress`, after a confirmation) removes a comic's progress and its history entry.
- `list_reading_history` returns exactly one row per comic, picked by `updated_at DESC, chapter_index DESC`. `updated_at` has second resolution and the reader writes two chapters at once when it scrolls from one into the next, so never rely on timestamps alone to order chapters.

- The same rule exists in the core as `resume_chapter` (`crates/comicrd_core/src/resume.rs`, tests in `tests/resume.rs`) for the Rust app. Until the Flutter app is gone, change both together.

### Search Debounce

Always debounce search input with a 300ms timer. Do not call `setQuery()` on every keystroke.

### Scroll Offset Management

- Throttle scroll offset saves to 200ms.
- Clamp initial scroll offset to non-negative.
- Validate scroll position after layout (post-frame callback) — if offset > maxExtent, jump to maxExtent.

### Tab Rendering

Use conditional rendering (`switch`) instead of `IndexedStack` for tabs. `IndexedStack` keeps all tabs alive in memory simultaneously.

## Testing

### Test Organization

Integration tests are split by concern:

```text
crates/comicrd_core/tests/
  library_source.rs     — check_library_source edge cases
  library_listing.rs    — list_library_comics_raw + caching
  scan.rs               — scan sync + async
  chapters.rs           — chapter discovery
  reader_flow.rs        — open chapter, pages, context, progress
  image_pipeline.rs     — render page variant, page dimensions
  cache.rs              — page cache hits, concurrency, eviction
  bookmarks.rs          — page bookmarks, favorites, chapter bookmarks
  history.rs            — reading history, comics-with-progress
  migrations.rs         — DB creation, default settings, legacy migration
  backup.rs             — export/import database backup
  resume.rs             — which chapter "Continue" goes to
  page_list_cache.rs    — page lists stored in the database
  library_keys.rs       — a library that moves, databases in the old format
  relink.rs             — comics and chapters renamed on disk
  real_database.rs      — ignored; checks a copy of a real database (COMICRD_TEST_DB)
```

Unit tests are inline in source files:

```text
src/chapter.rs::tests      — ext_eq, is_archive, natural_compare, etc.
src/image_pipeline.rs::tests — mime_for_path, page_dimensions
src/library.rs::tests      — library_source_status_for edge cases
```

### Test Rules

- Tests that use `list_library_comics_raw` must first call `scan_libraries()` if they expect non-zero counts.
- Tests that use `list_library_comics_raw` without scanning should expect `0/0/0` counts (shallow FS, no DB data).
- Don't use dead APIs (e.g., `list_comics()`) in tests — use the production path.
- A Flutter test for reader progress must run the whole flow the user does (open at one chapter, read on through the strip, close with Esc, let the route change and the page dispose) and check what was actually written. A test that only checks the state mid-reading, or that feeds the logic hand-made data, passed while this reader overwrote the wrong chapter on every close.

### Flutter Tests

Widget tests live in `app_flutter/test/` and share two helpers:

- `test/support/fake_api.dart` — `FakeComicRdApi`, an in-memory `ComicRdApi` with a small library (comics, history, favorites, chapters, bookmarks, one readable chapter) that records every call. Extend it instead of writing a new fake.
- `test/support/router_host.dart` — `pumpRoutedPage` hosts one page under a private GoRouter whose other routes render their location as text (`reader:7`, `comic:/path`, `settings`), and hydrates settings like the shell does. Use it for page tests; use `ComicRdApp` only for shell/sidebar tests.

Rules learned the hard way:

- The shell's window-drag `GestureDetector` also listens for double taps, so a tap inside `ComicRdApp` only fires after the double-tap timeout: pump ~400 ms after `tester.tap` before asserting.
- Widget tests render with the test font (every glyph is `fontSize` wide), so labels are much wider than in the app. Rows that pair a label with a value must use `Expanded`/`Flexible` + ellipsis, never a `Spacer` between two unbounded texts.
- Buttons wrapped in `FTooltip` leave a short hover timer behind; end such tests with `tester.pumpAndSettle(const Duration(milliseconds: 200))` or a 1 s pump.
- `test/screenshots_test.dart` renders every screen with the real fonts and sample data; it is skipped unless `COMICRD_SCREENSHOTS=1` and writes PNGs to `build/screenshots` (`COMICRD_SCREENSHOT_DIR` overrides). README images come from it.

## Verification

Use the smallest reliable verification for the change, but do not claim success without fresh evidence.

Common checks:

```bash
cargo test
flutter analyze
flutter test
```

Run Rust tests for core/bridge changes. Run Flutter analyzer and tests for Dart, Flutter UI, pubspec, generated bridge, or routing/state changes.

## In-App Update

- Only a Windows copy installed by the Inno installer updates itself (`utils/update_installer.dart`); the portable zip, Linux and macOS open the release page. Never run an installer whose bytes did not match the release asset's published SHA-256.
- Installing closes the app through the window's normal close path (`appCloserProvider`), never `exit()`, so the reader's exit-time save still runs; the installer reopens the app via the `RelaunchAfterUpdate` entry in `comicrd-setup.iss`. Keep `/RELAUNCH=1` and that entry in step.

## Website

`site/` is the GitHub Pages landing page (static HTML/CSS/JS, no framework, no build step; details in `docs/technical.md#website`).

- Never write a version number, file name or release link into the page. `main.js` reads the latest release from the GitHub API on every visit; the static fallback links point at `/releases/latest`.
- Every visible string exists in English (`index.html`) and Indonesian (the `ID` table in `main.js`); change both together.

## Rust App (GPUI Kit + GPUI Fast)

The app is being rewritten in Rust on GPUI Kit with the GPUI Fast engine. The plan, its progress and the measurements are in `docs/gpui/` (`architecture.md`, `tasks.md`, `benchmark.md`; written in Indonesian).

This branch is for the Rust app only. The Flutter app keeps shipping from `master`, which is not touched, so here `app_flutter/` and `crates/comicrd_bridge/` are reference material for porting: outside the workspace, never built, never tested. Do not spend time keeping them working, and do not hold the core back for them; the sections above describe the Flutter app as it is on `master` and remain the reference for behaviour to carry over.

```text
crates/comicrd_reader/    # the reader's rules: plain logic, no dependencies, no IO
crates/comicrd_ui/        # design system on GPUI Kit: tokens, theme, components
crates/comicrd_app/       # the app: shell, features, services, platform (binary `comicrd`)
xtask/                    # cargo run -p xtask -- check | bench
```

- A bare `cargo build` or `cargo test` covers core and reader (`default-members`). The app and its UI crate pull in GPUI (about 800 crates) and are built by name: `cargo run -p comicrd_app --profile perf -- --library <dir>`. `release` keeps its fat LTO for shipping; `perf` is the optimised profile for running and measuring while developing.
- Layers: `comicrd_app` uses `comicrd_ui`, `comicrd_reader` and `comicrd_core`; none of those uses another. `comicrd_reader` has no dependencies at all, dev-dependencies included. `comicrd_ui` knows nothing about comics or the app's state.
- Inside the app there is one folder per feature (`store.rs` holds state and intents, `view.rs` renders). Features never import each other, only `services/` names `comicrd_core`, and OS-specific code lives in `platform/` only. `cargo run -p xtask -- check` enforces this together with formatting, clippy (`-D warnings`) and the tests; run it before calling a task done.
- Never call the core on the UI thread. Work goes through `services/`: a metadata lane, one ordered write lane, and a bounded decode lane with its own dispatcher. That includes starting the library watch: on Linux it walks the whole library first, and once kept the window from opening for 0.7 s. Nothing the user waits for may queue behind decodes.
- Never change the scroll position inside `render`.
- The window remembers its size and whether it was maximised (`platform/window_state.rs`, saved on close through `on_window_should_close`). Two things GPUI Fast does on Linux that the code works around: a window asked to open maximised opens plain, so it is maximised after its first frame unless the system already did it; and under Wayland with a fractional scale a display reports itself at the next whole scale (960x540 for a 1536x864 one), so a display's size must never be used to cut a window down. `--bench` always opens the 1280x720 window the budgets were measured with.
- The reader's rules (layout, anchor, chaining, keep window, progress) belong in `comicrd_reader` as pure functions with tests, not in views.
- Memory: the Rust reader follows the byte budget of `docs/gpui/architecture.md` section 9 (approved 2026-12-23). The tile-count policy further up is the Flutter reader's.
- A change to the reader or the image pipeline has to pass `cargo run -p xtask -- bench --comic <dir> --chapter <file>` on an idle machine; the budgets are in `xtask/src/bench/budgets.rs`. Never measure while anything else builds or runs tests.
- A fix for one OS must not change behaviour on another: keep it inside `platform/`, and it has to pass the tests and the bench on Linux. Windows and macOS are tried by hand only once the code is complete, so CI (`.github/workflows/rust-app.yml`) is what guards them until then.
- Graphics: the app draws through the system's native API, Vulkan on Linux, Direct3D 11 on Windows, Metal on macOS, never OpenGL by choice. GPUI Fast falls back to OpenGL by itself on a Linux machine without Vulkan; the app logs the GPU it got and warns when that happens, and the bench refuses to measure anything but Vulkan.
- SIMD: the decode and resize libraries pick AVX2, SSE4.1 or NEON at run time. Do not compile with mandatory target features, and hand-write SIMD only for a measured hot spot the libraries do not cover, always with a fallback.
- Rust: edition 2024 for the new crates, the workspace `rust-version` follows the current stable, and deprecated APIs are denied by the workspace lint. Prefer what current std and GPUI offer over older workarounds. `gpui-kit` is pinned to an exact version; upgrading it is a change of its own, with a bench run.
- Comic identity: the database names comics and chapters by keys, paths relative to the library folder (`crates/comicrd_core/src/keys.rs`; `PRAGMA user_version` 1), so a library can change drive, PC or OS and backups stay useful. The public API keeps taking and returning absolute paths; convert at the core's boundary with `library_root` and `LibraryRoot::{key_of, path_of}`, and never compare a stored path with an absolute one. Raw SQL in tests has to use keys. `key_migration.rs` changes an older database once, in one transaction, after copying it to `comicrd.db.before-keys`; 2.x cannot read the result.
- A comic folder or chapter file that was renamed is relinked (`relink.rs`) only when exactly one missing candidate is a strong match and every library folder can be read. Optimize purges a comic only when its own folder is available and no available folder has its key. A scan takes each comic once, from the folder in use first.
- An import is migrated in a file next to the database and only then renamed into place; it restarts the library watch. An import or a change of `library_source_input` clears the page cache, whose sources and sessions remember absolute paths.
- The app's stores and views are tested against the real core and a small library on disk (`crates/comicrd_app/src/tests/`, `support::Library`), never a fake backend. `tests/app.rs` drives the whole window with clicks and keys; `window.simulate_next_frame` runs what waits for a frame. Import from `gpui_kit` by name in test modules: `*` brings in GPUI's own `test` attribute.
- To look at a screen, use `cargo run -p xtask -- shot --out FILE --title ComicRD -- target/debug/comicrd --data-dir DIR --page library` (also `--comic DIR`, `--chapter PATH`). It runs in an invisible session; never open windows on the user's desktop. Components are looked at with `target/debug/examples/gallery` the same way.
- Build the design system through its example or tests (`cargo build -p comicrd_ui --example gallery`): the bare library has other features and recompiles GPUI.
- Shadows come from `comicrd_ui::shadow` (GPUI's blur is a standard deviation, not a CSS radius), icons need `comicrd_ui::Assets`, and faded controls use `palette.disabled(color)`, because opacity applies to each shape.
- Whoever changes something in the core through `Backend` gets the events that make other pages reload (`services/events.rs`); do not reload another feature by hand.
- Releases: the version is the one in `crates/comicrd_app/Cargo.toml`. Set it, commit, and tag that commit `v<version>`; `rust-app.yml` refuses a tag that says something else, and one with a suffix (`v3.0.0-beta.1`) becomes a pre-release that stays out of the AUR. The Flutter release workflow exists on `master` only.
- Updates (`services/update/`): on Windows the app looks for a new release every time it starts and announces it with a system notification; elsewhere only the button in the settings looks. Every network step has a limit (10 s for the check in all, 30 s of silence for a download), and no network is not an error to show at start.
- Parallel work: tasks that do not depend on each other go to subagents, one track per crate so that no two agents edit the same files. Extra tracks build in their own `CARGO_TARGET_DIR` (`target/track-<name>`) with limited jobs; the main one belongs to the app track. Do not duplicate heavy builds, and check a subagent's result (rerun its tests, read the code) before counting its task done.

## Git

Do not commit automatically. Commit only when the user explicitly asks for it.

Before committing:

```bash
git status --short
cargo test
```

Also run Flutter checks when sandbox permissions allow them and the change touches Flutter/Dart.
