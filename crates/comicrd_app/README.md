# comicrd_app

The ComicRD desktop app in Rust, on [GPUI Kit](https://github.com/longbridge/gpui-kit)
with the GPUI Fast engine. The plan and its progress are in
[`docs/gpui/tasks.md`](../../docs/gpui/tasks.md) (Indonesian), the design in
[`architecture.md`](../../docs/gpui/architecture.md).

Until it replaces the Flutter app it keeps its own data folder
(`comicrd-gpui-prototype`) and never opens the shipped app's database.

## Run

```bash
cargo run -p comicrd_app --profile perf -- --library /path/to/library
```

The library folder is remembered, or chosen in the window. `--help` lists the
other options: a page, comic or chapter to start on, another data folder, the
benchmark.

| Key | Where | Action |
| --- | --- | --- |
| Ctrl+T, Ctrl+L | everywhere | light or dark, language |
| Up / Down | everywhere | scroll a little |
| Esc | everywhere | back; in the reader, leave full screen first |
| Space, Page Down / Shift+Space, Page Up | reader | one screen |
| Home, 0 / End | reader | start / end of the chapter |
| Left / Right | reader | previous / next chapter |
| F11 | reader | full screen |

## Where things are

| Folder | What |
| --- | --- |
| `features/<name>/` | one page each: `store.rs` holds state and intents, `view.rs` renders |
| `shell/` | window, sidebar, which page is shown |
| `services/` | the only door to `comicrd_core`: threads, events, covers, page decoding, updates |
| `prefs/` | the settings, typed |
| `platform/` | everything that differs between Linux, Windows and macOS |
| `tests/` | the app on the real core and a small library on disk |

## Check and measure

```bash
cargo run -p xtask -- check
cargo run -p xtask -- bench --comic /path/to/comic --chapter /path/to/comic/chapter.cbz
cargo run -p xtask -- shot --out library.png --title ComicRD -- target/debug/comicrd --page library
```

`check` runs formatting, clippy, the tests and the layering rules. `bench` builds
the app with the `bench` feature, runs its scroll scenarios and holds them against
the budgets in `xtask/src/bench/budgets.rs`; run it on an otherwise idle machine.
`shot` takes a picture of the app without showing a window (Linux with KWin).
