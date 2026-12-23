# Comic identity by library-relative keys: implementation notes

Working note for TC.1 to TC.3 (`architecture.md` section 17, `tasks.md`
"Identitas komik"). **Implemented** on 2026-12-23 as described, with the
differences listed here; the code is the reference now (`keys.rs`,
`key_migration.rs`, `relink.rs`).

- `path_of` is plain string work instead of `PathBuf::push`, so a name such as
  `K:` cannot replace the library folder. The listing builds its paths as folder
  plus name for the same reason: walkdir is not consistent for a folder that
  ends in two separators.
- Two existing tests had to change, not one (`tests/reader_flow.rs` too).
- A scan takes each comic once, from the folder in use first.
- Chapters are matched by their path below the comic, not by file name alone.
- The migration was checked on a copy of a real database with tens of thousands
  of chapters: nothing lost, under a second.

## 1. What has to be true afterwards

- The database stores **keys**: a path relative to the library folder, names
  joined by `/`, exact case, no slash at either end. `Title` or `Title.cbz` for
  a comic, `Title/Chapter 12.cbz` for a chapter.
- The only absolute paths left in the database are library folders:
  `libraries.path` and the `library_source_input` setting.
- The public API keeps taking and returning absolute paths. Conversion happens
  at the core's boundary through one module with its own types.
- One namespace: a key names a comic whichever library folder it is seen under.
  `comics.library_id` stays "the folder this row was last seen under".
- Column names stay (`source_path`, `comic_path`, ...); only the schema comment
  says they hold keys.

## 2. Where paths live today

### 2.1 Columns

| Table | Column | Today | After |
| --- | --- | --- | --- |
| `libraries` | `path` (UNIQUE) | absolute | absolute, unchanged |
| `app_settings` | `library_source_input` (JSON string) | absolute | absolute, unchanged |
| `comics` | `source_path` (UNIQUE) | absolute | comic key |
| `chapters` | `source_path` (UNIQUE) | absolute | chapter key |
| `favorites` | `comic_source_path` (UNIQUE), no FK | absolute | comic key |
| `bookmarks` | `chapter_source_path` (UNIQUE), `comic_source_path`, no FK | absolute | keys |
| `comic_info` | `source_path` (PK), no FK | absolute (a comic or a chapter) | key |
| `comic_meta` | `comic_path` (PK), no FK | absolute | comic key |
| `reading_progress`, `page_bookmarks`, `chapter_pages` | `chapter_id` FK, cascade | no path | unchanged |

### 2.2 Every function that stores or reads one

`chapter.rs`

| Function | What it does with a path | Change |
| --- | --- | --- |
| `upsert_comic` (62) | looks up and writes `comics.source_path` | take `&Key` |
| `upsert_chapter` / `ChapterUpsert` (98, 109) | same for `chapters` | `source_path: &Key` |
| `chapter_snapshot_by_source_path` (165) | `WHERE source_path = ?` | `&Key` |
| `discover_chapter_entries_from_comic_dir`, `discover_chapter_entries_for_comic` (786, 877) | filesystem only, return absolute paths | none |
| `list_comic_chapters_raw_conn_with_discovered` (895) | `WHERE c.source_path IN (discovered paths)`, maps rows back by path | take the root, query by keys, map by key; `RawChapter.source_path` stays the discovered absolute path |
| `find_library_for_comic` (983) | reads the setting, `starts_with` check, upserts the `libraries` row | return `(library_id, LibraryRoot)`; replace `starts_with` (which also accepts `/lib2` for `/lib`) by `root.key_of` |
| `open_chapter_for_reading_conn` (1011) | finds the chapter by comparing absolute strings | compare keys |
| `upsert_comic_and_chapters` (1037) | upserts with absolute paths; `StoredChapter.source_path` | upsert with keys; `StoredChapter` carries the key (both callers then compare keys) |
| `chapter_source` (1104) | returns `(source_path, source_type)` for IO | return the absolute path resolved through the root (see 4); callers: `render_page_tile`, `render_page_tile_pixels`, `render_page_pixels`, `prefetch_tiles` in `lib.rs` |
| `update_chapter_page_count` (1230) | takes the path only for `file_modified_ts` | stays absolute |
| `get_chapter_context_conn` (1243) | returns `ch.source_path`, `c.source_path` in `ChapterContext` | resolve both through the root |

`library.rs`

| Function | What | Change |
| --- | --- | --- |
| `comics_from_fs_entries` (52) | builds path strings from the directory entries and joins the DB by them; already has an unused `_library_path` | take `&LibraryRoot`; key per entry; results mapped by key |
| `batch_comic_counts_from_db` (128), `batch_comic_size_from_db` (188), `batch_progress_counts_for_chapter_paths` (224) | `IN (...)` by path, rows mapped back by the path they return | `&[Key]` |
| `add_library_conn`, `list_libraries_conn` (281, 300) | library folders | none |
| `ScanEntryPlan`, `DiscoveredChapter` (321, 337) | absolute paths for filesystem work; `source_path()`, `chapter_paths()` feed the DB | keep absolute inside; give keys at the DB boundary (the plan is built per library, so it can hold that library's root) |
| `chapter_snapshots_by_source_paths` (436) | `IN (...)` by path | keys |
| `apply_scan_entry` (481) | `upsert_comic`, `upsert_chapter` | keys; this is also a relink hook (section 9) |

`comicinfo.rs`: `stored_info_times` (159), `store_comic_info` (179),
`load_comic_infos` (219), `store_comic_meta` (257), `load_comic_meta` (296),
`load_genres` (323). All take path strings and return maps keyed by them. Change
all to `Key`. `comic_info_bytes` and `parse_comic_info` are IO and stay
absolute.

`reader.rs`

| Function | What | Change |
| --- | --- | --- |
| `list_favorites_conn` (121) | returns `comic_source_path`; the title fallback `comic_title_for_path` does an `is_dir` check on it | resolve through the root first |
| `add_favorite_conn`, `remove_favorite_conn`, `is_favorited_conn` (154, 166, 178) | by path | `&Key` |
| `add_bookmark_conn`, `remove_bookmark_conn` (190, 220) | by path | `&Key` |
| `bookmark_chapter_by_id_conn` (205) | copies `ch.source_path`, `c.source_path` inside SQL | none (copies keys) |
| `list_bookmarks_conn` (232) | returns chapter paths | resolve |
| `list_reading_history_conn` (248) | returns comic and chapter paths | resolve |
| `list_comics_with_progress_conn` (305) | returns comic paths | resolve |
| `reset_comic_progress_conn` (364) | `WHERE c.source_path = ?` | `&Key` |

`optimize.rs`: `optimize_database_conn` (25) tests `Path::new(source_path)
.exists()` for comics and chapters; `valid_source_paths` (198) does the same for
the thumbnail purge. Both must resolve through a root (section 8). The orphan
purges compare columns inside SQL and need no change.

`page_list.rs`: `chapter_pages_row` (151) returns `source_path` for the stamp
and the listing. Resolve.

`database.rs`: `get_library_source_setting` (492) is the root as a string. Add
`library_root(conn) -> Result<LibraryRoot, String>` next to it.

### 2.3 Public methods that carry a path

Arguments: `list_comic_chapters_raw`, `refresh_comic_info`, `get_comic_info`,
`open_chapter_for_reading`, `set_chapters_read`, `reset_comic_progress`,
`add_favorite`, `remove_favorite`, `is_favorited`, `add_bookmark`,
`remove_bookmark`, `list_bookmarks`, `get_comic_thumbnail` (no DB).

Results: `list_library_comics_raw`, `list_comic_chapters_raw`,
`get_chapter_context`, `list_favorites`, `list_bookmarks`,
`list_reading_history`, `list_comics_with_progress`, `watch_library` (no DB).

By chapter id, but they read a path for IO: `get_chapter_pages`,
`render_page_tile`, `render_page_tile_pixels`, `render_page_pixels`,
`prefetch_tiles`.

### 2.4 Paths that are not database values: leave them

- `chapter_discovery_cache` and `LibraryListCache` in `lib.rs`: in memory,
  keyed by the absolute path the caller passed. `watch.rs` reports absolute
  comic paths and `restart_library_watch` removes those cache entries.
- Thumbnails (`thumbnail.rs`): memory and disk cache keyed by an FNV hash of the
  absolute path the caller passes. No DB. After a library move the covers are
  made again and Optimize purges the old files.
- `PageSource` and the `rar-sessions/chapter-<id>` dirs: by chapter id, holding
  absolute paths resolved when they were loaded.

## 3. The keys module

One new file, `src/keys.rs`. Pure string work, so the Windows rules are testable
on Linux.

```rust
/// How an absolute path is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathStyle { Posix, Windows }

impl PathStyle {
    pub(crate) const NATIVE: Self =
        if cfg!(windows) { Self::Windows } else { Self::Posix };

    /// From its looks alone: `X:\`, `X:/` and `\\server\` are Windows, a
    /// leading `/` is POSIX. For rows another OS wrote.
    pub(crate) fn of(path: &str) -> Option<Self>;

    fn is_separator(self, c: char) -> bool {
        c == '/' || (self == Self::Windows && c == '\\')
    }
    /// Names of the root compare exactly on POSIX, ignoring ASCII case on
    /// Windows.
    fn same_name(self, a: &str, b: &str) -> bool;
}

/// A comic or a chapter as the database names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Key(String);

impl Key {
    pub(crate) fn as_str(&self) -> &str;
    /// The comic a chapter belongs to: the first name.
    pub(crate) fn comic(&self) -> Key;
    pub(crate) fn file_name(&self) -> &str;
    /// This key with a leading `from` replaced by `to`, when it is `from` or
    /// lies under it (a comic that was renamed).
    pub(crate) fn rebased(&self, from: &Key, to: &Key) -> Option<Key>;
}
impl rusqlite::ToSql for Key { /* as TEXT */ }
impl rusqlite::types::FromSql for Key { /* from TEXT, unchecked */ }

/// The library folder keys are relative to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LibraryRoot { path: String, style: PathStyle }

impl LibraryRoot {
    /// The folder as configured on this OS. `None` for an empty path.
    pub(crate) fn new(path: impl Into<String>) -> Option<Self>;
    /// A folder as some OS recorded it (`PathStyle::of`, else native): for the
    /// migration only.
    pub(crate) fn recorded(path: impl Into<String>) -> Option<Self>;
    pub(crate) fn as_str(&self) -> &str;
    /// `None` when `path` is not under this folder (or is the folder itself).
    pub(crate) fn key_of(&self, path: &str) -> Option<Key>;
    pub(crate) fn path_of(&self, key: &Key) -> String;
    /// Number of names, for "longest prefix".
    pub(crate) fn depth(&self) -> usize;
}
```

`key_of`, name by name rather than by string prefix:

```rust
fn relative_key(root: &str, path: &str, style: PathStyle) -> Option<Key> {
    // "/lib" must not match the key-like "lib/x", nor "\\srv" a "\srv".
    let lead = |text: &str| {
        text.chars().take_while(|&c| style.is_separator(c)).count().min(2)
    };
    if lead(root) != lead(path) {
        return None;
    }
    let names = |text| text.split(|c| style.is_separator(c)).filter(|n| !n.is_empty());
    let mut rest = names(path);
    let mut any = false;
    for part in names(root) {
        any = true;
        if !style.same_name(part, rest.next()?) {
            return None;
        }
    }
    if !any && lead(root) == 0 {
        return None; // not an absolute folder at all
    }
    let rest: Vec<&str> = rest.collect();
    if rest.is_empty() || rest.iter().any(|name| matches!(*name, "." | "..")) {
        return None;
    }
    Some(Key(rest.join("/")))
}
```

`path_of` must give back exactly what the listing produces, because the app
compares these strings (favourites against the listing, the watcher's paths
against the listing). The listing builds paths with `Path::join`, so do the
same: `PathBuf::from(root)`, `push` every name of the key, `to_string_lossy`.
On Windows that turns the key's `/` into `\`; on POSIX a backslash inside a
name stays an ordinary character. Round trip to test: `path_of(key_of(p)) == p`
for every path `WalkDir` yields under the root, with and without a trailing
separator on the root.

Unit tests to write with the module: both styles from one test binary; root
with trailing separator; `C:\Lib` against `c:/lib/Comic`; UNC roots; root `/`;
`/lib` must not contain `/lib2/x`; the root itself is not a key; `..` refused;
a POSIX name containing `\`.

## 4. Which root when

| Situation | Root |
| --- | --- |
| Any public call that takes or returns a path, or reads one for IO by chapter id | the `library_source_input` setting, read in the same lock scope (one primary-key lookup) |
| `scan_libraries_now` (iterates every `libraries` row) | the library row being scanned |
| Optimize | each row's own library folder, see section 8 |
| Migration | the row's library row; for tables without one, the longest matching library path |

Resolution always uses the current folder, never `comics.library_id`: that is
what makes a moved library show its progress.

Suggested behaviour when a path is outside the library, or none is configured
(the brief says "error or empty result, as for an unconfigured library today"):

| Call | Result |
| --- | --- |
| `list_library_comics_raw` | as today (error when not configured) |
| `list_comic_chapters_raw` | chapters from disk with no stored data |
| `open_chapter_for_reading`, `set_chapters_read`, `add_favorite`, `add_bookmark` | error `comic is not under the current library source` (today's message from `find_library_for_comic`) |
| `remove_favorite`, `remove_bookmark`, `reset_comic_progress` | `Ok(())` |
| `is_favorited`, `list_bookmarks`, `get_comic_info`, `refresh_comic_info` | `false` / empty / `None` / `false` |
| `list_favorites`, `list_reading_history`, `list_comics_with_progress` | empty when no library is configured |
| `get_chapter_pages`, `render_*`, `prefetch_tiles`, `get_chapter_context` | the "not configured" error |

`add_favorite` and `add_bookmark` accept any string today; the existing tests
only pass paths under the configured library.

## 5. Migration

### Gate

`PRAGMA user_version`: nothing uses it today. `0` means absolute paths, `1`
means keys. Run in `ComicRdCore::open` after `run_migrations`, and in
`import_database_backup` after its `run_migrations`. A version flag rather than
"look for absolute-looking rows on every open", because on POSIX a key can look
like a Windows path (a comic folder named `K:` gives `K:/Chapter 1`); with the
flag the guess from looks is only made while every row is still absolute.

A database with no rows in `comics`, `chapters`, `favorites`, `bookmarks`,
`comic_info` and `comic_meta` just gets `user_version = 1`: no backup file for
a fresh database (most tests open one).

### Backup

Before the first migration: `PRAGMA wal_checkpoint(TRUNCATE)`, then copy
`comicrd.db` to `comicrd.db.before-keys` next to it; if that exists, add `-2`,
`-3`, ... Never overwrite. Fail the open if the copy fails.

### Steps, in one transaction

1. Roots: every `libraries` row as `LibraryRoot::recorded(path)`, plus the
   setting's folder if no row has it. Remember which one is the current folder.
2. Comics: key = the comic's own library root `.key_of(source_path)`; if that
   gives nothing, the longest root that contains it; if none, leave the row
   alone.
3. Chapters: the same, starting from their comic's root.
4. Group comics by key. One winner per group, chosen by: homed to the current
   folder; else the newest `reading_progress.updated_at` among its chapters;
   else the newer `libraries.updated_at`; else the lower id. (The brief says
   "most recently updated"; `comics` has no time of its own, so this is my
   reading of it.)
5. Group chapters by key. Winner: the one that belongs to the winning comic;
   else the one with the newest progress; else the lower id. For every loser:
   - progress: the row with the newer `updated_at` ends up on the winner;
   - page bookmarks: moved to the winner, then one row kept per
     `(page, note)`;
   - its stored page list goes with it (a cache);
   - delete the loser.
   Chapters of a losing comic that have no twin are re-parented to the winning
   comic (`comic_id`), not dropped.
6. Delete the losing comics. Their chapters are gone or moved by now, so the
   cascade takes nothing with it.
7. Only now write the keys: `UPDATE comics SET source_path = key`, the same for
   chapters. All deletes come first so `UNIQUE(source_path)` never sees two
   rows with one key. If any member of a comic group was homed to the current
   folder, the winner's `library_id` becomes that folder.
8. Path-keyed tables, each value by its longest root:
   - `favorites`: one row per key, the earliest `created_at`;
   - `bookmarks`: both columns; one row per chapter key, the earliest;
   - `comic_info`: one row per key, preferring the current folder's, else the
     greatest `modified_at`;
   - `comic_meta`: one row per key, preferring the current folder's, else the
     root with the newest `libraries.updated_at`, else the first.
   Values under no root stay as they are.
9. `PRAGMA user_version = 1` inside the same transaction, then commit.

Idempotent by the flag, and also by nature: a key is under no root, so a second
pass changes nothing.

Return a small report (rows merged per table, values left absolute) and keep it
on the core behind a doc-hidden getter like `cache_stats_for_test`. The
`COMICRD_TEST_DB` test needs it to tell a merge from a loss.

## 6. Import (TC.2)

In `import_database_backup` (`lib.rs` 1530):

1. Before swapping the connection, read the local folder (the setting).
2. After copying the file in and `run_migrations`, run the key migration. A 2.x
   backup then migrates against the library paths recorded inside it, whatever
   OS wrote them. I would skip the `before-keys` copy here: the local database
   is already kept as `comicrd.db.pre-import-<ts>` and the backup file itself
   is untouched.
3. If the imported setting's folder does not exist here and the local folder
   does, write the local folder back into the setting.
4. Two gaps that exist today and matter more after this: the watch is not
   restarted after an import (only `set_setting` does it), and the page cache
   still holds sources and sessions by chapter id from the old database. Do
   both.

Tests: a hand-built database with `D:\Komik\...` rows restored on this OS; one
with `/home/other/Komik/...` rows whose folder does not exist; after
`set_setting("library_source_input", <local folder with the same comics>)`
progress, bookmarks, favourites, history and ComicInfo all match.

## 7. Schema comment

In `run_migrations`, above `comics`: say that `source_path` in `comics` and
`chapters`, `comic_source_path`, `chapter_source_path`, `comic_info
.source_path` and `comic_meta.comic_path` hold library-relative keys, and point
at `keys.rs`.

## 8. Optimize

Today a comic is purged when its library folder exists and its path does not;
a chapter when its path does not exist (it does not check its library, so
chapters of an unmounted library are purged: a bug this change removes).

With keys I would purge a comic only when its home folder is available **and**
its key exists under no available library folder, the current one included.
The brief says "missing under that folder" only. That loses data in one real
case: the library is moved to a new folder, the old folder still exists but is
empty, and Optimize runs before each comic was opened or scanned (which is what
re-homes a row). The row is homed to the old folder, its key is missing there,
and it would be purged although it is in the current library. Chapters follow
their comic's root with the same rule. Rows homed to a folder that is gone are
never purged, as today.

`valid_source_paths`: resolve each comic key under its home folder and under
the current folder; keep the absolute paths that exist.

## 9. Relinking (TC.3)

Two hooks: `upsert_comic_and_chapters` (open, mark) and `apply_scan_entry`
(scan). Both already have the new comic's chapter list with sizes at hand
(`chapter_size_bytes` for a comic seen for the first time), so matching costs
no extra reads of the new comic.

Renamed comic, checked only when the key is not in the database:

1. Candidates: comics with user data (progress or page bookmarks on a chapter,
   a favourite, a chapter bookmark) whose key exists under no available library
   folder. Comics are top-level entries, so one `read_dir` of the library
   answers "missing" for all of them; a scan already has that listing. Cache it
   for the length of a scan.
2. Folder comic: count the candidate's chapters for which the new comic has a
   chapter with the same file name and the same size, sizes above zero only.
   Strong match: at least two, and at least 60% of the candidate's chapters.
   Relink only when exactly one candidate is a strong match.
3. Single-archive comic: exactly one candidate with that byte size and that
   extension (case ignored).
4. Relink: the comic's key, every chapter key under it (`Key::rebased`),
   `favorites`, both `bookmarks` columns, `comic_info` (the comic and its
   chapters), `comic_meta`. The new key may already have `comic_info`,
   `comic_meta` or a favourite, because `refresh_comic_info` runs when the comic
   page opens, before any chapter is opened: keep the rows of the new key and
   drop the old ones.

Renamed chapter inside a known comic: a discovered chapter that has no row and
a row of that comic whose key was not discovered are paired when their size is
equal and unique on both sides. Move the row's key, its `bookmarks` row and its
`comic_info` row.

Tests: a rename carries everything over; two comics with the same chapter names
but different sizes are not mixed up; nothing is relinked while the old folder
still exists; two candidates that both match strongly relink nothing.

## 10. The `COMICRD_TEST_DB` hook

An `#[ignore]` test: copy the file named by the variable into a temp dir as
`comicrd.db`; with a plain `rusqlite` connection count `reading_progress`,
`page_bookmarks`, `favorites` and `bookmarks` and read the library paths; open
the core on the temp dir; then check:

- each count equals the old one minus what the migration report says it merged;
- no path column still starts with a known library path;
- a dump of the path columns is the same after closing and opening again, and
  the second open reports no migration.

## 11. Tests

Existing tests that must change:

- `tests/migrations.rs`,
  `open_drops_legacy_history_key_columns_from_existing_database`: its last
  assertion expects `comics.source_path == "/tmp/lib/Comic A"` after open. It
  becomes `"Comic A"`. The test is about the dropped columns; the assertion
  only proves the row survived.

That is the only one I found by reading. Everything else passes paths under
the configured library and reads results through the API. Two to watch when the
suite first runs: `tests/scan.rs` scans with `add_library` and no setting
(the scan must take its root from the library row, not the setting), and
`tests/backup.rs` checks for a `comicrd.db.pre-import-` file (do not let the
`before-keys` name start the same way).

New tests, besides those named above: a library used at folder A, moved to B
and selected there shows progress, page and chapter bookmarks, favourites,
history and ComicInfo; an old-format database (build it with plain SQL, as the
legacy test does) migrates with all of them; two libraries holding the same
relative comic merge by the rule in section 5; a second open changes nothing;
Optimize keeps rows of an unavailable library and rows that only moved.

## 12. Order of work

The stored format flips in one step, so the crate cannot stay green through
that step. To keep it short:

1. `keys.rs` with its unit tests. Additive; nothing uses it yet (it will warn
   as dead code until step 3).
2. The migration as a function over a `&Connection` with unit tests on
   hand-built databases, the backup helper, the report. Additive, not called
   yet.
3. The flip, in one sitting, bottom up: `comicinfo.rs`, `reader.rs`,
   `chapter.rs`, `library.rs`, `page_list.rs`, `optimize.rs`, then the facade in
   `lib.rs`, then the call to the migration in `open`. Changing the `_conn`
   signatures to `Key` first lets the compiler list every call site.
4. Run the whole suite, fix the one assertion, add the move-the-library and
   old-format tests. Green: commit point for TC.1.
5. Import (TC.2) with its tests. Commit point.
6. Relink (TC.3) with its tests. Commit point.
7. The `COMICRD_TEST_DB` test.

Steps 1 and 2 are a day's worth of the risk and none of the red time. If the
working tree must stay committable during step 3, do it in a copy of the crate
with its own small workspace manifest and the same `Cargo.lock`, pointing
`CARGO_TARGET_DIR` at the same folder so the dependencies are not built again,
and copy the result back when it is green.

## 13. Risks

- **A migrated database cannot be opened by 2.x.** The old app would not find
  its rows and would write absolute ones next to the keys. The `before-keys`
  copy is the way back. The Flutter app built from this branch uses the same
  core and migrates the real database the first time it runs; nothing warns
  the user.
- **Guessing the OS from the looks of a path** can be wrong for odd names. It
  only happens during the migration.
- **Unicode forms.** macOS may store an accented name decomposed. A library
  moved between macOS and another OS can then fail to match by key. Not
  handled; normalising keys would be a second migration.
- **Case.** Keys keep exact case. A folder renamed only in case on Windows
  becomes a new comic; relinking by chapters would usually catch it.
- **Two library folders with the same comic name** become one comic. That is
  the design ("one namespace"), and the merge rule decides whose progress
  wins.
- **Paths in memory survive a change of the library folder**: `PageSource`
  entries and extracted sessions keep the old absolute paths until they are
  evicted. Clear them when `library_source_input` changes and after an import.
- **`path_of` must reproduce the listing's strings byte for byte**, or the app's
  comparisons between lists break silently. Cover it with the round-trip test.
- **Relinking is a guess.** Keep it to strong, unambiguous matches and to
  comics that have user data; a wrong relink moves someone's progress onto
  another comic.
- **Work under the DB lock.** `upsert_comic_and_chapters` already does
  discovery and size measuring inside its transaction. The relink check adds
  one `read_dir` of the library there, only for a comic not yet in the
  database.
