# ComicRD Technical Notes

Developer documentation. The user-facing summary is in `README.md`; the rules to
follow when changing the code are in `AGENTS.md`.

- [Requirements](#requirements)
- [Run, Check, Measure](#run-check-measure)
- [Repository Layout](#repository-layout)
- [Architecture](#architecture)
- [Threads](#threads)
- [Library And Data](#library-and-data)
- [Comic Identity And Backups](#comic-identity-and-backups)
- [Reader](#reader)
- [Memory](#memory)
- [Graphics](#graphics)
- [Design System](#design-system)
- [Tests](#tests)
- [Packages](#packages)
- [Updates](#updates)
- [Continuous Integration And Releases](#continuous-integration-and-releases)
- [Website](#website)
- [Benchmarks](#benchmarks)

## Requirements

The current stable Rust (the workspace's `rust-version`) and dav1d, which
decodes AVIF pages and is found through `pkg-config`.

### Linux

Arch and CachyOS:

```bash
sudo pacman -S --needed base-devel clang pkgconf dav1d fontconfig freetype2 libxcb libxkbcommon libxkbcommon-x11 vulkan-icd-loader wayland
```

Debian and Ubuntu:

```bash
sudo apt install build-essential clang pkg-config libdav1d-dev libfontconfig-dev libfreetype-dev libxcb1-dev libxcb-xkb-dev libxkbcommon-dev libxkbcommon-x11-dev
```

Wayland and Vulkan are only loaded at run time; drawing needs a Vulkan driver.

### Windows

Visual Studio 2022 or its Build Tools with the "Desktop development with C++"
workload, plus dav1d. `scripts/setup-dav1d.ps1` builds dav1d 1.5.5 into
`%LOCALAPPDATA%\dav1d` and sets `PKG_CONFIG_PATH` for the user. By hand, either
with vcpkg:

```powershell
scoop install vcpkg pkg-config
vcpkg install dav1d:x64-windows
setx PKG_CONFIG_PATH "$env:VCPKG_ROOT\installed\x64-windows\lib\pkgconfig"
```

or with meson:

```powershell
scoop install meson nasm
git clone --depth 1 --branch 1.5.5 https://code.videolan.org/videolan/dav1d.git C:\Users\<you>\dav1d-build
cd C:\Users\<you>\dav1d-build
meson setup build --prefix=C:/Users/<you>/dav1d-install --default-library=static -Denable_tools=false -Denable_tests=false -Denable_docs=false
meson compile -C build
meson install -C build
setx PKG_CONFIG_PATH "C:\Users\<you>\dav1d-install\lib\pkgconfig"
```

`setx` only reaches terminals opened afterwards, and Git for Windows can
overwrite `PKG_CONFIG_PATH` when it starts. A local `.cargo/config.toml` always
applies:

```toml
[env]
PKG_CONFIG_PATH = { value = "C:/Users/<you>/dav1d-install/lib/pkgconfig", force = true }
```

It is in `.gitignore` and must stay out of the repository: `[env]` cannot be
limited to one system, so it would break the build on Linux and macOS.

The installer needs [Inno Setup](https://jrsoftware.org/isinfo.php) 7.1.1 or
later on the `PATH` (`scoop install inno-setup`).

### macOS

```bash
brew install dav1d pkg-config
```

## Run, Check, Measure

```bash
cargo run -p comicrd_app --profile perf -- --library /path/to/library
cargo test                         # core and reader
cargo run -p xtask -- check        # formatting, clippy, tests, layering rules
cargo run -p xtask -- package      # what a release offers for this system
cargo run -p xtask -- bench --comic /path/to/comic --chapter /path/to/comic/chapter.cbz
cargo run -p xtask -- shot --out library.png --title ComicRD -- target/debug/comicrd --page library
```

- A bare `cargo build` or `cargo test` covers `comicrd_core` and
  `comicrd_reader`. The app and its UI crate pull in GPUI, about 800 crates, and
  are built by name.
- `--help` lists the app's options: a page, comic or chapter to start on, another
  data folder, the benchmark.
- `shot` photographs a window without showing it on the desktop (Linux with
  KWin).
- `cargo test -p comicrd_app pictures -- --ignored` draws `docs/screenshots` anew:
  the real app on a sample library, rendered to memory on any system.
- Data lives in the folder 2.x used: `%APPDATA%\Andrizan\ComicRD` (Windows),
  `com.andrizan.comicrd` under `$XDG_DATA_HOME` or `~/.local/share` (Linux) and
  under `~/Library/Application Support` (macOS). It holds the database, covers,
  the last library listing, extracted archives and logs. A version that ends in `-dev` uses
  `comicrd-gpui-prototype` instead, so that trying it never changes the database
  of an installed 2.x (`platform/paths.rs`).

| Profile | For | Settings |
| --- | --- | --- |
| `dev` | writing and testing | dependencies optimised, because unoptimised image decoding takes seconds per page |
| `perf` | running and measuring | thin LTO, 16 codegen units; links in about three minutes |
| `release` | shipping | fat LTO, one codegen unit, stripped |

## Repository Layout

```text
comicRD/
├── crates/
│   ├── comicrd_core/     # data, archives, images; no UI
│   ├── comicrd_reader/   # the reader's rules: plain logic, no dependencies, no IO
│   ├── comicrd_ui/       # design system: tokens, theme, fonts, components
│   └── comicrd_app/      # the app: shell, features, services, platform
├── xtask/                # check, bench, package, shot
├── packaging/            # icons, Inno Setup script, .desktop file, Info.plist
├── scripts/              # icon rendering, dav1d on Windows
├── site/                 # GitHub Pages landing page
├── docs/                 # this file and the screenshots
└── .github/              # workflows and composite actions
```

`scripts/generate-icons.sh` renders every icon in `packaging/` from
`packaging/icon.svg`.

## Architecture

One process in one language: the UI is [GPUI Kit](https://github.com/longbridge/gpui-kit)
on the GPUI Fast engine, and it calls the core directly.

```text
┌────────────────────────────────────────────────────────────────┐
│ comicrd_app (binary)  shell · features · services · platform   │
└───────┬───────────────────┬───────────────────┬────────────────┘
┌───────▼───────┐   ┌───────▼────────┐   ┌──────▼─────────────────┐
│ comicrd_ui    │   │ comicrd_reader │   │ comicrd_core           │
└───────┬───────┘   └────────────────┘   └────────────────────────┘
     gpui-kit
```

| Crate | May depend on | May not |
| --- | --- | --- |
| `comicrd_core` | data and image crates | GPUI, the other crates here |
| `comicrd_reader` | `std` only, for its tests too | everything else |
| `comicrd_ui` | `gpui-kit` | the core, the app's state |
| `comicrd_app` | all three | |

Cargo enforces these; `xtask check` enforces the rules inside the app: features
never import each other, only `services/` names `comicrd_core`, and OS-specific
code lives in `platform/` only.

### comicrd_core

```text
src/
├── lib.rs           # ComicRdCore: opening it, and what the modules share
├── model.rs         # the types it hands out
├── db/              # schema, keys, the change from absolute paths to keys
├── library/         # listing (and the last one), scan, source, watch
├── comic/           # chapters, ComicInfo.xml, renames, resume, marking, deleting
├── reading/         # page lists, progress, history, bookmarks, favorites
├── archive/         # folder, zip, rar, 7z, tar, extraction sessions, natural sort
├── imaging/         # probe, decode, resize, page, cover
├── maintenance/     # backup, optimize
└── settings.rs
```

`ComicRdCore` is the way in. Every module adds the calls of its own subject to it
and keeps the SQL for them next to it.

### comicrd_reader

A state machine that runs nothing itself: `Engine::handle(Input)` returns
`Command`s, and the app carries them out. That keeps every reading rule testable
without a window or a disk.

```text
src/
├── engine.rs        # Input -> Vec<Command>
├── layout.rs        # where chapters, pages and tiles are; finding a position
├── sizing.rs        # how wide and tall a page is drawn
├── tiles.rs         # how a page is cut
├── anchor.rs        # keeping the reading position across layout changes
├── strip.rs         # the chain of chapters: append, insert, trim, load
├── window.rs        # which tiles are kept
├── schedule.rs      # which page is decoded next
├── progress.rs      # the active chapter and page, what is saved and when
├── auto_scroll.rs   # whole rows to scroll by itself, from a speed and a time
├── glide.rs         # a smooth scroll that keeps its speed when more is added
└── model.rs
```

### comicrd_app

```text
src/
├── bootstrap.rs     # start order: data folder, core, settings, theme, window
├── nav.rs           # routes and the way back
├── deletion.rs      # asking before something goes to the trash, for any page
├── shell/           # window, sidebar, which page is shown
├── features/        # library (also History and Favorites), comic, reader, settings
├── services/        # backend, lanes, events, query, tiles, covers, animation, watch, update
├── prefs/           # the settings, typed
├── i18n/            # English and Indonesian
├── platform/        # graphics, install, log, memory, notify, open, paths, trash, window_state
├── bench/           # --bench
└── tests/           # the app on the real core and a small library on disk
```

Every feature has the same shape: `store.rs` holds state and intents, `view.rs`
renders, and the other files are parts of the display.

```text
 input ──► View ──(intent)─► Store ──(async)──► Backend ──► ComicRdCore
            ▲                 │  ▲                │
            └──── notify ─────┘  └── AppEvent ◄───┘
```

- A view renders from a store and sends intents. It never touches the core.
- `Backend` (`services/backend.rs`) is the only door to the core. It picks the
  lane the work runs in and announces what a change made stale.
- `Query<T>` holds data that loads: the old value stays on screen while the new
  one is fetched, and a newer request replaces a running one.
- A text is a field of `struct Strings`, so one without a translation does not
  compile.

| Event | Sent after | Who reloads |
| --- | --- | --- |
| `LibraryChanged { listing, comics }` | a change on disk, a scan, another folder, an imported backup, Optimize, deleting | the library if `listing`; the pages of `comics` |
| `ProgressChanged { comic }` | reading, marking as read, resetting, deleting | the library, that comic's page |
| `MarksChanged { comic }` | bookmarks, favorites, deleting | the library, that comic's page |
| `PrefsChanged(key)` | a setting, an imported backup | theme, language, reader |
| `ScanChanged` | a scan starting, moving on, ending | sidebar, settings |

The library's state lives as long as the app. The last three comic pages are
kept, so going back shows them at once. A reading session lives while the reader
is open. Only the page on screen has a view.

The window remembers its size and whether it was maximised
(`platform/window_state.rs`). In full screen or minimised it no longer says that
it was, so `LastSeen` follows its state meanwhile. Windows reports a window
snapped to an edge with the place it had before, so there the place it is seen
at is stored. The state and the page being
read are also stored when the system ends the app without closing its window
(`quit_with_the_window`). On Linux a window asked to open maximised opens
plain, so it is maximised after its first frame; and with a fractional scale
Wayland reports a display smaller than it is, so a display's size is never used
to cut the window down.

## Threads

| Lane | Work | Limit |
| --- | --- | --- |
| UI | rendering, input, state | no IO, never waits for the core |
| Read | listings, page lists, a chapter's context | high priority |
| Write | progress, marks, settings | one ordered queue, flushed when the window closes |
| Decode | pages and covers | at most `clamp(cores - 2, 1, 4)` pages and two covers at once |

They run on GPUI's thread pool, and decodes never take all of it. Nothing the
user waits for can queue behind a decode: neither the next chapter's page list
during a fast scroll, nor saving progress when the reader closes. Page jobs are
not queued at all; the next one is picked when a worker becomes free, so closing
the reader leaves nothing behind.

## Library And Data

**The filesystem says which comics exist.** The listing reads the library folder
one level deep: every folder or archive in it is one comic. Subfolders are never
opened for it. The entries are cached for 30 seconds or until a change on disk is
noticed.

The last listing is also kept in `library-list.json` next to the database. When
the app starts, the page shows it, with the progress of now, until the disk has
answered: a large library on a hard disk that was just switched on takes about
two seconds to list. The file is written only when the listing changed and may be
deleted at any time.

**The database keeps what was learned and read**: chapters, progress, bookmarks,
favorites, history, settings. A comic that was never scanned or opened is listed
with zero counts. A scan walks everything and stores it; opening a comic
discovers its chapters on demand. A comic that is an archive is one chapter.

**The library folder is watched** (`notify`). A burst of changes is reported after
0.8 s of quiet, at the latest every 3 s, and the pages concerned reload. Network
shares and some FUSE mounts send no events, which is what the Refresh button is
for. On Linux starting the watch means walking every folder, so when the library
folder changes or a backup is imported it starts in the background, and nothing
waits for it. The entries of the folder are noted before and compared after, so a
comic that came or went meanwhile is reported too.

A comic's chapter list is reused only while the folder's modified time still
matches, for at most 60 s. A modified time younger than 1 s is never trusted: a
second change in the same clock tick would not show.

**Loose pages.** Images that lie loose in a comic's folder are its "Chapter 1",
without those of the folders beside them, which are chapters of their own. One
with the word `cover`, `folder`, `poster`, `thumb` or `thumbnail` in its name is
shown as the comic's cover instead of being a chapter; only a comic that has
nothing else keeps it as one, so that it can be looked at.

2.x made a chapter of a cover too, and gave "Chapter 1" the pages of every folder
in the comic, so that they were read twice. That is put right when the comic is
scanned, visited or opened: the place and the marked pages move to the chapters
they belong to, and a chapter that was only a cover goes.

**Read counts** on the library's cards and the comic's page are of finished
chapters. One that was only begun makes the comic "Reading", nothing more.

**Chapters** are sorted naturally by their name without the extension: `06.5`
comes after `06` and before `07`, `10` after `9`, whatever the archive type.

**ComicInfo.xml** is read from the comic folder and from chapters, during a scan,
when a comic's page opens and on Refresh, and only where the modified time
changed. `comic_info` has one row per source; `comic_meta` has what a comic
shows: its own file, else the first chapter's, field by field. A chapter whose
file name is only a number is listed with the title from its ComicInfo.xml
("Ch. 12 — Title").

**Continue** goes to the chapter last read: the last one opened in this session,
else the one with the newest progress, finished or not. Marking chapters as read
or unread never changes that, nor the history.

**Optimize Data** removes comics, chapters, progress, marks and covers whose files
are gone, then shrinks the database. A library folder that is not available, an
unplugged drive for example, is skipped, so its data stays.

### Formats

| Chapter | Listing its pages | Reading a page |
| --- | --- | --- |
| Folder | up to three levels deep | the file |
| ZIP, CBZ | the archive's directory | that entry |
| RAR, CBR, 7Z, CB7, TAR, CBT | extracted once, 7z and tar in a single pass | the extracted file |

- Hidden and system entries (`__MACOSX`, `thumbs.db`, `desktop.ini`, dotfiles) are
  ignored, and pages are sorted naturally (`2.png` before `10.png`).
- Extraction goes to `rar-sessions/chapter-<id>` in the data folder, one request
  at a time per chapter and at most two chapters at once. A session is deleted
  when its chapter is let go; what a crash left behind goes at the next start.
- The page list, with every page's size, is stored in the database
  (`chapter_pages`) and served from there while the source looks the same: an
  archive by its modified time and size, a folder by a fingerprint of its files.
  Opening a chapter again then opens no archive. On a hard disk that saves dozens
  of seeks.
- Covers are cut to shape from the first page, so a very tall page does not become
  a thin strip. They are kept as JPEG in `thumbnails/`, up to 200 MB.

## Comic Identity And Backups

A comic or chapter is known by its **key**: its path relative to the library
folder, with `/` between the parts, such as `Comic Title/Chapter 12.cbz`. The only
absolute path stored is the library folder itself, so a library can move to
another drive, PC or system, and backups stay useful. The core's public API takes
and returns absolute paths and converts at its boundary (`db/keys.rs`).

- A database of 2.x, which stored absolute paths, is migrated once when it is
  opened, in one transaction, after a copy was made (`comicrd.db.before-keys`).
  2.x cannot read the result.
- An imported backup is migrated in a file next to the database and only then
  renamed into place; the old database stays as `comicrd.db.pre-import-<time>`. A
  broken backup never touches the one in use.
- **Renamed comics and chapters** find their data again. When a comic is unknown
  and one in the database is gone, their files are compared by name and size.
  Only a strong match counts, only when there is exactly one candidate, and only
  when every library folder can be read. A comic with a single chapter is never
  matched.
- Comics with the same name in two library folders are the same comic. A scan
  takes each once, from the folder in use first.
- macOS can store accented letters in another Unicode form than other systems, so
  such names may not match after moving a library between them.

## Reader

The reader shows one strip of pages. With unlimited scroll the neighbouring
chapters are chained into it, and reading on never reloads anything.

**Geometry.** Vertical sizes are whole device pixels. Each chapter has the prefix
sums of its page heights and the strip has where each chapter starts, so finding
the page at a position is two binary searches. A page is cut into tiles of at most
1,024 rows; a last piece under 256 rows joins the one before it. Pages of unknown
size get a 900x1300 box.

**Anchor.** The reading position is a chapter, a page and a fraction of it.
Whatever changes the layout (zoom, window size, another display, a chapter
inserted or removed above) restores the position from the anchor in the same
frame.

**Chaining.** A neighbour's page list is loaded once the viewport is within three
screens of that end, or passes the middle of the last chapter. One that cannot be
read is not tried again by itself: the strip ends there with a notice
(`ItemKind::Stop`, drawn by `features/reader/unreadable.rs`) that says which
chapter it is and why, and leads to the one after it. When nothing in the chapter
is a page, the reason names the kinds of files it holds instead
(`chapter_file_kinds`). A chapter more than eight screens away is dropped from
the strip: GPUI's positions are `f32` and lose whole pixels in strips of millions
of rows.

**From file to screen.** One job per page: read, decode once, shrink once to the
exact size on screen, cut into tiles. A page is never enlarged on the CPU; the GPU
does that. Animated pages keep moving.

A JPEG, WebP or PNG hands its tiles out while it is being decoded, and each is
shown at once (`Input::TilesReady`). Pages of 800x15000 are common, and only this
keeps their beginning from waiting for their end. A page that has to be shrunk is
shrunk tile by tile, each from its own rows and the few around it that the filter
reaches, so that the tiles meet without a seam. WebP is decoded by libwebp, which
gives the same pixels as the decoder of the `image` crate in a third of the time.

Two kinds of pages still come as a whole: AVIF, because dav1d has no rows to give
before the picture is done, and progressive JPEG, whose first scan covers the
whole page. The time until the tiles of an 800x14950 page are there, on the laptop
below, in ms:

| | First tile | Whole page | First tile, shrunk | Whole page, shrunk |
| --- | --- | --- | --- | --- |
| JPEG | 5 | 46 | 12 | 111 |
| WebP | 11 | 140 | 17 | 193 |
| PNG | 12 | 120 | 20 | 177 |
| AVIF | 148 | 151 | 217 | 220 |
| JPEG, progressive | 175 | 177 | 227 | 229 |

**Jumps.** A jump (the page buttons, a page in the bar, the start or end of a
chapter) usually leads to pages that still have to be decoded. What was on screen
stays there until they are, for 300 ms at the most, so that no empty boxes flash
up. Position, bar and progress are the new ones at once.

**Which page next.** Visible pages first, then the nearest in the direction of
scrolling, then those behind. There is never a second job for the same page.

**Painting.** `features/reader/strip.rs` paints the tiles at the device pixels the
engine worked out, without a list element. Tiles one screen outside the viewport
are painted too, clipped away, so they are on the GPU before they scroll in. The
scroll position never changes inside `render`.

**Progress.** The chapter in the middle of the screen is the active one. Moving
into the next chapter saves the previous one as read and the new one as started,
at once. Within a chapter the last page is saved after 450 ms of quiet. Closing
saves only the active chapter, once, and does not wait for it.

**Smooth scrolling.** The wheel takes 0.18 s for a notch and the keys 0.26 s for
theirs (`glide.rs`). What comes in on the way is added to where the scroll is
heading and goes on at the speed it has: starting the movement anew for every notch
made the speed swing by 45% at 15 notches a second. A trackpad sends pixels, not
notches, and moves the page at once, so that it stays under the finger.

**Two sets of controls.** Both styles draw the same strip with the same session,
engine and progress; only what lies over the pages differs. `features/reader/`
holds what both use (session, strip, marks, sliders) and the bars of Soft,
`features/reader/graphite/` the controls of Graphite: groups in the corners, a
rail on the left edge with one segment per page (cyan is read, amber is
bookmarked, a click goes there), and panels. Its controls come back when the
pointer nears any place they stand at, also when it was there already as scrolling
sent them away and then moves by 8 px. Graphite also has

- a chapter list. It is loaded when it opens, centred on the chapter being read.
  A chapter in the strip is reached inside it, any other one is opened anew;
- automatic scrolling at 30 to 600 px a second. It moves the strip through the
  same path as the wheel, so chaining and progress work as usual, and the wheel
  still works meanwhile. It stops at the end of the last chapter (of any chapter
  without unlimited scroll), when a panel opens and when the reader closes. After
  a long frame it goes on from where it is instead of catching up;
- dimmed pages, painted as black over the pages only;
- the keys W, S, [, ], P, L, X, F, H and ?, listed in a panel of their own. They
  are bound to the key context `Reader && Graphite`, so Soft does not have them.

SIMD comes from the decode and resize libraries (zune-jpeg, libwebp,
fast_image_resize), which choose AVX2, SSE4.1 or NEON at run time (libwebp uses
SSE2 or NEON, which every processor of its kind has); the app is not compiled for one of
them. Without it decoding takes 1.6 times and resizing 3 times as long.

## Memory

What the reader keeps is counted in screens: the pixels of one viewport height at
the page's width.

| | Kept |
| --- | --- |
| At rest | the viewport and 1.5 screens on each side |
| Scrolling | ahead as far as the strip moves in 0.2 s, at least 1.5 screens; one screen behind |
| Limit | 8 screens in all |

The limit holds at any zoom and window size. A page taller than the limit is
decoded two or three times instead of once, because the part already read has to
go first. GPUI keeps a copy of every picture in memory next to the one on the GPU.

Besides that: covers up to 48 MB, animated pages up to 64 MB, and at most two open
page sources. On Linux glibc is told to return large buffers at once
(`platform/memory.rs`); without that, scrolling kept about 170 MB more.

## Graphics

| System | API |
| --- | --- |
| Linux | Vulkan |
| Windows | Direct3D 11, text through DirectWrite |
| macOS | Metal; not tried on a real Mac yet |

GPUI Fast chooses these. On a Linux machine without a Vulkan driver it falls back
to OpenGL so that the window can show at all. The app logs the GPU it got and
warns when that happens, and the bench refuses to measure anything but Vulkan
there.

## Design System

There are two styles, chosen in the settings, and each has a light and a dark
theme. The pages are laid out the same in both; the shape of the components, the
colours and the reader's controls differ.

| | Soft (default) | Graphite |
| --- | --- | --- |
| Ground | lavender-cream, white cards | neutral grey, flat cards |
| Corners | 12 to 28 | 2 to 8 |
| Shadows | tinted, soft | only under what floats |
| Accent | violet | cyan in the dark, blue in the light |
| Chapter list | cards | lines of 44 px |

In both the accent is for what is active and amber for marks, the text is Plus
Jakarta Sans and the icons are Lucide's. Folder paths are in Ioskeley Mono NL, one
weight of it, and in Graphite counts, dates and page numbers too. Both fonts are
under the OFL and built into the binary.

- `palette.rs`, `tokens.rs` and `typography.rs` hold every colour, size and text
  style. Feature code uses no others.
- `style.rs` holds the style in use. Where the two differ, the code says both
  values side by side: `pick(soft, graphite)`. The style is one value per thread,
  because the builders of components ask for sizes where there is no `App`;
  `set_style` changes it and draws the window again.
- `components/` has one file per component. The Kit's own (dialog, menu, tooltip,
  input, notification) follow the same theme.
- `shadow.rs` converts shadows: the design gives a CSS blur radius, GPUI expects a
  standard deviation.
- The reader's controls have a dark palette of their own, so pages look the same
  in both themes.
- `cargo run -p comicrd_ui --example gallery` shows every component in both themes,
  with `-- --graphite` in the Graphite style.

## Tests

| What | Where |
| --- | --- |
| Data, archives, images, migrations | `crates/comicrd_core/tests/`, one file per concern |
| The reader's rules, with invariants and whole reading sessions | `crates/comicrd_reader/tests/` |
| Components | `crates/comicrd_ui/tests/` |
| The app: clicks and keys on the real core and a small library on disk | `crates/comicrd_app/src/tests/` |
| Packages and layering rules | `xtask/` |

There is no fake core. A test of reading progress runs the whole flow: open, read
across chapters, close, then check what was written.

## Packages

`cargo run -p xtask -- package` writes to `dist/`:

| System | Files |
| --- | --- |
| Linux | `comicrd-<version>-linux-x86_64.tar.gz`, laid out like the file system for the AUR package |
| Windows | `comicrd-<version>-windows-x86_64.zip` (portable) and `-setup.exe` (installer) |
| macOS | `comicrd-<version>-macos.zip` with the application bundle, for Apple Silicon only |

- The Windows packages carry `vcruntime140.dll` and `vcruntime140_1.dll`, so no
  redistributable has to be installed.
- Every package carries `THIRD-PARTY-LICENSES.txt`, the terms of the crates, C
  libraries, fonts and icons in the program. `xtask package` makes it from the
  crates cargo builds for that system (`xtask/src/licenses.rs`); what is not a
  crate is listed there by hand. A crate without a text and under other terms
  than MIT or Apache 2.0 fails the tests.
- The installer has the same `AppId` as 2.x, replaces it, and deletes the files
  2.x installed, by name. Anything else in the folder stays.

Sizes, measured on 24 December 2026 with the `release` profile:

| | This version | 2.11.2 |
| --- | --- | --- |
| Windows program | 45.2 MB | 49.3 MB installed (2.11.1) |
| Windows zip | 16.5 MB | 19.4 MB |
| Windows installer | 12.9 MB | 15.7 MB |
| Linux tarball | 21.7 MB | 16.3 MB |

The Kit's features are already the fewest the app can do with. GPUI Fast brings
image formats the app does not use, such as EXR and TIFF.

## Updates

- On Windows the app looks for a release every time it starts and announces it
  with a system notification. Elsewhere only the button in the settings looks.
  A release the user ignores is not announced again; the next one is.
- Only a copy installed by the Windows installer updates itself (it has an
  `unins000.exe` next to it). For every other copy the browser downloads the file
  for its system, or shows the release page where there is none.
- The installer is downloaded to `%TEMP%\comicrd-update` and runs only when its
  SHA-256 is the one GitHub publishes for it. It runs with `/SILENT
  /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /RELAUNCH=1`; the app closes the
  way its close button does it, so progress is saved, and the installer opens it
  again.
- A check takes at most 10 seconds, and a download stops after 30 seconds without
  a byte. Without internet the check at start stays silent.

## Continuous Integration And Releases

| Workflow | What |
| --- | --- |
| `rust-app.yml` | version check, then `rust-app-system.yml` for Linux and Windows (x86_64) and macOS (Apple Silicon); on a tag also the release |
| `rust-app-system.yml` | on one system: `xtask check` and `xtask package` |
| `codeql.yml` | scans the Rust code |
| `pages.yml` | publishes `site/` when it, the screenshots, the icon or the fonts change on `master` |

The composite actions are `setup-toolchain` (Rust and dav1d), `setup-rust-app`
(that, a cache of its own and what GPUI needs) and `dav1d-windows` (a static dav1d,
built or from the cache).

**To release**, set the version in `crates/comicrd_app/Cargo.toml`, commit, and tag
that commit `v<version>`. A tag that says something else is refused before
anything is built. git-cliff lists the changes, for a stable version since the last
stable one; an introduction in `.github/release-notes/v<version>.md`, if there is
one, goes above them. A version with a suffix (`3.0.0-beta.1`) becomes a
pre-release and stays out of the AUR. The release does
not wait for macOS; its bundle is added when it is ready. Afterwards set the version
to one that ends in `-dev` again: a build of any other takes over the data of the
installed app.

## Website

`site/` is plain `index.html`, `styles.css` and `main.js`: no framework, no build
step. `site/screenshots`, `site/icon.svg` and `site/fonts` are symlinks to
`docs/screenshots`, `packaging/icon.svg` and `crates/comicrd_ui/assets/fonts`;
`actions/upload-pages-artifact` follows them. Preview it with
`python -m http.server -d site`; on Windows only a checkout with
`core.symlinks=true` shows the pictures and fonts.

- **No release data in the page.** `main.js` reads the latest release from the
  GitHub API on every visit and fills in version, date, file names, sizes and
  links; assets are matched by the end of their name. Without JavaScript or the
  API every download link goes to `/releases/latest`.
- **Soft and Graphite.** The page has the app's two styles. Soft is the light one
  and Graphite the dark one: `styles.css` has every colour once, as
  `light-dark(soft, graphite)`, and the corners of each. Every picture of the app is
  there twice, `only-soft` and `only-graphite`; the hidden one is not
  loaded. Without a choice the page follows the system, dark being Graphite;
  `?theme=soft|graphite` overrides it. `icon-graphite.svg` is the icon in
  Graphite's colours.
- **Header.** It is opaque and gets its line and shadow once the page is scrolled
  (a `scroll-state` query; other browsers always show the line). `main.js` marks
  the menu item of the section on screen with `aria-current`. Below 820 px only
  the menu stays in view.
- **English and Indonesian.** English is the markup, Indonesian the `ID` table in
  `main.js`, keyed by the `data-i18n*` attributes. The choice is remembered,
  `?lang=id|en` overrides it, and the first visit follows the browser.
- `google*.html` and `BingSiteAuth.xml` prove to Google Search Console and Bing
  Webmaster Tools who owns the page. They stay as downloaded: without them the
  verification lapses.
- Pages has to be enabled once: Settings → Pages → Source: GitHub Actions.

## Benchmarks

`xtask bench` starts the app on an empty data folder at one chapter, scrolls it
with a scroll event every 16 ms, samples the process from outside and compares the
result with the budgets in `xtask/src/bench/budgets.rs`. The machine has to be
idle and cooled down: right after a long build the same binary drops a few frames
and uses a few percent more CPU. A laptop has to be plugged in: on battery the
one below holds its CPU at 2.4 of 3.7 GHz, and the app then takes 0.47 s to the
first picture and 53% CPU.

All figures use a 1280x720 window, zoom 0.7, no page gap, unlimited scroll and the
`perf` profile. "Blank" is the mean share of the screen without a picture. Memory
is what the app allocated plus its GPU buffers; with the graphics driver's shared
libraries it is more, but that part depends on what else is running.

### Linux, 24 December 2026

HP Pavilion Gaming 15 (Ryzen 5 3550H, 4 cores, Radeon Vega 8, 60 Hz at 125%),
CachyOS, KDE Plasma on Wayland, Mesa 26.3.3. The comic is on a hard disk: a CBZ
webtoon with JPEG pages 800 px wide and up to 3,000 px tall.

| | Budget | Measured |
| --- | --- | --- |
| Opening until the first picture, warm disk cache | 0.35 s | 0.30 s (0.30–0.35) |
| 12,000 px/s: gaps between frames over 33 ms in 12 s | 2 | 1 |
| 12,000 px/s: gaps over 50 ms | 0 | 0 |
| 12,000 px/s: blank | 0.5% | 0.12% |
| 25,000 px/s: blank | 1% | 0.22% |
| 12,000 px/s: CPU, of one core | 50% | 38% |
| Memory while scrolling | 250 MB | 175 MB (peak 188) |

- With a cold disk cache an earlier run the same day showed the first picture
  after 0.39 s and had 6 gaps over 33 ms at 12,000 px/s.
- At 25,000 px/s the CPU is at 91% of one core, with 2 gaps over 33 ms.
- Standing still in the reader the app uses 182 MB. With shared libraries it uses
  about 320 MB.

### Windows, 24 December 2026

Ryzen 9 9900X (12 cores), GeForce RTX 4060, NVMe disk, 165 Hz at 125%, Windows 11
Pro. This PC is much faster than the laptop above, so the two tables cannot be
compared. The JPEG comic is made like the one above; the WebP pages are 850 px
wide.

| | JPEG | WebP |
| --- | --- | --- |
| Opening until the first picture, warm disk cache | 0.33 s (0.29–0.36) | 0.25 s (0.24–0.26) |
| 12,000 px/s: gaps over 20 ms, over 33 ms | 0, 0 | 4, 0 |
| 12,000 px/s: blank | 0.12% | 0.12% |
| 12,000 px/s: CPU, of one core | 17% | 20% |
| 25,000 px/s: gaps over 20 ms, over 33 ms | 0, 0 | 6, 0 |
| 25,000 px/s: blank | 0.14% | 0.15% |
| 25,000 px/s: CPU, of one core | 33% | 55% |
| Memory while scrolling | 150 MB (peak 159) | 155 MB (peak 180) |
| Memory with shared libraries | 201 MB | 206 MB |

- The wheel events set the frame rate here (65 to 82 fps), not the app: a smooth
  Page Down runs at 165 fps.
- Task Manager shows only the RAM, about 60 MB while reading; about 70 MB more is
  GPU memory.
- The median opening time with JPEG varied between 297 and 333 ms from one
  measurement to the next, so there is little room below the budget.

### Why Rust: the comparison with 2.x

Before the rewrite, on 22 December 2026, a reader in GPUI was compared with the
2.x app, whose interface was a separate toolkit on top of the same core. Same
laptop, same comic, both optimised builds:

| | GPUI | 2.x |
| --- | --- | --- |
| Opening until the first picture | 0.26 s | 0.57 s |
| RAM and GPU memory while scrolling | 366 MB | 837 MB |
| CPU while scrolling, of one core | 41–45% | 111% |
| 12,000 px/s | 60 fps, 1–2 gaps over 20 ms | 60 fps, none |
| 25,000 px/s: blank | 0.4–0.5% | 41–44% |

Memory in this table includes shared libraries. Part of the last row most likely
came from how 2.x moved pictures (decode, compress again, decode again) and not
from its toolkit. Image sharpness was not compared.
