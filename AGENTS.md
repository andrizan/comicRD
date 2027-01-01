# Agent Instructions

ComicRD is a desktop comic reader written in Rust on GPUI Kit with the GPUI Fast engine. Follow these project-specific instructions in addition to the system and developer instructions. How the app works, how to build it and what was measured is in `docs/technical.md`.

Run shell commands directly (no wrapper). Examples: `cargo test`, `git status --short`.

Everything is in English: technical documents, assets, and sample content shown in the app (titles, folder names).

"2.x" below means the released versions up to 2.11, the Flutter app, which lives on the branch `flutter`. Do not touch that branch from here. Compatibility with 2.x covers its database, its settings, its backups and its Windows installation, nothing else.

## Architecture

```text
crates/comicrd_core/      # data, archives, images; no UI
crates/comicrd_reader/    # the reader's rules: plain logic, no dependencies, no IO
crates/comicrd_ui/        # design system on GPUI Kit: tokens, theme, components
crates/comicrd_app/       # the app: shell, features, services, platform (binary `comicrd`)
xtask/                    # cargo run -p xtask -- check | bench | package | shot
```

- Layers: `comicrd_app` uses `comicrd_ui`, `comicrd_reader` and `comicrd_core`; none of those uses another. `comicrd_reader` has no dependencies at all, dev-dependencies included. `comicrd_ui` knows nothing about comics or the app's state. `comicrd_core` knows nothing about any UI.
- Inside the app there is one folder per feature (`store.rs` holds state and intents, `view.rs` renders). Features never import each other, only `services/` names `comicrd_core`, and OS-specific code lives in `platform/` only.
- `cargo run -p xtask -- check` enforces this together with formatting, clippy (`-D warnings`) and the tests, for every crate alike; run it before calling a task done.
- A bare `cargo build` or `cargo test` covers core and reader (`default-members`). The app and its UI crate pull in GPUI (about 800 crates) and are built by name: `cargo run -p comicrd_app --profile perf -- --library <dir>`. `release` keeps its fat LTO for shipping; `perf` is the optimised profile for running and measuring while developing.
- In `comicrd_core` every module adds the calls of its own subject to `ComicRdCore` (`library/scan.rs` the scan, `reading/progress.rs` progress) and keeps its SQL next to them. `lib.rs` only opens the core and holds what the modules share; the types the core hands out are in `model.rs`. The database is reached through `ComicRdCore::db()`.
- Rust: edition 2024, the workspace `rust-version` follows the current stable, and deprecated APIs are denied by the workspace lint. Prefer what current std and GPUI offer over older workarounds. `gpui-kit` is pinned to an exact version; upgrading it is a change of its own, with a bench run.

## Library And Database

### Listing

The library listing (`list_library_comics_raw`) uses the **filesystem** as its source, not the database.

- It walks the library folder at **depth 1 only**. Never traverse chapter folders while listing: that is O(N*M) filesystem operations.
- Each top-level entry (folder or archive) is one comic.
- An image beside the chapters that is named like a cover (`is_cover`) is the comic's cover, not a chapter, unless there is nothing else.
- Other loose images are "Chapter 1", stored under the comic's own key with the type `images` (`LOOSE_PAGES`): only what lies in the folder itself, because the folders beside it are chapters of their own. Never list the pages of a comic's folder as a "folder". A row that 2.x stored that way is read that way until `settle_loose_pages` (scan, visit, opening) moves its progress and page marks to the chapters they belong to; it also removes the row once there are no loose pages.
- Chapter counts and read progress come from the database only for comics it already knows; others show `0/0/0`.
- The entries are cached for 30 seconds, for one library folder. The counts are not: they are read from the database for every listing. Whatever changes the entries or invalidates what is known about them must clear that cache: a scan, an imported backup, Optimize, a change seen by the library watch, the Refresh button.
- The last listing is also kept in `library-list.json` next to the database, and the page shows it at the start until the disk has answered (`last_library_comics`): a hard disk that was just switched on takes seconds. It is a stopgap, never a source: it is not used once there has been an answer, and nothing else may read it.

### Database

- It stores chapters, reading progress, bookmarks, favorites, history and settings. It never says which comics exist.
- Never hold the database mutex across filesystem IO, image work or archive scans. Read rows under a short lock, drop the guard, then do the slow work.
- **Listing** is a shallow walk plus a database lookup. **Scanning** (asked for by the user, in the background) walks everything and stores it. **Opening a comic** discovers its chapters and stores them.
- Bookmarking a page also bookmarks its chapter, in one transaction (`add_page_bookmark`). Removing a page bookmark leaves the chapter bookmark alone.

### Freshness

- A cached chapter discovery is reused only while the comic folder's modified time still matches, and for at most 60 s. The Refresh button clears the caches and lists again.
- A modified time less than 1 s old, or in the future, is never trusted and never stored: the kernel stamps it from a coarse clock, so a second change in the same tick keeps the same time (git's racily clean rule).
- `watch_library` watches the library folder recursively. A burst is reported after 0.8 s of quiet, at the latest every 3 s, clears the listing cache and the changed comics' chapter discovery, and says what changed. The watch moves when `library_source_input` changes, on a thread of its own: starting it walks the whole library on Linux, and neither a setting nor an import may wait for that. Network shares and some FUSE mounts send no events, so the Refresh button stays.

### ComicInfo.xml

- Read during a scan, when a comic's page opens (in the background, every visit) and on Refresh. Only sources whose modified time changed are read again, one small read each, outside the database lock. Metadata never fails a scan or blocks reading.
- `refresh_comic_info` also relinks a comic or chapter that was renamed; it answers true then, and the app reloads progress and marks too.
- `comic_info` keeps one row per source (comic folder or chapter, all NULL for "none"); `comic_meta` keeps what a comic shows: its own ComicInfo.xml, else the first chapter's, field by field.
- A chapter whose file name is only a number ("012", "12.5") and whose ComicInfo.xml has a Title is listed as "Ch. 12 — <Title>" (`chapter_display_title`), in the chapter list, the reader's title and History alike. Other names stay as they are.

### Continue, History And Marking

- "Continue", the highlighted chapter row and the chapter list's scroll position all go through one rule, `resume_chapter`. Do not give one of them its own: when they disagree, Continue appears to jump to an old half-read chapter.
- The rule is the chapter last read: last opened in this session, else the most recently written progress (same-second ties go to the later chapter), finished or not. Never skip ahead to "the next unread chapter", and ignore half-read chapters older than the last one.
- Marking chapters read or unread (`set_chapters_read`) never changes what Continue and History follow. A chapter without progress gets a row with `updated_at = 0`, which both skip; a chapter with progress keeps its time. Marking unread removes `updated_at = 0` rows and rewinds read ones to page 1 without touching their time. Only "Reset Progress" (`reset_comic_progress`, after a confirmation) removes a comic's progress and its history entry.
- `list_reading_history` returns exactly one row per comic, picked by `updated_at DESC, chapter_index DESC`. `updated_at` has second resolution and the reader writes two chapters at once when it scrolls from one into the next, so never rely on timestamps alone to order chapters.

### Deleting

- Deleting moves files to the system's trash (`platform/trash.rs`), always behind a confirmation. Nothing is ever deleted for good, not even where there is no trash: then the files stay and the app says why.
- The core gets that step handed in (`delete_comic`, `delete_chapters` in `comic/deletion.rs`). It forgets progress, bookmarks and favorites only once the file is gone, and only if no other library folder has the comic.
- A chapter under the comic's own path (loose pages, a comic that is one archive) is never deleted as a chapter: it would take the whole comic. The app does not offer it and the core refuses it.
- The app's tests must not touch anybody's trash: there `move_to_trash` deletes their temporary files. The system's own is tested on CI only.

### Comic Identity

- The database names comics and chapters by keys, paths relative to the library folder (`db/keys.rs`; `PRAGMA user_version` 1), so a library can change drive, PC or OS and backups stay useful. The public API keeps taking and returning absolute paths; convert at the core's boundary with `library_root` and `LibraryRoot::{key_of, path_of}`, and never compare a stored path with an absolute one. Raw SQL in tests has to use keys.
- `db/key_migration.rs` changes a 2.x database once, in one transaction, after copying it to `comicrd.db.before-keys`; 2.x cannot read the result.
- A comic folder or chapter file that was renamed is relinked (`comic/relink.rs`) only when exactly one missing candidate is a strong match and every library folder can be read.
- Optimize purges a comic only when its own folder is available and no available folder has its key. A scan takes each comic once, from the folder in use first.
- An import is migrated in a file next to the database and only then renamed into place; it restarts the library watch. An import or a change of `library_source_input` clears the page cache, whose sources and sessions remember absolute paths.

## Pages And Archives

- The page list of a chapter is known up front, with every page's size; picture bytes are read only for the page that is needed. Never load all pages of a chapter into memory.
- Pages sort naturally (`2.png` before `10.png`). A folder chapter may nest pages up to three levels deep. Hidden and system entries (dotfiles, `__MACOSX`, `thumbs.db`, `desktop.ini`) are ignored.
- **Page list storage.** The list is stored in the database (`chapter_pages`). It is served from there while the source looks the same, an archive by modified time and size (one `stat`), a folder by a fingerprint of every page's path, size and modified time, and then no archive is opened and nothing is extracted. Only names and sizes are stored.
- **ZIP/CBZ**: entries are listed up front, a page is read from its entry.
- **RAR/CBR, 7Z/CB7, TAR/CBT**: extracted once into a session folder (`<app-data>/rar-sessions/chapter-<id>`), at most two at a time; everything after that reads from disk. 7z and tar go to disk in one pass, because solid 7z blocks and tar only read front to back. Do not load archive entries into memory instead.
- A chapter is extracted by one request at a time: two used to extract into the same folder, and the one that finished second deleted it. Removing a session folder waits for a running extraction of that chapter and leaves the folder alone when a session was registered meanwhile.
- Session folders are deleted when the chapter is released or leaves the page source cache, and all of them at startup.
- Opening a chapter visits every chapter of its comic, so keep that free of per-page work: discovery only looks whether a folder has images, and a chapter whose modified time still matches keeps its stored size. Scans refresh sizes.
- The workspace optimises dependencies in the dev profile (`[profile.dev.package."*"]`): unoptimised image decoding took ~9 s for one JPEG page.

## App

- Never call the core on the UI thread. Work goes through `services/`: a read lane, one ordered write lane, and a bounded decode lane with its own dispatcher. That includes starting the library watch: on Linux it walks the whole library first, and once kept the window from opening for 0.7 s. Nothing the user waits for may queue behind decodes.
- Whoever changes something in the core through `Backend` gets the events that make other pages reload (`services/events.rs`); do not reload another feature by hand.
- Never change the scroll position inside `render`.
- The window remembers its size and whether it was maximised (`platform/window_state.rs`, saved on close through `on_window_should_close`, and through `on_app_quit` when the system ends the app). A full-screen or minimised window no longer says it was maximised; `LastSeen` does. On Windows one snapped to an edge is reported with the place it had before, so where it is seen is what counts (`reported`). Two things GPUI Fast does on Linux that the code works around: a window asked to open maximised opens plain, so it is maximised after its first frame unless the system already did it; and under Wayland with a fractional scale a display reports itself at the next whole scale (960x540 for a 1536x864 one), so a display's size must never be used to cut a window down. `--bench` always opens the 1280x720 window the budgets were measured with.
- A fix for one OS must not change behaviour on another: keep it inside `platform/`, and it has to pass the tests and the bench on Linux. CI (`.github/workflows/rust-app.yml`) runs the checks on all three systems.
- Graphics: the app draws through the system's native API, Vulkan on Linux, Direct3D 11 on Windows, Metal on macOS, never OpenGL by choice. GPUI Fast falls back to OpenGL by itself on a Linux machine without Vulkan; the app logs the GPU it got and warns when that happens, and the bench refuses to measure anything but Vulkan.
- SIMD: the decode and resize libraries pick AVX2, SSE4.1 or NEON at run time. Do not compile with mandatory target features, and hand-write SIMD only for a measured hot spot the libraries do not cover, always with a fallback.

### Reader

- The reader's rules (layout, anchor, chaining, keep window, progress) belong in `comicrd_reader` as pure functions with tests, not in views.
- Scrolling across a chapter boundary never navigates, reloads or resets the position. The prev/next buttons and keys jump inside the strip when the target is already in it.
- The chapter in the middle of the screen is the active one; title, page bar, marks and progress follow it at once. Entering the next chapter writes the previous one as read and the new one immediately, even if a fast scroll skipped its last page.
- On close only the active chapter is written, exactly once. The chapter a session was opened at is not necessarily the one being read: writing that one on close once sent Continue back to a chapter read days earlier.
- Closing changes the page first and never waits for a save or a decode.
- Tiles are shown as they get decoded, never only once the page is done: pages of 15,000 rows are common, and decoding one as a whole showed as a grey box. A jump keeps the old pictures on screen until the new ones are there, for 300 ms at the most (`LINGER`).
- There is one unlimited-scroll switch, for both directions. A neighbour that cannot be read is not retried by itself; the strip ends with a notice that says why, and a chapter opened by itself says the same. Reading never just stops.
- The wheel and the keys scroll smoothly through `comicrd_reader::Glide`, which keeps its speed when more is added on the way; a trackpad (`ScrollDelta::Pixels`) moves the page at once. Do not smooth the trackpad: the page would lag behind the finger.
- The scrollbar spans only the chapter in view and behaves like a stock one: a click on the track scrolls a screen towards it, and pressing the thumb only grabs it. Moving the page to the pointer on press made it jump.
- The Mark button shows an amber dot while some of its three toggles (page bookmark, chapter bookmark, favorite) are on, with its icon in amber as well if the chapter is bookmarked, and is solid amber without the dot once all three are.
- The Graphite style has controls of its own (`features/reader/graphite/`) over the same session and strip. Its extras, the chapter list, automatic scrolling, dimmed pages and more keys, belong to that style only. Automatic scrolling moves the strip the way the wheel does, never by setting a position, so progress and chaining stay one code path.
- Memory: what is kept is counted in screens and capped (`comicrd_reader/src/window.rs`, `docs/technical.md` › Memory). Do not raise the caps, keep more page sources or widen the window without the user's word.
- A change to the reader or the image pipeline has to pass `cargo run -p xtask -- bench --comic <dir> --chapter <file>` on an idle machine; the budgets are in `xtask/src/bench/budgets.rs`. Never measure while anything else builds or runs tests.

### Design System

- Feature code uses the tokens, palette and components of `comicrd_ui`: no colour codes or sizes of its own.
- There are two styles, `Soft` (the default) and `Graphite`, each in light and dark. They share every page and its layout; what differs is written in place as `pick(soft, graphite)`. A change to a component has to look right in both, and a change meant for one must leave the pictures of the other as they are.
- Shadows come from `comicrd_ui::shadow` (GPUI's blur is a standard deviation, not a CSS radius), icons need `comicrd_ui::Assets`, and faded controls use `palette.disabled(color)`, because opacity applies to each shape.
- Build it through its example or tests (`cargo build -p comicrd_ui --example gallery`): the bare library has other features and recompiles GPUI.
- To look at a screen, use `cargo run -p xtask -- shot --out FILE --title ComicRD -- target/debug/comicrd --data-dir DIR --page library` (also `--comic DIR`, `--chapter PATH`). It runs in an invisible session; never open windows on the user's desktop. Components are looked at with `target/debug/examples/gallery` the same way.
- The pictures in `docs/screenshots` are drawn by a test (`src/tests/pictures.rs`), in memory and on any system: `cargo test -p comicrd_app pictures -- --ignored`. Run it when a screen they show has changed, and look at the result.
- Every text exists in English and Indonesian (`i18n/en.rs`, `i18n/id.rs`).

## Testing

Core integration tests, in `crates/comicrd_core/tests/`, are split by concern: `library_source`, `library_listing`, `scan`, `chapters`, `comic_info`, `deletion`, `reader_flow`, `image_pipeline`, `cache`, `page_list_cache`, `rar_session`, `bookmarks`, `marking`, `history`, `resume`, `watch`, `migrations`, `library_keys`, `relink`, `backup`, `optimize`. `real_database.rs` is ignored by default and checks a copy of a real database (`COMICRD_TEST_DB`). Unit tests are inline in the source files.

- A test of the listing must scan first if it expects counts; without a scan it expects `0/0/0`.
- Test the path the app uses, not a helper only tests call.
- The app's stores and views are tested against the real core and a small library on disk (`crates/comicrd_app/src/tests/`, `support::Library`), never a fake backend. `tests/app.rs` drives the whole window with clicks and keys; `window.simulate_next_frame` runs what waits for a frame. Import from `gpui_kit` by name in test modules: `*` brings in GPUI's own `test` attribute.
- A test for reader progress must run the whole flow the user does (open at one chapter, read on through the strip, close) and check what was actually written. Tests that only checked the state mid-reading passed while the reader overwrote the wrong chapter on every close.
- Use the smallest reliable verification for a change, but do not claim success without fresh evidence.

## Updates, Packages, Releases

- Updates (`services/update/`): on Windows the app looks for a new release every time it starts and announces it with a system notification; elsewhere only the button in the settings looks. Every network step has a limit (10 s for the check in all, 30 s of silence for a download), and no network is not an error to show at start.
- Only a Windows copy installed by the Inno installer updates itself; the portable zip, Linux and macOS have the browser download the file for their system (`platform::install::package_suffix`). Never run an installer whose bytes did not match the release asset's published SHA-256.
- The notification offers the update and "Ignore", which is stored (`ignored_release`): that version is not announced again, the next one is, and looking by hand finds both. Pressing the notification itself leads to the update in the settings, not to the top of the page.
- Installing closes the app through the window's normal close path, never `exit()`, so progress is saved; the installer reopens the app through the `/RELAUNCH=1` entry in `packaging/windows/comicrd.iss`. Keep the two in step. The script needs Inno Setup 7.1.1 or later.
- A font, icon set or C library that comes in without a crate is added to the list in `xtask/src/licenses.rs`, so its terms and version are in `THIRD-PARTY-LICENSES.txt`. Crates get there by themselves.
- The installer keeps the `AppId` of 2.x and deletes the files 2.x installed, by name.
- The version is the one in `crates/comicrd_app/Cargo.toml`. Set it, commit, and tag that commit `v<version>`; `rust-app.yml` refuses a tag that says something else, and one with a suffix (`v3.0.0-beta.1`) becomes a pre-release that stays out of the AUR. What users have to know before updating goes into `.github/release-notes/v<version>.md`, which ends up above the list of changes. Then set it back to `<next version>-dev`.
- `comicrd_core`, `comicrd_reader`, `comicrd_ui` and `xtask` have versions of their own, never below 1.0.0. Before a release, raise the version of each one that changed since the last tag (`git diff --stat v<last> -- crates/<name>`): the patch number for a fix, the minor one for something new, the major one when its callers had to change.
- The version also picks the data folder (`platform/paths.rs`): one that ends in `-dev` keeps its own, every other takes over the folder of 2.x and changes its database for good. Start such a build with `--data-dir` when trying things out.

## Website

`site/` is the GitHub Pages landing page (static HTML/CSS/JS, no framework, no build step; details in `docs/technical.md` › Website).

- Never write a version number, file name or release link into the page. `main.js` reads the latest release from the GitHub API on every visit; the static fallback links point at `/releases/latest`.
- Every visible string exists in English (`index.html`) and Indonesian (the `ID` table in `main.js`); change both together.
- The page has the two styles of the app, Soft and Graphite. Colours and corners are variables in `styles.css`, set for both; a picture of the app is there in both (`only-soft`, `only-graphite`).

## Parallel Work

Tasks that do not depend on each other go to subagents, one track per crate so that no two agents edit the same files. Extra tracks build in their own `CARGO_TARGET_DIR` (`target/track-<name>`) with limited jobs; the main one belongs to the app track. Do not duplicate heavy builds, and check a subagent's result (rerun its tests, read the code) before counting its task done.

## Git

Do not commit automatically. Commit only when the user explicitly asks for it. Before committing, run `git status --short` and `cargo run -p xtask -- check`.
