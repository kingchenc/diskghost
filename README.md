<h1 align="center">
  <img src="https://raw.githubusercontent.com/kingchenc/diskghost/main/assets/banner.png" alt="Diskghost: your disk is haunted. Hunt the space eaters, bust the duplicates." width="100%">
</h1>

<p align="center">
  <a href="https://github.com/kingchenc/diskghost/releases/latest"><img src="https://img.shields.io/github/v/release/kingchenc/diskghost?label=release&color=a06bff" alt="Latest release"></a>
  <a href="https://crates.io/crates/diskghost"><img src="https://img.shields.io/crates/v/diskghost?label=cli&logo=rust&color=ff5cab" alt="crates.io: cli"></a>
  <a href="https://crates.io/crates/diskghost-gui"><img src="https://img.shields.io/crates/v/diskghost-gui?label=gui&logo=rust&color=ff5cab" alt="crates.io: gui"></a>
  <a href="https://crates.io/crates/diskghost-core"><img src="https://img.shields.io/crates/v/diskghost-core?label=core&logo=rust&color=ff5cab" alt="crates.io: core"></a>
  <a href="https://github.com/kingchenc/diskghost/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/kingchenc/diskghost/ci.yml?branch=main&label=tests" alt="Tests"></a>
  <a href="https://github.com/kingchenc/diskghost/releases"><img src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fkingchenc%2Fdiskghost%2Fbadges%2Fdownloads.json" alt="Downloads"></a>
  <a href="https://github.com/kingchenc/diskghost/blob/main/LICENSE"><img src="https://img.shields.io/github/license/kingchenc/diskghost?color=2fb8c5" alt="MIT license"></a>
</p>

<p align="center">
  <b>Diskghost shows what fills your disk, finds duplicate files and gives you the space back.</b><br>
  A desktop app and a command line for Windows, macOS and Linux. Everything stays on your computer.
</p>

<p align="center">
  <a href="#-how-fast-is-it">How fast</a> · <a href="#install">Install</a> · <a href="#what-it-does">What it does</a> · <a href="#using-the-app-gui">GUI</a> · <a href="#using-the-command-line-cli">CLI</a> · <a href="#ask-an-ai-assistant">AI assistants</a> · <a href="#for-scripts-and-ai-agents">For scripts and AI agents</a> · <a href="#how-it-works">How it works</a>
</p>

---

<!-- benchmark: made by bench/readme.py of the branch benchmark -->
## 🏁 How fast is it?

<p>Measured on GitHub's machines beside dua, gdu, pdu, dust, czkawka and fclones, all on the same folders.</p>
<table>
<thead><tr><th></th><th>Fastest</th><th>Biggest lead</th></tr></thead>
<tbody>
<tr><td>🪟 <b>Windows</b></td><td><b>5 of 8</b></td><td><b>3.7×</b> as fast as the next: many folders, first read</td></tr>
<tr><td>🐧 <b>Linux</b></td><td><b>8 of 8</b></td><td><b>1.8×</b> as fast as the next: large duplicates, read before</td></tr>
<tr><td>🍎 <b>macOS</b></td><td><b>6 of 8</b></td><td><b>3.0×</b> as fast as the next: large duplicates, read before</td></tr>
</tbody>
</table>
<details open>
<summary>🪟 <b>Windows</b> · fastest in 5 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>148&nbsp;ms</b></td><td align="right"><b>1.97&nbsp;s</b></td><td align="right"><b>32&nbsp;ms</b></td><td align="right"><b>63&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost <code>--mft</code></b></td><td align="right"><b>596&nbsp;ms</b></td><td align="right">🥇 <b>522&nbsp;ms</b></td><td align="right"><b>535&nbsp;ms</b></td><td align="right"><b>477&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>748&nbsp;ms</b></td><td align="right"><b>3.77&nbsp;s</b></td><td align="right"><b>455&nbsp;ms</b></td><td align="right"><b>1.69&nbsp;s</b></td></tr>
<tr><td>dua</td><td align="right">170&nbsp;ms</td><td align="right">1.94&nbsp;s</td><td align="right">🥇 <b>28&nbsp;ms</b></td><td align="right">🥇 <b>60&nbsp;ms</b></td></tr>
<tr><td>gdu</td><td align="right">215&nbsp;ms</td><td align="right">2.01&nbsp;s</td><td align="right">54&nbsp;ms</td><td align="right">83&nbsp;ms</td></tr>
<tr><td>pdu</td><td align="right">882&nbsp;ms</td><td align="right">3.78&nbsp;s</td><td align="right">491&nbsp;ms</td><td align="right">2.06&nbsp;s</td></tr>
<tr><td>dust</td><td align="right">982&nbsp;ms</td><td align="right">3.83&nbsp;s</td><td align="right">537&nbsp;ms</td><td align="right">2.12&nbsp;s</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>258&nbsp;ms</b></td><td align="right">🥇 <b>2.68&nbsp;s</b></td><td align="right"><b>104&nbsp;ms</b></td><td align="right">🥇 <b>2.44&nbsp;s</b></td></tr>
<tr><td>fclones</td><td align="right">414&nbsp;ms</td><td align="right">2.94&nbsp;s</td><td align="right">🥇 <b>92&nbsp;ms</b></td><td align="right">2.58&nbsp;s</td></tr>
<tr><td>czkawka</td><td align="right">385&nbsp;ms</td><td align="right">4.19&nbsp;s</td><td align="right">197&nbsp;ms</td><td align="right">2.51&nbsp;s</td></tr></tbody></table>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>18&nbsp;MB</b></td><td align="right"><b>16&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>26&nbsp;MB</b></td><td align="right"><b>20&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost <code>--mft</code></b></td><td align="right"><b>107&nbsp;MB</b></td><td align="right"><b>107&nbsp;MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>5&nbsp;MB</b></td><td align="right">🥇 <b>5&nbsp;MB</b></td></tr>
<tr><td>dua</td><td align="right">18&nbsp;MB</td><td align="right">14&nbsp;MB</td></tr>
<tr><td>gdu</td><td align="right">19&nbsp;MB</td><td align="right">24&nbsp;MB</td></tr>
<tr><td>dust</td><td align="right">50&nbsp;MB</td><td align="right">24&nbsp;MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>23&nbsp;MB</b></td><td align="right">🥇 <b>10&nbsp;MB</b></td></tr>
<tr><td>fclones</td><td align="right">🥇 <b>19&nbsp;MB</b></td><td align="right">11&nbsp;MB</td></tr>
<tr><td>czkawka</td><td align="right">27&nbsp;MB</td><td align="right">21&nbsp;MB</td></tr></tbody></table>
<p><sub>AMD EPYC 9V45 96-Core Processor, 4 cores, 16 GB, Microsoft Windows Server 2025 Datacenter 10.0.26100.<br>diskghost 0.17.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones 0.35.0.</sub></p>
</details>
<details>
<summary>🐧 <b>Linux</b> · fastest in 8 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right">🥇 <b>108&nbsp;ms</b></td><td align="right">🥇 <b>396&nbsp;ms</b></td><td align="right">🥇 <b>50&nbsp;ms</b></td><td align="right">🥇 <b>202&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>161&nbsp;ms</b></td><td align="right">🥇 <b>407&nbsp;ms</b></td><td align="right"><b>65&nbsp;ms</b></td><td align="right"><b>212&nbsp;ms</b></td></tr>
<tr><td>pdu</td><td align="right">148&nbsp;ms</td><td align="right">672&nbsp;ms</td><td align="right">64&nbsp;ms</td><td align="right">228&nbsp;ms</td></tr>
<tr><td>gdu</td><td align="right">126&nbsp;ms</td><td align="right">472&nbsp;ms</td><td align="right">71&nbsp;ms</td><td align="right">233&nbsp;ms</td></tr>
<tr><td>dust</td><td align="right">185&nbsp;ms</td><td align="right">712&nbsp;ms</td><td align="right">79&nbsp;ms</td><td align="right">245&nbsp;ms</td></tr>
<tr><td>dua</td><td align="right">215&nbsp;ms</td><td align="right">686&nbsp;ms</td><td align="right">106&nbsp;ms</td><td align="right">249&nbsp;ms</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>153&nbsp;ms</b></td><td align="right">🥇 <b>1.03&nbsp;s</b></td><td align="right">🥇 <b>66&nbsp;ms</b></td><td align="right">🥇 <b>3.24&nbsp;s</b></td></tr>
<tr><td>fclones</td><td align="right">212&nbsp;ms</td><td align="right">1.57&nbsp;s</td><td align="right">118&nbsp;ms</td><td align="right">🥇 <b>3.22&nbsp;s</b></td></tr>
<tr><td>czkawka</td><td align="right">186&nbsp;ms</td><td align="right">1.75&nbsp;s</td><td align="right">182&nbsp;ms</td><td align="right">3.27&nbsp;s</td></tr></tbody></table>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>5&nbsp;MB</b></td><td align="right"><b>8&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>46&nbsp;MB</b></td><td align="right"><b>15&nbsp;MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>4&nbsp;MB</b></td><td align="right">🥇 <b>4&nbsp;MB</b></td></tr>
<tr><td>dua</td><td align="right">🥇 <b>4&nbsp;MB</b></td><td align="right">4&nbsp;MB</td></tr>
<tr><td>gdu</td><td align="right">21&nbsp;MB</td><td align="right">21&nbsp;MB</td></tr>
<tr><td>dust</td><td align="right">54&nbsp;MB</td><td align="right">24&nbsp;MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right"><b>19&nbsp;MB</b></td><td align="right">🥇 <b>6&nbsp;MB</b></td></tr>
<tr><td>fclones</td><td align="right">🥇 <b>15&nbsp;MB</b></td><td align="right">7&nbsp;MB</td></tr>
<tr><td>czkawka</td><td align="right">21&nbsp;MB</td><td align="right">18&nbsp;MB</td></tr></tbody></table>
<p><sub>AMD EPYC 9V45 96-Core Processor, 4 cores, 16 GB, Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure.<br>diskghost 0.17.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones 0.35.0.</sub></p>
</details>
<details>
<summary>🍎 <b>macOS</b> · fastest in 6 of 8</summary>
<h4>⏱️ Scan a folder</h4>
<table><thead><tr><th></th><th>Many folders<br><small>read before</small></th><th>Many folders<br><small>first read</small></th><th>Many files<br><small>read before</small></th><th>Many files<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>537&nbsp;ms</b></td><td align="right"><b>551&nbsp;ms</b></td><td align="right">🥇 <b>81&nbsp;ms</b></td><td align="right">🥇 <b>98&nbsp;ms</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>531&nbsp;ms</b></td><td align="right"><b>960&nbsp;ms</b></td><td align="right"><b>100&nbsp;ms</b></td><td align="right"><b>127&nbsp;ms</b></td></tr>
<tr><td>dua</td><td align="right">🥇 <b>492&nbsp;ms</b></td><td align="right">🥇 <b>489&nbsp;ms</b></td><td align="right">86&nbsp;ms</td><td align="right">🥇 <b>95&nbsp;ms</b></td></tr>
<tr><td>gdu</td><td align="right">662&nbsp;ms</td><td align="right">834&nbsp;ms</td><td align="right">111&nbsp;ms</td><td align="right">130&nbsp;ms</td></tr>
<tr><td>dust</td><td align="right">1.09&nbsp;s</td><td align="right">1.55&nbsp;s</td><td align="right">166&nbsp;ms</td><td align="right">155&nbsp;ms</td></tr>
<tr><td>pdu</td><td align="right">2.07&nbsp;s</td><td align="right">2.22&nbsp;s</td><td align="right">468&nbsp;ms</td><td align="right">695&nbsp;ms</td></tr></tbody></table>
<h4>⏱️ Find duplicates</h4>
<table><thead><tr><th></th><th>Many small<br><small>read before</small></th><th>Many small<br><small>first read</small></th><th>Few large<br><small>read before</small></th><th>Few large<br><small>first read</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>615&nbsp;ms</b></td><td align="right">🥇 <b>1.60&nbsp;s</b></td><td align="right">🥇 <b>475&nbsp;ms</b></td><td align="right">🥇 <b>671&nbsp;ms</b></td></tr>
<tr><td>czkawka</td><td align="right">1.07&nbsp;s</td><td align="right">2.73&nbsp;s</td><td align="right">1.41&nbsp;s</td><td align="right">1.41&nbsp;s</td></tr></tbody></table>
<p><sub>fclones has no download for macOS.</sub></p>
<h4>🧠 Most memory at once</h4>
<table><thead><tr><th></th><th>Many folders</th><th>Many files</th></tr></thead><tbody>
<tr><td><b>Diskghost <code>du</code></b></td><td align="right"><b>8&nbsp;MB</b></td><td align="right"><b>10&nbsp;MB</b></td></tr>
<tr><td><b>Diskghost</b></td><td align="right"><b>18&nbsp;MB</b></td><td align="right"><b>18&nbsp;MB</b></td></tr>
<tr><td>pdu</td><td align="right">🥇 <b>6&nbsp;MB</b></td><td align="right">🥇 <b>6&nbsp;MB</b></td></tr>
<tr><td>dua</td><td align="right">9&nbsp;MB</td><td align="right">9&nbsp;MB</td></tr>
<tr><td>gdu</td><td align="right">23&nbsp;MB</td><td align="right">25&nbsp;MB</td></tr>
<tr><td>dust</td><td align="right">61&nbsp;MB</td><td align="right">28&nbsp;MB</td></tr></tbody></table>
<table><thead><tr><th></th><th>Many small<br><small>duplicates</small></th><th>Few large<br><small>duplicates</small></th></tr></thead><tbody>
<tr><td><b>Diskghost</b></td><td align="right">🥇 <b>26&nbsp;MB</b></td><td align="right">🥇 <b>9&nbsp;MB</b></td></tr>
<tr><td>czkawka</td><td align="right">28&nbsp;MB</td><td align="right">17&nbsp;MB</td></tr></tbody></table>
<p><sub>Apple M1 (Virtual), 3 cores, 7 GB, macOS 26.7.3.<br>diskghost 0.17.0, dust 1.2.8, dua 3.2.0, gdu 6.0.0, pdu 0.24.1, czkawka 12.0.2.</sub></p>
</details>
<p><sub>🥇 is the best, and whoever is within its spread. <i>First read</i>: the folder comes from the drive. <i>Read before</i>: the system still has it in memory. <code>--mft</code> needs administrator rights.</sub></p>
<p><a href="https://github.com/kingchenc/diskghost/tree/benchmark">All results, charts and older runs →</a></p>
<!-- benchmark: end -->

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

- The CLI needs Rust 1.87 and a C compiler, the GUI Rust 1.94.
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
| 👯 **Find duplicates** | Files with the same content, whatever they are called. |
| ♻️ **Get the space back** | Set aside, so that you can bring it back, to the recycle bin, for good, or replaced by a hard link. One copy always stays. |
| 📈 **See what grew** | Every scan can be kept. Compare two of them, down to the single file. |
| 🔎 **Find by name** | Search a whole drive, or a scan from last week without touching the disk. |
| 🔌 **Unplugged drives too** | Diskghost remembers the files of your drives. Find files and duplicates on the one in the drawer. |
| 📏 **Exact sizes** | Every file counts once, even one with several names. `du` says what folders take, block by block. |
| 💬 **Ask an AI assistant** | Claude, Gemini and others can look, search and propose a clean-up. They cannot delete anything. |
| 🤖 **Made for scripts too** | Every command answers in JSON with `--json`. |

## Using the app (GUI)

Drop folders onto the window, click a drive or press **Scan all drives**. Several scans run side by side.

- **The map**: click a block to go in, right-click to go up. Below it are the folders, the biggest files, the file types and the sizes.
- **Duplicates**: the first search reads everything and takes longer. After it every filter and setting works on the result at once. **Folder pairs** shows which folders share the same files.
- **Clean up**: you see every file first and switch on what is to go. Nothing else goes, and one copy always stays: by itself the likely original, not the one in your Downloads folder or the one called `beach (1).jpg`. The files are set aside at first and can be brought back.
- **Ignore list**: files, folders and patterns that no clean-up touches. It is empty until you put something on it.
- **Remembered drives**: every scanned drive is remembered, unplugged ones stand there in grey with when they were seen last. **Find on all drives** and **Duplicates on all drives** search all of them. A setting turns it off, and every drive can be forgotten.
- **Since last scan**: after a scan you see what changed since the one before. Colours show what grew and what shrank.
- **Exclude templates**: leave out build folders, caches and system files with one click.
- **English and German**.

<details>
<summary><b>Scan engines: Automatic, Fast, Gentle and Ultra</b></summary>

- **Automatic** is the one to start with: the same as Fast. If you run Diskghost as administrator, it reads whole drives and large folders as Ultra does. It never asks for these rights by itself.
- **Fast** reads many folders at once. A hard disk is recognised and read gently by itself.
- **Gentle** always reads few at once. Better for network drives, or while you work.
- **Ultra** (Windows, NTFS) reads the drive's file table instead of opening every folder. Windows asks once for administrator rights, for a small helper; the window itself never has them. Without rights, or on another file system, the normal scan runs and the app says why.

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
diskghost dupes "D:\Media" --reclaim trash            # shows what would happen, and which file stays
diskghost dupes "D:\Media" --reclaim trash --apply    # does it (or: delete, hardlink)

diskghost rm "D:\old_project" --trash --apply         # a file or a whole folder
```

**Clean up with a plan**, and take it back if you like:

```bash
diskghost plan "D:\Media" -o plan.jsonl      # what goes, what stays; changes nothing
diskghost apply plan.jsonl --apply           # sets the copies aside on their own drive
diskghost undo                               # brings all of them back
diskghost held empty --apply                 # or deletes them for good
diskghost ignore add "D:\Media\Originals"    # no plan touches this folder
```

**Search all your drives**, unplugged ones too:

```bash
diskghost dupes E:\ --remember               # remember a drive and what was read of it
diskghost drives                             # which ones are known, and when seen last
diskghost find "holiday*" --everywhere
diskghost dupes --everywhere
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
- As administrator, a scan reads the file table by itself where that is likely to be faster: for a whole drive, for a folder that is known to be large, and for any other once it takes long. `--no-mft` always goes folder by folder. The JSON says which way it was in `engine`.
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
- Files that are only in the cloud (OneDrive and the like) are not opened: that would download them.
- `--everywhere` tells three kinds apart: **proven** (all of both was read and is equal), **likely** (the same size and the same ends) and **same size, not compared**. A drive that is not there can only be proven where it was read before: search it once with `--remember`.
- Recycle bins and trash folders are never searched.

</details>

<details>
<summary><b>More about plan, apply and undo</b></summary>

- **What stays** is the likely original: not a file in your Downloads folder, then not one named as a copy of another (`a (1).jpg` beside `a.jpg`), then the one with the shortest path. `--keep shortest`, `oldest` or `newest` choose otherwise, and copies in a folder given with `--keep-in` always stay. A Downloads folder of another user is not known as one.
- **Copies on another drive** may be your backup: they are listed and stay. `--across-drives` takes them too, but only while the drive of the file that stays is there.
- The plan is a text file with one JSON object a line, the largest saving first. You can read it before anything happens.
- `apply` looks at every file again. What changed since, is gone or cannot be told for sure is left and named.
- **On a drive that another program shows**, such as one mounted by rclone, one file can appear at two paths, and nothing tells it from a real copy. So copies there are left and named, by `dupes --reclaim` too. On Windows that goes for every network drive that is not a Windows share (SMB), such as WebDAV, NFS or SSHFS, and for an encrypted container with FAT or exFAT in it. On Windows shares copies are cleaned up.
- The space is free only after `held empty`. Each copy is read whole once more and deleted only if it is equal to the file that stayed.

</details>

<details>
<summary><b>More about remembered drives</b></summary>

- A drive is known by itself, not by its letter. It is found again when it comes back as another one.
- Kept are names, sizes, times and the hashes a search has read, about 20 bytes a file, in the program's own folder on this computer. `diskghost drives forget <drive>` deletes them.
- What is known is the last scan of each drive. Files that came later are not in it.
- Network drives and memory disks have nothing to be known by again, so they are not remembered.
- The app remembers what it scans by itself, the command line only with `--remember`.

</details>

## Ask an AI assistant

`diskghost mcp` lets an AI assistant look at your drives, over the [Model Context Protocol](https://modelcontextprotocol.io). You add it once, then ask in your own words: *what fills my drive C?* Or: *which films do I have twice?*

```bash
claude mcp add --scope user diskghost -- diskghost mcp      # Claude Code
gemini mcp add --scope user diskghost diskghost mcp         # Gemini CLI
code --add-mcp '{"name":"diskghost","command":"diskghost","args":["mcp"]}'    # VS Code
```

Claude Desktop, Cursor and most others take the same as an entry in their settings:

```json
{ "mcpServers": { "diskghost": { "command": "diskghost", "args": ["mcp"] } } }
```

**It can look, not touch.** There is no tool that deletes, moves or changes a file of yours. For a clean-up the assistant writes down a proposal. You open it in the app with **Open a plan…**, see every file, and decide.

<details>
<summary><b>What an assistant can do with it, and what it gets to see</b></summary>

- List the drives, the remembered ones too. Scan a folder or a drive and look around in it. Find files by name and files with the same content. Propose a clean-up.
- What takes long goes on by itself. The assistant asks for it again, and can stop it.
- Your ignore list is obeyed, and what it left out is said.
- Proposals lie in the folder `proposals` of the program's own folder. Nothing deletes them but you.
- Folders on another computer (`\\server\share`) are not opened for an assistant. A network drive that is connected is, if it is asked for.
- The names, sizes and places of your files go to the assistant, and with most of them to the company behind it. What is in the files does not.
- It speaks the versions 2026-07-28, 2025-11-25 and 2025-06-18 of the protocol. The `diskghost` command has to be found by its name, else give its whole path.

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
| `dupes` | `groups` (`hash`, `size`, `files`, `wasted`), with `--reclaim` also `stays` in each group, the file that is kept, and `reclaim` |
| `dupes --everywhere` | `groups` (`hash`, `size`, `saves`, `files` with `path`, `drive`, `offline`), `likely`, `same_size`, `drives` |
| `find --everywhere` | as `find`, each hit with `drive` and `offline`; `drives` |
| `drives` | each drive: `id`, `label`, `state`, `at`, `last_seen`, `files`, `folders`, `unreadable` (`why` what is remembered of it cannot be read, and whether it is `damaged`) |
| `plan`, `apply`, `undo`, `held` | how many files and bytes, and `left`: each file that was left, with its reason |

- Notes are fields too: `mft_fallback`, `warnings`.
- A file name need not be valid Unicode, and JSON holds nothing else. What cannot be written in such a name stands as `�` (U+FFFD), so `a�b` is shown and not the exact name: no file is found by it. All other names are exact.
- Files with several names count once in every total. `other_names` says how many further names there are, and `"counted": false` marks a name that no total has. In `find`, `file_bytes` has every name and `file_bytes_again` the part that is only further names.
- `not_entered` lists the folders left out on purpose, each with its `reason`: `network`, `other_file_system`, `first_use` (a drive that is mounted when first opened) or `loop`.
- `"complete": false` marks a scan, or a folder in it, that was not read to the end; its sizes are at least that much.
- `rm` and `dupes --reclaim` still print their report when a file could not be removed, with the reasons in `errors`.
- With `--apply`, `files`, `dirs` and `bytes` of `rm` are what really went; without it, what would go. A file with several names counts in `bytes` only when its last name goes. What is in the trash still takes its space until you empty it.
- Kept scans from version 0.8 and before only know folders. Those before 0.14 counted every name of a file: compared with one of them, both sides are counted that way, and `each_name_counted` says so.

</details>

## How it works

- **Scan**: many folders are read at once, and sizes come from the folder listings; ordinary files are never opened. So a folder of Windows itself, scanned alone, can show more than it takes: a file that Windows packed under its name in another folder still has its old size in this one. So can `diskghost du`. Both count it right where they meet the two names, as a scan of the whole drive does, and so does the file table (`--mft`). The whole tree stays in memory, so clicking through it is instant.
- **Duplicates**: only files of the same length are looked at. First both ends are compared, then whatever still looks alike is read whole and compared by its BLAKE3 hash. A small file is read whole at once: opening it again would take longer.
- **Remembered drives**: one compressed file a drive. What is new is put beside it and worked in now and then, so a small scan writes little.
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

## Thanks

To [bepcyc](https://github.com/bepcyc), whose work and ideas are in the exact counting of files with several names, the duplicate search and the server for AI assistants.

## License

[MIT](https://github.com/kingchenc/diskghost/blob/main/LICENSE)
