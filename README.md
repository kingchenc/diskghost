<h1 align="center">
  <img src="https://raw.githubusercontent.com/kingchenc/diskghost/main/assets/banner.png" alt="Diskghost: your disk is haunted. Hunt the space eaters, bust the duplicates." width="100%">
</h1>

<p align="center">
  <a href="https://github.com/kingchenc/diskghost/releases/latest"><img src="https://img.shields.io/github/v/release/kingchenc/diskghost?label=release&color=a06bff" alt="Latest release"></a>
  <a href="https://crates.io/crates/diskghost"><img src="https://img.shields.io/crates/v/diskghost?label=cli&logo=rust&color=ff5cab" alt="crates.io: cli"></a>
  <a href="https://crates.io/crates/diskghost-gui"><img src="https://img.shields.io/crates/v/diskghost-gui?label=gui&logo=rust&color=ff5cab" alt="crates.io: gui"></a>
  <a href="https://crates.io/crates/diskghost-core"><img src="https://img.shields.io/crates/v/diskghost-core?label=core&logo=rust&color=ff5cab" alt="crates.io: core"></a>
  <a href="https://github.com/kingchenc/diskghost/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/kingchenc/diskghost/ci.yml?branch=main&label=tests" alt="Tests"></a>
  <a href="https://github.com/kingchenc/diskghost/releases"><img src="https://img.shields.io/github/downloads/kingchenc/diskghost/total?label=downloads%20GitHub&color=5b95ff" alt="Downloads from GitHub"></a>
  <a href="https://crates.io/crates/diskghost-core"><img src="https://img.shields.io/crates/d/diskghost-core?label=downloads%20crates.io&color=5b95ff" alt="Downloads from crates.io"></a>
  <a href="https://github.com/kingchenc/diskghost/blob/main/LICENSE"><img src="https://img.shields.io/github/license/kingchenc/diskghost?color=2fb8c5" alt="MIT license"></a>
</p>

<p align="center">
  <b>Diskghost shows what fills your disk, finds duplicate files and gives you the space back.</b><br>
  A desktop app and a command line for Windows, macOS and Linux. Everything stays on your computer.
</p>

<p align="center">
  <a href="#install">Install</a> · <a href="#what-it-does">What it does</a> · <a href="#using-the-app-gui">GUI</a> · <a href="#using-the-command-line-cli">CLI</a> · <a href="#for-scripts-and-ai-agents">For scripts and AI agents</a> · <a href="#how-it-works">How it works</a>
</p>

---

## Install

Diskghost comes in **two versions**. Take one, or both:

| | |
|---|---|
| 🖥️ **GUI** | **The app**: a window with a map of your disk, to click through. |
| ⌨️ **CLI** | **The command line**: for the terminal, for scripts and for AI agents. |

### With Rust, from crates.io

⌨️ **CLI**, the command line:

```bash
cargo install diskghost --locked
```

🖥️ **GUI**, the app:

```bash
cargo install diskghost-gui --locked
```

### Without Rust, from GitHub

**[⬇ Download the newest version](https://github.com/kingchenc/diskghost/releases/latest)** and take the file for your system:

| System | 🖥️ GUI | ⌨️ CLI |
|---|---|---|
| **Windows** | `Diskghost_…_x64-setup.exe` | `diskghost-x86_64-pc-windows-msvc.exe` |
| **macOS**, Apple Silicon | `Diskghost_…_aarch64.dmg` | `diskghost-aarch64-apple-darwin` |
| **macOS**, Intel | `Diskghost_…_x64.dmg` | `diskghost-x86_64-apple-darwin` |
| **Debian, Ubuntu** | `Diskghost_…_amd64.deb` | `diskghost-x86_64-unknown-linux-gnu` |
| **Fedora, openSUSE** | `Diskghost-….x86_64.rpm` | `diskghost-x86_64-unknown-linux-gnu` |
| **Any other Linux** | `Diskghost_…_amd64.AppImage` | `diskghost-x86_64-unknown-linux-musl` |

The Windows setup, the `.deb` and the `.rpm` bring **both**: the app and the `diskghost` command. The files are not signed, so Windows and macOS may ask before the first start.

### Try it

```bash
diskghost scan .
```

<details>
<summary><b>What is needed with Rust, more files, and how to check a download</b></summary>

- The CLI needs Rust 1.87 and a C compiler, the GUI Rust 1.88.
- On Debian and Ubuntu the GUI also needs `libwebkit2gtk-4.1-dev`, `libgtk-3-dev` and `librsvg2-dev`.
- The GUI from crates.io is the bare program: no entry in the start menu, and no command line with it.
- For all users of a Windows PC there is `Diskghost_…_x64_en-US.msi`.
- The CLI for ARM: `diskghost-aarch64-pc-windows-msvc.exe` and `diskghost-aarch64-unknown-linux-gnu`.
- On macOS and Linux a downloaded CLI has to be made executable first: `chmod +x diskghost-…`

The CLI files have a SHA-256 checksum beside them. Every program and installer also carries a proof that it was built on GitHub from this repository:

```bash
gh attestation verify <file> --repo kingchenc/diskghost
```

</details>

## What it does

| | |
|---|---|
| 🗺️ **See what is big** | A map of your disk, the biggest folders and files, and what they are made of. |
| ⚡ **Fast** | 4.9 million files on an NVMe SSD in about 6 seconds. |
| 👯 **Find duplicates** | Files with the same content, whatever they are called. The app leaves programs and games alone. |
| ♻️ **Get the space back** | To the recycle bin, for good, or replaced by a hard link. One copy always stays. |
| 📈 **See what grew** | Every scan can be kept. Compare two of them, down to the single file. |
| 🔎 **Find by name** | Search a whole drive, or a scan from last week without touching the disk. |
| 📏 **Exact sizes** | Every file counts once, even one with several names. `du` says what folders take, block by block. |
| 🤖 **Made for scripts too** | Every command answers in JSON with `--json`. |

## Using the app (GUI)

Drop folders onto the window, click a drive or press **Scan all drives**. Several scans run side by side.

- **The map**: click a block to go in, right-click to go up. Below it are the folders, the biggest files, the file types and the sizes.
- **Duplicates**: filter them, choose what stays, try it as a dry run, then clean up. **Folder pairs** shows which folders share the same files.
- **Since last scan**: after a scan you see what changed since the one before. Colours show what grew and what shrank.
- **Exclude templates**: leave out build folders, caches and system files with one click.
- **English and German**.

<details>
<summary><b>Scan engines: Fast, Gentle and Ultra</b></summary>

- **Fast** reads many folders at once. A hard disk is recognised and read gently by itself.
- **Gentle** always reads few at once. Better for network drives, or while you work.
- **Ultra** (Windows, NTFS) reads the drive's file table instead of opening every folder. Windows asks once for administrator rights, for a small helper; the window itself never has them. Without rights, or on another file system, the normal scan runs and the app says why.

</details>

<details>
<summary><b>What happens to programs and games</b></summary>

Copies inside installed programs and games (Steam, Epic, Program Files, DLLs, game archives and so on) are there on purpose. They are hidden and not even read, unless you ask to see them. While they are hidden, none of them is ever removed.

</details>

## Using the command line (CLI)

```bash
# What is big?
diskghost scan "C:\Users\me"

# Where are the duplicates? (from 5 MB up)
diskghost dupes "D:\Media" --min-mb 5

# Find by name
diskghost find "*.iso" D:\ --min-mb 100

# How much space does it really take?
diskghost du D:\Projects D:\Media --each
```

**Nothing is deleted by accident:** `dupes --reclaim` and `rm` only show what they would do until you add `--apply`.

```bash
diskghost dupes "D:\Media" --reclaim trash            # shows what would happen
diskghost dupes "D:\Media" --reclaim trash --apply    # does it (or: delete, hardlink)

diskghost rm "D:\old_project" --trash --apply         # a file or a whole folder
```

**What grew since last time?**

```bash
diskghost scan "C:\Users\me" --save monday.dgs        # keep a scan
diskghost scan "C:\Users\me" --since monday.dgs       # scan again and compare
diskghost diff monday.dgs friday.dgs                  # compare two kept scans
diskghost find invoice --in monday.dgs                # search a kept scan, no disk read
```

`diskghost help <command>` lists every option.

<details>
<summary><b>More about scan</b></summary>

- `--exclude node_modules --exclude "*.tmp"` leaves out names and patterns. A pattern that is not valid is an error, never skipped without a word.
- `--max-depth 2` reads only two levels. Folders below are shown as *not measured* or with `≥`, never as empty. Such a scan cannot be kept or compared.
- **Network drives** below the folder are not entered: they are named as *not measured*, and one whose server is gone holds nothing up. `--network` goes in all the same. Choose a network drive itself and it is scanned as ever.
- `-x` stays on one file system, like `du -x`.
- **Files with several names** (hard links) count once, in the folder of their first name by path. The other names are listed and marked.
- **Hard disks** are read gently by themselves, SSDs with all there is. `--threads` overrules it.
- `--mft` (Windows, NTFS, as administrator) reads the drive's file table. On one system drive this took a user folder from 196 to 37 seconds. If it cannot be used, the normal scan runs and says why.
- `--follow-symlinks` follows links and junctions; otherwise they are left alone.

</details>

<details>
<summary><b>More about find</b></summary>

- A plain word matches any part of a name. With `*`, `?`, `[…]` or `{…}` the whole name has to match. With a separator in it (`src/*.rs`) the path is searched. `--ending` looks only at the end.
- Upper and lower case never matter, in any alphabet.
- The largest hits come first, 100 of them unless `--top` says otherwise; the rest is counted.
- `--files` or `--dirs` for only one of them. `--at <folder>` searches below one folder of a kept scan.

</details>

<details>
<summary><b>More about du</b></summary>

- A file with several names (hard links) counts once, links are not followed, the folders' own space is included: the figure of `du -s`.
- `--each` adds the folders right below each path.
- What cannot be counted as `du` would is said, not hidden: folders that could not be read, entries of an unknown kind, files that belong to two of the paths.

</details>

<details>
<summary><b>More about dupes</b></summary>

- `--cache hashes.bin` remembers what was read, so the next search only reads files that changed. It is written every minute: a search that was stopped, or crashed, goes on where it was. The app does this by itself.
- Hard links of one file are never called duplicates: they would free nothing.
- Recycle bins and trash folders are never searched.

</details>

## For scripts and AI agents

Add `--json` to any command. A run that succeeds writes exactly one JSON document to standard output. An error goes to standard error, with an exit code that is not zero.

```bash
diskghost scan . --json
diskghost scan . --since last.dgs --save last.dgs --json    # a daily "what grew" report
```

<details>
<summary><b>The fields of each command</b></summary>

| Command | What the JSON holds |
|---|---|
| `scan` | `total_size`, `total_files`, `children`, `top_files`, `root_files`, `skipped`, `cancelled`, `other_names`, `not_entered`, … |
| `scan --save` | also `snapshot_saved`, the file written |
| `scan --since` | also `diff`, the same as the command `diff` |
| `diff` | what grew, shrank, was added and removed: folders and files |
| `find` | `files`, `dirs`, `file_bytes`, `hits` (`path`, `kind`, `size`), `not_listed`, `links`; `taken_at` for a kept scan |
| `du` | `paths` (`allocated`, `apparent`, `length`, `files`, `dirs`, `links`, `file_links`, `odd`, `skipped`, `children`), `shared` |
| `dupes` | `groups` (`hash`, `size`, `files`, `wasted`), with `--reclaim` also `reclaim` |

- Notes are fields too: `mft_fallback`, `warnings`.
- Files with several names count once in every total. `other_names` says how many further names there are, and `"counted": false` marks a name that no total has. In `find`, `file_bytes` has every name and `file_bytes_again` the part that is only further names.
- `not_entered` lists the folders left out on purpose, each with its `reason`: `network`, `other_file_system`, `first_use` (a drive that is mounted when first opened) or `loop`.
- `"complete": false` marks a scan, or a folder in it, that was not read to the end; its sizes are at least that much.
- `rm` and `dupes --reclaim` still print their report when a file could not be removed, with the reasons in `errors`.
- Kept scans from version 0.8 and before only know folders. Those before 0.14 counted every name of a file: compared with one of them, both sides are counted that way, and `each_name_counted` says so.

</details>

## How it works

- **Scan**: many folders are read at once, and sizes come from the folder listings; ordinary files are never opened. The whole tree stays in memory, so clicking through it is instant.
- **Duplicates**: only files of the same length are looked at. First both ends are compared, then whatever still looks alike is read whole and compared by its BLAKE3 hash.
- **Kept scans**: every folder and file, compressed to about 8 bytes a file. Two of them are compared in one pass without unpacking them.

## Build it yourself

You need [Rust](https://rustup.rs); for the app also [Node](https://nodejs.org), the Tauri command line (`cargo install tauri-cli`) and, on Linux, [Tauri's system packages](https://tauri.app/start/prerequisites/).

```bash
cargo build --release -p diskghost         # the command line
cd gui/src-tauri && cargo tauri build      # the app with its installers
```

<details>
<summary><b>Tests and where things are</b></summary>

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
node --test gui/src-tauri/ui/lib.test.js
```

- `crates/diskghost-core`: the engine, a library
- `crates/diskghost`: the `diskghost` command
- `gui`: the app (Tauri)

</details>

Found a bug or have an idea? [Open an issue](https://github.com/kingchenc/diskghost/issues).

## Contributors

<table>
  <tr>
    <td align="center"><a href="https://github.com/kingchenc"><img src="https://avatars.githubusercontent.com/u/14137153?s=128" width="64" height="64" alt="kingchenc"><br><b>kingchenc</b></a></td>
    <td align="center"><a href="https://github.com/bepcyc"><img src="https://avatars.githubusercontent.com/u/1011700?s=128" width="64" height="64" alt="bepcyc"><br><b>bepcyc</b></a></td>
  </tr>
</table>

## License

[MIT](https://github.com/kingchenc/diskghost/blob/main/LICENSE)
