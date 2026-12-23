# comicrd_app

The ComicRD desktop app in Rust, on [GPUI Kit](https://github.com/longbridge/gpui-kit)
with the GPUI Fast engine. It is being built up from a reader prototype; the plan
and its progress are in [`docs/gpui/tasks.md`](../../docs/gpui/tasks.md)
(Indonesian), the design in [`architecture.md`](../../docs/gpui/architecture.md).

Until it replaces the Flutter app it keeps its own data folder
(`comicrd-gpui-prototype`) and never opens the shipped app's database.

## Run

```bash
cargo run -p comicrd_app --profile perf -- --library /path/to/library
```

The library folder is remembered, or chosen in the window. Pick a comic on the
left and a chapter on the right.

| Key | Action |
| --- | --- |
| Space, Page Down / Page Up | one screen |
| Down / Up | a little |
| Home / End | start / end of the chapter |
| Left / Right | previous / next chapter |
| `+` / `-` | zoom |
| F, F11 | full screen |
| Esc | leave full screen, then the reader |

## Check and measure

```bash
cargo run -p xtask -- check
cargo run -p xtask -- bench --comic /path/to/comic --chapter /path/to/comic/chapter.cbz
```

`check` runs formatting, clippy, the tests and the layering rules. `bench` builds
the app with the `bench` feature, runs its scroll scenarios and holds them against
the budgets in `xtask/src/bench/budgets.rs`; run it on an otherwise idle machine.
