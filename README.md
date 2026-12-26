<h1 align="center">Diskghost 👻</h1>

<p align="center"><b>Fast disk-usage &amp; duplicate finder, written in Rust.</b><br>
Find where your space went, hunt down byte-identical duplicates, and reclaim the space — from a CLI, a JSON API for agents, or a modern desktop app.</p>

---

## Features

- **Parallel scan** — total size, biggest sub-folders and biggest files,
  files-directly-in-root, and a count of unreadable/skipped entries. Also
  reports the drive's **free / total space** and how long the scan took. Sizes
  come straight from the directory listing (no file is opened), a file with
  several names (hard links) or a followed link to it **counts once**, every scan has
  its own thread pool, and the tree is built while the walk is still running:
  4.9 M files / 1.2 TB on an NVMe SSD in about 6 s.
- **Correct, fast duplicate detection** — group by size → open every
  candidate **once** (collapsing **hard links**, so `wasted` is real, and
  hashing its first and last 16 KB) → full **BLAKE3** only for what still
  matches; every step parallel per file, big files hashed on several threads.
  An optional **hash cache** (`--cache`, automatic in the GUI) remembers hashes
  by path, size and modification time: searching the same place again only
  reads files that changed (a 461-group Steam library: 1.2 s → 0.1 s). It is
  written every minute while a search runs, so one that was cancelled, or died
  with the computer, is taken up where it was instead of from the start.
- **Find by name** — `diskghost find iso D:\`: every file and folder whose name
  holds a word, matches a glob or ends in something, over a whole drive in the
  time of a scan — or, from a saved snapshot, in about a second without reading
  the disk at all. Upper and lower case never count, in any alphabet.
- **What `du` says** — `diskghost du <paths>`: the space set aside for folders and
  files, the folders' own with it, a file with several names (hard links) counted
  once — the figure of `du -s`. On Windows a folder is read in one go instead of
  file by file, so the first run takes a fraction of the time `du` needs there.
- **Reclaim duplicates** — delete, send to the **OS trash/recycle bin**, or
  replace a copy with a **hard link**. Dry-run by default.
- **Delete a file or folder** — `diskghost rm <path>`, permanently or to the OS
  trash. Parallel unlink for speed, never follows symlinks (can't escape the
  target), refuses a drive root, dry-run by default, reports how long it took.
- **Scan options** — exclude globs (`node_modules`, `*.tmp`; case-insensitive
  on Windows), max depth, follow-symlinks, `--threads`, `--mft`, `-x` to stay on
  one file system.
- **Gentle with hard disks** — where the scanned folder lies on a disk that spins,
  few folders are listed and few files are read at once, in the order of their
  paths, so its head is not sent to and fro. SSDs are read with all there is.
  Windows, Linux and macOS are asked which it is; where they do not know, it is
  read like an SSD. `--threads` overrules it.
- **Stops at network drives** — a scan, a search or a duplicate search of a local
  folder does not run on into a network drive (NFS, SMB, `sshfs` and other FUSE
  mounts) mounted below it or behind a followed link. It is named as not measured,
  and not even looked at, so one whose server is gone holds nothing up. Choose the
  drive itself to scan it, or say `--network`.
- **NTFS MFT engine** (`--mft`, Windows, administrator) — reads the volume's
  Master File Table in large parallel blocks and builds the tree straight from
  its records instead of opening every folder. Measured on a system drive:
  `C:\Users\me` 196 s → 37 s, all of C: (4.8 M files, 4.9 M folders) in about
  30 s. On a SATA SSD with millions of files the table is bigger than the
  folders and the normal walk can be quicker. Cloud placeholders and OneDrive
  folders are sized and listed through Windows; without rights or NTFS it falls
  back to the walk and says why.
- **Live progress + cancel** — long scans report files/bytes and can be stopped;
  a cancelled scan is clearly labelled as a partial result. Cancel is heard at
  every entry of a folder, and in the middle of a big file that is hashed.
- **One walk, whole tree** — the scan builds an in-memory tree, so the GUI
  drills into any sub-folder and back up instantly, without touching the disk
  again. Deleting from the GUI updates the tree in place.
- **What grew since last time** — save a scan as a snapshot and compare a
  later one against it: which folders grew or shrank, which are new, which are
  gone, and **every file** that appeared, disappeared or changed size. Every
  folder and file is recorded, sorted, front-coded and zstd-compressed (about
  8 bytes per file: 42 MB for 4.9 M files), and two snapshots are compared in a
  single streaming pass. The GUI keeps a history per scanned folder
  automatically.
- **Three faces, one Rust core**:
  - a **CLI** with `--json` output for scripts and agents (headless);
  - a **modern desktop GUI** (Tauri) with a dashboard per scan, several scans
    side by side, drive overview, exclude templates and one-click reclaim.

## Install

The desktop app's installers bring the `diskghost` CLI along, so one install
gives you both, and updating the app updates the CLI:

- **Windows setup (`*-setup.exe`)**: the CLI sits next to the app and its
  folder goes on your user PATH (removed again on uninstall). Open a new
  terminal and `diskghost` works.
- **Windows MSI**: the same, installed for all users, on the system PATH.
- **Linux `.deb` / `.rpm`**: `/usr/bin/diskghost`.
- **macOS `.dmg`, AppImage**: inside the app bundle, not on the PATH; use one of
  the ways below.

The CLI on its own:

```bash
# Install the `diskghost` command globally, straight from GitHub (no crates.io):
cargo install --git https://github.com/kingchenc/diskghost diskghost-cli

# ...or from a local checkout:
cargo install --path crates/diskghost-cli

# ...or grab a prebuilt binary from the GitHub Releases page (Linux/macOS/Windows,
# each with a SHA256 checksum + build-provenance attestation) — no toolchain needed.
```

## CLI usage

```bash
# Biggest sub-folders and files
diskghost scan "C:\Users\me\Desktop" --top 20

# Scan options (an invalid exclude glob is an error, never silently skipped)
diskghost scan . --exclude node_modules --exclude "*.tmp" --follow-symlinks

# Read only 2 levels deep: faster, but folders below are not measured
diskghost scan . --max-depth 2

# Find by name: a part of it, a glob for the whole name, or an ending
diskghost find setup D:\
diskghost find "*.iso" D:\ --min-mb 100
diskghost find .log D:\ --ending --files
diskghost find "src/*.rs" .                  # with a separator: held against the path
diskghost find node_modules --in last.dgs --dirs --at "D:\Projects"   # in a snapshot, no disk read

# What `du -s` says of each path; --each: the folders right below too
diskghost du D:\Projects D:\Media --each

# Duplicates (ignore anything under 5 MB)
diskghost dupes "D:\Media" --min-mb 5

# Reclaim: dry-run first (default), then apply
diskghost dupes "D:\Media" --min-mb 5 --reclaim trash          # shows what would happen
diskghost dupes "D:\Media" --min-mb 5 --reclaim trash --apply  # actually acts
#   --reclaim delete | trash | hardlink   (one file per group is always kept)

# Delete a file or folder — dry-run first (default), then apply
diskghost rm "D:\old_project\target"            # shows how many files/dirs/bytes would go
diskghost rm "D:\old_project\target" --apply    # permanently delete (files unlinked in parallel)
diskghost rm "D:\old_project\target" --trash --apply   # send to the OS recycle bin instead
#   never follows symlinks (can't escape the target); refuses a drive root

# What grew since last time: save a snapshot, compare against it later
diskghost scan "C:\Users\me" --save before.dgs
diskghost scan "C:\Users\me" --since before.dgs          # scan + what grew/shrank/appeared/vanished, file by file
diskghost scan "C:\Users\me" --since before.dgs --save after.dgs
diskghost diff before.dgs after.dgs                      # compare two saved snapshots
diskghost diff before.dgs after.dgs --at "C:\Users\me\Downloads"   # ...at a sub-folder
```

`--max-depth N` stops the walk N levels below the root (1 = only the
root's own entries). Folders it cuts off are never shown as empty: one that
was not read at all reads `?  … (not measured)`, one read only partly
`≥ 1.2 GB` (a lower bound), and the totals carry `≥` too. Such a scan cannot
be saved or compared (`--save` / `--since`), since every folder it skipped
would look emptied. For exact numbers, scan without it.

Below the scanned folder, a network drive is named and left out: `not entered:
/mnt/nas (on a network)`, and `?  … (not measured: on a network)` in the list. The
totals are whole without it, so such a scan can be saved and compared; a drive
that only one of two compared scans went into is left out of both. `--network`
goes in all the same, `-x` (`--one-file-system`) leaves out every other file
system too, as `du -x` does. On Windows a drive mounted in a folder is a link: it
is only entered with `--follow-symlinks`, and a link to a network path not even
then without `--network`. A drive that Linux mounts when somebody first looks into
it (`autofs`) is taken for what its systemd unit or `/etc/fstab` says it will be;
where nothing says it, it is left out as `mounted when first used`, before the
first use and after it. `rm` never empties a network drive below its folder.

A file with several names (hard links) takes its space once, so it counts once in
every total: in the folder of its first name by path, each time the same. The
other names are listed with the file's size and marked, are found, and add
nothing. With `--follow-symlinks` a link to a file or folder in the scan adds
nothing either. So the total is what `du` says, but for the space of the folders
themselves (and, on Windows, the rounding to blocks). Snapshots of 0.13 and before
counted every name: compared with one of those, both sides are counted that way,
and the comparison says so. Between newer ones a name made or removed is listed as
such, and moves no space from one folder to another: a file is compared in the
folder of the first name that both snapshots have.

`find` lists the largest hits first, 100 unless `--top` says otherwise, and
counts the rest. It takes the scan's options (`--exclude`, `--threads`, `--mft`
…); of a snapshot `--exclude` leaves out what the scan had not. A snapshot saved
by 0.8 or earlier only knows folders, and says so. It looks at names, never into
files.

`du` counts every path in one go: `allocated` is `du -s`, `apparent` is
`du -s --apparent-size`, `length` the sum of a listing's lengths, where each
name of a file counts. Links are counted (`links`), never followed, only a path
given is. `shared` says that a file is in two of the parts told apart, by two
names or because one path lies in the other, and counts in one of them - of two
paths in the one given first; `skipped` and `odd` say what could not be read or is
no file, folder or link.

A scheduled task (cron, Task Scheduler) that runs
`diskghost scan <dir> --since last.dgs --save last.dgs --json` gives you a
daily "what grew" report with nothing else to set up. Snapshots saved by
0.8 and earlier (JSON, folders only) are still read; against those, only
folder changes can be reported.

### Headless / agent mode

Add `--json` to any command for machine-readable output:

```bash
diskghost scan . --json          # total_size, children, top_files, root_files, skipped, cancelled, other_names …
diskghost scan . --save last.dgs --json    # ...plus "snapshot_saved": the file written
diskghost find iso . --json      # files, dirs, file_bytes, hits [{path, kind, size}], not_listed, links; taken_at with --in
diskghost du . --json        # paths [{allocated, apparent, length, files, dirs, links, odd, skipped, children}], shared
diskghost dupes . --min-mb 10 --json   # {"groups": [...]}: duplicate groups with reclaimable bytes
diskghost dupes . --reclaim trash --json   # ...plus "reclaim": removed, reclaimed, errors, dry_run
diskghost scan . --since old.json --json   # the report plus a "diff" object (grown/shrunk/added/removed)
diskghost diff old.json new.json --json    # just the diff
```

With `--json`, a successful run writes exactly one JSON document to stdout
and nothing to stderr (apart from the live progress line when stderr is a
terminal): notices and warnings are fields of the JSON
(`snapshot_saved`, `mft_fallback`, `warnings`), so the output stays valid
even when stdout and stderr end up in the same file (`2>&1`). Errors go to
stderr with a non-zero exit code and leave stdout empty; only `rm` and
`dupes --reclaim` still print their report when some files could not be
removed, with the failures in its `errors`.

A scan cut short by `--max-depth` (or cancelled) has `"complete": false` at
the top and on every folder in `children` that was not fully read; its
`size` and `file_count` are then lower bounds, 0 for a folder that was not
read at all. Complete entries carry no `complete` field.

Files with several names: `total_size`, `total_files`, `size` and `file_count` of
`children`, `root_files_size` and `root_files_count` have each file once, and
`other_names` says how many further names there are. In `top_files` every name is
listed; `"counted": false` marks those that no total has. `find` lists every name
and sums all of them in `file_bytes`; `file_bytes_again` is the part of it that is
further names of files counted already. A `diff` that had to count every name
carries `"each_name_counted": true`; in its lists of files `"counted": false` marks
a name that came or went while the file has others, or a further name of a file
that changed; `new_files_bytes_again`, `removed_files_bytes_again` and
`changed_files_delta_again` say how much of the sums is only such names. Each of
these is there only where it says something.

Folders left out by intent are in `not_entered` (`scan`, `find` and `dupes`):
`[{"path": "/mnt/nas", "reason": "network"}]`, the reason being `network`,
`other_file_system` (`-x`), `first_use` (mounted when first looked at, nobody says
what) or `loop` (a network drive that shows the same folders
inside each other without end). In `children` such a folder has `"complete":
false` and `"not_measured": "network"`; the folders above it stay complete. The
field is there only where something was left out.

Perfect for wiring into an automation/agent that decides what to clean.

## Desktop app (GUI)

A modern Tauri UI lives in `gui/`:

- **Many scans at once** — drop any number of folders onto the window, pick
  several with **Browse**, click a drive, or **Scan all drives** (real drives
  only: a disk once however often it is mounted, no plain folder, no memory disk,
  no folder that `subst` gave a letter). Each scan gets
  its own entry in the sidebar with live progress (drive scans show an estimate
  against the drive's used space); a configurable number run in parallel, the
  rest wait in a queue — drives nothing is reading yet go first, so "Scan all
  drives" reads every disk at once. Switch between finished scans without
  losing your place; cancelling stops a walk at once.
- **Dashboard per scan** — headline cards (size and share of the drive, files and
  average size, folders, biggest folder and file, free space, scan speed and
  skipped entries), a **two-level treemap** (each big folder frames its own
  biggest sub-folders, with hover details), the drive split into this folder /
  everything else / free, and **what it is made of** by file type. Tabs below
  list folders, the biggest files (filterable), every extension, the spread over
  size ranges, and the changes since an earlier scan. Click anything to drill in
  — served from the in-memory tree, so it is instant; go back with **Back**, the
  mouse's back button or Alt+←, and up with **Up**, a right-click on the map,
  Backspace or Alt+↑. **Rescan** walks again.
- **Exclude templates** — switch on well-known build output, caches and system
  files per ecosystem (Node, Python, Rust, .NET, Gradle, C/C++, VCS, IDE folders,
  temp files, Windows/macOS system files …), turn single patterns off, or add
  your own; patterns are validated before they are used.
- **Settings** — scan engine (**Fast**: many directories at once, few on a hard
  disk; **Gentle** for network drives or scanning in the background;
  **Ultra** = the NTFS MFT engine: the window itself never runs elevated —
  so dragging folders in keeps working — and on the first Ultra scan Windows
  asks once for a hidden helper that reads the drives and hands each scan back
  as a snapshot),
  list length, max depth, symlinks, parallel scans, snapshots kept per folder,
  duplicate minimum size, Recycle Bin vs. permanent delete, window size at start
  (1440p if it fits the screen, otherwise maximized; or 1080p / 4K / maximized),
  language. The version is shown next to the name. With a max depth set,
  folders below it show "not measured" (or `≥` when partly read) instead of a
  size, and such a scan is neither kept as a snapshot nor compared.
- **Find duplicates** — every group is byte-identical content (BLAKE3 over the
  whole file), whatever the names. Copies inside installed programs and games
  (Steam, Epic, Battle.net, Program Files, …; DLLs, game archives) are there on
  purpose, so they are hidden by default, shown with a lock when asked for, and
  never removed while hidden (by default not even read: the search skips
  them); the program's copy is the one kept. The search shows its three phases
  with progress, and hashes are cached between runs. **Folder
  pairs** sums up which folders share identical files; filter by category or
  name, then reclaim with one click (dry-run first).
- **What changed** — every complete scan is kept as a snapshot (in the
  background, so the result shows at once), and right after a scan a **Since
  last scan** card compares it with the previous one. **Compare** / **Changes**
  lists the snapshots with their size on disk, compares the folder on screen
  against any of them — folders and single files — and tints the treemap and
  folder rows by what grew or shrank.
- **Never blocking** — every command runs off the UI thread and each scan has
  its own lock, so browsing one scan never waits for another.

From `gui/src-tauri`:

```bash
cargo tauri dev      # run the app
cargo tauri build    # bundle an installer
```

Both first build the CLI that the installers carry (`scripts/build-cli.mjs`,
needs Node). A plain `cargo build` / `cargo clippy` here needs that file too:
run `node scripts/build-cli.mjs` once before.

## Why it's fast — and correct

- Parallel directory walk on a thread pool per scan; a **single pass** counts
  files *and* directories, and builds the whole tree in memory (names only, not
  full paths) so navigating it costs no further I/O.
- File sizes come from the directory listing itself — on Windows no file is
  opened at all, which used to be most of a scan's cost.
- Where a disk holds millions of tiny folders, opening the folders themselves
  becomes the limit: reading the NTFS master file table directly would be faster
  still, but needs administrator rights, so Diskghost does not do it.
- Duplicate detection never hashes more than it must: size buckets first, hard
  links collapsed, a cheap first-block pre-hash, then BLAKE3 — streamed, so large
  files never load into RAM.
- Hard links are not counted as duplicates, so the "reclaimable" number is the
  space you actually get back - and not counted twice in a scan. Which names are
  one file is told by the file number, which the listing of a folder has on
  Windows too, so this opens no file either.

## Layout

```
Diskghost/
├── crates/
│   ├── diskghost-core/   the engine: scan tree, duplicates, reclaim, snapshots + diff (a library)
│   └── diskghost-cli/    the `diskghost` command
└── gui/                  Tauri desktop app (modern dark UI; ui/lib.js has Node unit tests)
```

## Roadmap

- [x] Core: parallel scan, folder/file sizes, hard-link-aware duplicate detection
- [x] CLI with human + JSON output, scan options, reclaim (delete/trash/hardlink)
- [x] Live progress + cancellation
- [x] Modern GUI: treemap, folder picker, drag &amp; drop, one-click reclaim
- [x] Delete files/folders (CLI `rm` + GUI) — permanent or to the OS trash, parallel unlink
- [x] Drive free/total space + scan &amp; delete timings (CLI + GUI)
- [x] CI (fmt/clippy/test/bench on 3 OS) + release binaries with checksums + GUI installers
- [x] Interactive treemap drill-up / breadcrumbs, served from an in-memory tree
- [x] Snapshots &amp; "what grew since last time" (CLI `--save`/`--since`/`diff`, GUI history)
- [x] GUI dashboard: parallel scans + queue, drives, nested treemap, file-type and size-range charts, exclude templates, settings
- [x] Own parallel walker (no per-file open), file-level snapshots (zstd, streaming diff), non-blocking GUI
- [x] Automatic "since last scan" comparison; duplicate finder that protects program and game files, folder pairs
- [x] NTFS MFT engine (administrator), per-file parallel duplicate pipeline with a persistent hash cache

## Development

```bash
cargo test --workspace                                   # unit + integration tests
cargo clippy --workspace --all-targets -- -D warnings    # lints (CI gate)
cargo bench -p diskghost-core                             # criterion benchmarks
node --test gui/ui/lib.test.js                            # GUI helper unit tests
```

## Credits

Counting a file with several names once, the list of real drives, the stop at
network drives, the kept progress of a duplicate search and the gentle reading of
hard disks build on work by [bepcyc](https://github.com/bepcyc/diskghost).

## License

MIT — see [LICENSE](LICENSE).
