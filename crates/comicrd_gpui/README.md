# comicrd-gpui (prototype)

The ComicRD reader on [GPUI Kit](https://github.com/longbridge/gpui-kit) with
the GPUI Fast engine, to compare with the Flutter reader. It is not shipped and
nothing in the app depends on it.

- It is its own Cargo workspace, so the app's `Cargo.lock`, `cargo test` and CI
  are untouched.
- It uses `comicrd_core` directly, without a bridge, but keeps its own data
  folder (`comicrd-gpui-prototype`). It never opens the app's database.

Results are in [BENCHMARK.md](BENCHMARK.md) (Indonesian).

## Run

```bash
cd crates/comicrd_gpui
cargo run --release -- --library /path/to/library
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

## What it does

- Unlimited scroll in both directions, with the app's rules: exact heights from
  `PageInfo::tile_heights`, the next chapter chained in from the middle of the
  last one, the scrollbar covering only the chapter being read, progress saved
  per chapter.
- Tiles on screen plus two on each side are kept decoded; everything else is
  dropped, on the CPU and the GPU.
- `ComicRdCore::render_page_tile_pixels` hands out pixels already scaled to
  their size on screen. The Flutter path encodes each tile again as JPEG or PNG
  and decodes it a second time.

Not there: bookmarks, favourites, history, settings, covers, translations, the
context menus and the updater.

## Benchmark

```bash
comicrd-gpui --library DIR --comic DIR --chapter FILE --bench out.json
```

Opens the chapter, sends one wheel event every 16 ms and writes the cost of
every frame, then quits. `--seconds` and `--speed` (pixels per second) set the
length and the pace.
