# ComicRD

A desktop comic reader for the comics you already have on disk. Point it at one
folder and read: no import, no account, no internet needed. Written in Rust for
Linux, Windows and macOS (Apple Silicon).

![The library: a shelf to continue reading, filters and a grid of covers](docs/screenshots/library.png)

| A comic | The reader |
| --- | --- |
| ![A comic's page: cover, progress and the list of chapters](docs/screenshots/comic.png) | ![The reader with its toolbar, page bar and display panel](docs/screenshots/reader.png) |
| **Dark theme** | **First start** |
| ![The library in the dark theme](docs/screenshots/dark.png) | ![The first screen: choosing a folder, with an example of how to lay it out](docs/screenshots/welcome.png) |
| **Graphite, the other style** | **Its reader** |
| ![The library in the Graphite style: flat, square cards on dark grey with a cyan accent](docs/screenshots/graphite.png) | ![The Graphite reader with controls in the corners and the list of chapters open](docs/screenshots/graphite-reader.png) |

> [!NOTE]
> Coming from 2.x: version 3 takes over your library, progress and settings by
> itself. 2.x cannot read them afterwards; the database from before is kept as
> `comicrd.db.before-keys` in the data folder.

## Features

**Your folder is the library**

- Everything in the folder shows up at once, and comics or chapters you add,
  remove or rename appear by themselves.
- Folders of images, ZIP/CBZ, RAR/CBR, 7Z/CB7 and TAR/CBT. Pages can be JPEG, PNG,
  WebP, AVIF, GIF or BMP, and animated GIFs move.
- A renamed comic keeps its progress and bookmarks, and so does a library that
  moves to another drive or PC.
- Summary, genres, credits and chapter titles come from `ComicInfo.xml` when there
  is one.
- Delete a whole comic, one chapter or a selection of them from the app. The files
  go to the system's trash, where you can get them back; their progress and
  bookmarks are gone.

**Pick up where you stopped**

- "Continue" goes to the page you left, and the history remembers every comic.
- Search, sort by name, date or size, and filter by unread, in progress or genre.
- Favorites, and bookmarks for chapters and single pages.
- Mark chapters as read one by one, by selection, or everything before this one.

**A reader made for long strips**

- Chapters follow each other in one endless scroll, in both directions. Switch it
  off to read one at a time.
- Zoom, page gap, the same width for every page, full screen. The page you are
  looking at stays in place when you change them.
- Fast scrolling stays smooth and memory stays small: the app itself uses about
  180 MB while flying through a webtoon on a four-core laptop
  ([measurements](docs/technical.md#benchmarks)).

**And the rest**

- Two styles, Soft and Graphite, each with a light and a dark theme, in English
  and Indonesian. The Graphite reader keeps its controls in the corners and adds a
  list of chapters, automatic scrolling and dimmed pages.
- Backups you can take to another PC, whatever system it runs.
- The only thing it asks the internet for is whether there is a new version: at
  every start on Windows, elsewhere when you press the button.

## Laying Out Your Library

One folder or archive inside the library folder is one comic. The folders or
archives inside it are its chapters.

```text
Comics/                      ← the folder you choose
├── The Dusk Keeper/         ← a comic
│   ├── Chapter 01/          ← a chapter: a folder of images
│   ├── Chapter 02.cbz       ← a chapter: an archive
│   └── Chapter 02.5.cbz
└── City Under the Rain.cbz  ← a comic with a single chapter
```

Names are sorted the way you would: `2` before `10`, `06.5` after `06`.

## Install

| System | How |
| --- | --- |
| Arch Linux, CachyOS | `paru -S comicrd-bin` or `yay -S comicrd-bin` |
| Other Linux | Unpack `comicrd-<version>-linux-x86_64.tar.gz` and run `opt/comicrd/ComicRD` in it |
| Windows | Run `comicrd-<version>-windows-x86_64-setup.exe`; no administrator needed. The `.zip` is the portable version |
| macOS, Apple Silicon only | Unpack `comicrd-<version>-macos.zip`. Nobody has tried it on a real Mac yet |

The files are on the [releases page](https://github.com/andrizan/comicRD/releases/latest).
Linux needs a Vulkan driver. The installed Windows version updates itself: it
downloads the new installer, checks it and opens again; the others take you to the
release page.

## Keyboard

| Key | |
| --- | --- |
| `↑` `↓` | Scroll a little |
| `Space`, `Page Down` / `Shift+Space`, `Page Up` | Scroll one screen |
| `←` `→`, the side buttons of the mouse | Previous, next chapter |
| `+` `-` | Zoom in, out |
| `<` `>` | Pages closer together, further apart |
| `Home`, `0` / `End` | Start, end of the chapter |
| `F11` | Full screen |
| `Esc` | Back |
| `Ctrl+T` | Light or dark |
| `Ctrl+L` | English or Indonesian |

The Graphite reader has a few more:

| Key | |
| --- | --- |
| `W` `S` | Scroll a little |
| `[` `]` | Previous, next chapter |
| `P` | Scroll by itself, or stop |
| `L` | List of chapters |
| `X` | Show or hide the controls |
| `F` | Full screen |
| `H`, `?` | All shortcuts |

## Build From Source

You need the current stable Rust and dav1d, which decodes AVIF. How to get them on
each system is in the [technical notes](docs/technical.md#requirements).

```bash
git clone https://github.com/andrizan/comicRD
cd comicRD
cargo run -p comicrd_app --profile perf -- --library /path/to/comics
```

A build from source keeps its data in a folder of its own, so it can run next to
an installed version. To take your progress along, export a backup there and import
it here.

## Documentation

- [Technical notes](docs/technical.md): how it is built, how it works, how fast it
  is
- [AGENTS.md](AGENTS.md): the rules for changing the code, for people and coding
  agents

## License

[MIT](LICENSE)
