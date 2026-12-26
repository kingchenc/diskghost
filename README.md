# Diskghost, measured

How fast is [Diskghost](https://github.com/kingchenc/diskghost), and how much memory does it need - beside other programs for the same work? All of them run on the same machine, by turns, over the same folders. The numbers stand here as they came out, also where another program is faster.

**2026-12-26 14:43 UTC** · measured on GitHub's machines · because: the first run

> [!WARNING]
> **Diskghost v0.15.0 is worse than v0.14.0 in 5 of the measurements:**
> - Diskghost dupes on Linux, duplicates: many small files, read before: 12 % slower (138 ms → 154 ms)
> - Diskghost dupes on Linux, duplicates: many small files, read before: 26 % more memory (21 MB → 27 MB)
> - Diskghost scan on Windows, few folders, many files, read for the first time: 9 % slower (113 ms → 123 ms)
> - Diskghost dupes on Windows, duplicates: many small files, read before: 42 % slower (676 ms → 963 ms)
> - Diskghost dupes on macOS, duplicates: many small files, read before: 15 % more memory (29 MB → 33 MB)

## At a glance

Time of Diskghost's ordinary command, `diskghost scan` or `diskghost dupes`, and its place among the programs. *Read before*: the system still has the folder in memory. *Read for the first time*: it has to come from the drive.

| Folder |  | Linux | Windows | macOS |
| --- | --- | --- | --- | --- |
| Many folders | read before | 2nd of 5, 126 ms<br>fastest: gdu 113 ms | **1st** of 5, 281 ms<br>next: dua 377 ms | 2nd of 5, 687 ms<br>fastest: dua 450 ms |
| Many folders | read for the first time | **1st** of 5, 403 ms<br>next: gdu 422 ms | **1st** of 5, 3.95 s<br>next: dua 3.99 s | 3rd of 5, 808 ms<br>fastest: dua 535 ms |
| Few folders, many files | read before | **1st** of 5, 56 ms<br>next: pdu 56 ms | 2nd of 5, 51 ms<br>fastest: dua 42 ms | 3rd of 5, 151 ms<br>fastest: dua 82 ms |
| Few folders, many files | read for the first time | **1st** of 5, 190 ms<br>next: pdu 211 ms | 2nd of 5, 123 ms<br>fastest: dua 112 ms | 4th of 5, 210 ms<br>fastest: dua 111 ms |
| Duplicates: many small files | read before | **1st** of 3, 154 ms<br>next: czkawka 160 ms | 2nd of 3, 963 ms<br>fastest: czkawka 812 ms | **1st** of 2, 706 ms<br>next: czkawka 1.04 s |
| Duplicates: many small files | read for the first time | **1st** of 3, 1.51 s<br>next: fclones 1.56 s | 3rd of 3, 9.03 s<br>fastest: fclones 6.32 s | **1st** of 2, 2.13 s<br>next: czkawka 2.67 s |
| Duplicates: few large files | read before | **1st** of 3, 70 ms<br>next: fclones 102 ms | 3rd of 3, 434 ms<br>fastest: fclones 297 ms | **1st** of 2, 624 ms<br>next: czkawka 1.47 s |
| Duplicates: few large files | read for the first time | 2nd of 3, 3.24 s<br>fastest: fclones 3.23 s | **1st** of 3, 3.10 s<br>next: czkawka 3.13 s | **1st** of 2, 1.27 s<br>next: czkawka 1.53 s |

## Linux

| Machine |  |
| --- | --- |
| Processor | AMD EPYC 9V45 96-Core Processor (x86_64) |
| Cores | 4 for this run |
| Memory | 15.6 GB |
| System | Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure |
| GitHub's image | ubuntu26 20261214.36.1 |
| Drive | MSFT NVMe Accelerator v1.0, SSD, 155 GB, ext4 |
| Measured | 2026-12-26 14:43 UTC |

<picture><source media="(prefers-color-scheme: dark)" srcset="result/time-linux-dark.svg"><img alt="Time on Linux; the figures are in the tables below" src="result/time-linux-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/memory-linux-dark.svg"><img alt="Memory on Linux; the figures are in the tables below" src="result/memory-linux-light.svg" width="860"></picture>

<details>
<summary><b>All figures</b></summary>

The middle one of all runs, in brackets the fastest and the slowest.

| Many folders | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost du** | 98 ms (98 ms … 99 ms) | 398 ms (386 ms … 421 ms) | 4.4 MB |
| gdu | 113 ms (105 ms … 115 ms) | 422 ms (419 ms … 425 ms) | 21 MB |
| **Diskghost scan** | 126 ms (116 ms … 132 ms) | 403 ms (396 ms … 424 ms) | 37 MB |
| pdu | 133 ms (132 ms … 134 ms) | 626 ms (624 ms … 629 ms) | 3.8 MB |
| dust | 164 ms (163 ms … 165 ms) | 657 ms (655 ms … 660 ms) | 54 MB |
| dua | 192 ms (191 ms … 199 ms) | 642 ms (641 ms … 648 ms) | 3.7 MB |

| Few folders, many files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost du** | 44 ms (43 ms … 46 ms) | 184 ms (184 ms … 187 ms) | 7.9 MB |
| **Diskghost scan** | 56 ms (54 ms … 60 ms) | 190 ms (189 ms … 192 ms) | 14 MB |
| pdu | 56 ms (55 ms … 57 ms) | 211 ms (209 ms … 214 ms) | 4.0 MB |
| gdu | 60 ms (58 ms … 62 ms) | 212 ms (211 ms … 221 ms) | 21 MB |
| dust | 68 ms (67 ms … 70 ms) | 225 ms (223 ms … 225 ms) | 25 MB |
| dua | 95 ms (91 ms … 96 ms) | 230 ms (228 ms … 231 ms) | 4.5 MB |

| Duplicates: many small files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 154 ms (152 ms … 155 ms) | 1.51 s (1.49 s … 1.53 s) | 27 MB |
| czkawka | 160 ms (159 ms … 200 ms) | 1.73 s (1.73 s … 1.75 s) | 21 MB |
| fclones | 184 ms (176 ms … 191 ms) | 1.56 s (1.55 s … 1.58 s) | 15 MB |

| Duplicates: few large files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 70 ms (68 ms … 71 ms) | 3.24 s (3.01 s … 3.24 s) | 153 MB |
| fclones | 102 ms (100 ms … 108 ms) | 3.23 s (3.22 s … 3.25 s) | 7.3 MB |
| czkawka | 179 ms (158 ms … 179 ms) | 3.29 s (3.29 s … 3.31 s) | 18 MB |

Versions: Diskghost v0.15.0, Diskghost (the version before) v0.14.0, dust v1.2.8, dua v3.2.0, gdu v6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones v0.35.0 (GitHub has no checksum of its file).

</details>

## Windows

| Machine |  |
| --- | --- |
| Processor | AMD EPYC 7763 64-Core Processor (AMD64) |
| Cores | 4 for this run |
| Memory | 16.0 GB |
| System | Microsoft Windows Server 2025 Datacenter 10.0.26100 |
| GitHub's image | win25-vs2026 20261213.340.1 |
| Drive | a virtual disk of its own (VHDX) on Msft Virtual Disk, 17 GB, NTFS |
| Measured | 2026-12-26 14:43 UTC |

<picture><source media="(prefers-color-scheme: dark)" srcset="result/time-windows-dark.svg"><img alt="Time on Windows; the figures are in the tables below" src="result/time-windows-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/memory-windows-dark.svg"><img alt="Memory on Windows; the figures are in the tables below" src="result/memory-windows-light.svg" width="860"></picture>

<details>
<summary><b>All figures</b></summary>

The middle one of all runs, in brackets the fastest and the slowest.

| Many folders | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost scan** | 281 ms (271 ms … 287 ms) | 3.95 s (3.93 s … 4.22 s) | 26 MB |
| dua | 377 ms (356 ms … 402 ms) | 3.99 s (3.88 s … 4.19 s) | 18 MB |
| gdu | 487 ms (469 ms … 495 ms) | 4.26 s (4.10 s … 4.34 s) | 19 MB |
| **Diskghost scan --mft** | 493 ms (468 ms … 511 ms) | 394 ms (382 ms … 443 ms) | 104 MB |
| **Diskghost du** | 1.63 s (1.61 s … 1.67 s) | 7.88 s (7.78 s … 8.46 s) | 16 MB |
| pdu | 2.16 s (2.14 s … 2.21 s) | 8.10 s (8.07 s … 8.31 s) | 5.1 MB |
| dust | 2.35 s (2.33 s … 2.41 s) | 8.32 s (8.21 s … 8.82 s) | 51 MB |

| Few folders, many files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| dua | 42 ms (42 ms … 49 ms) | 112 ms (109 ms … 123 ms) | 14 MB |
| **Diskghost scan** | 51 ms (47 ms … 63 ms) | 123 ms (117 ms … 127 ms) | 21 MB |
| gdu | 94 ms (91 ms … 98 ms) | 157 ms (153 ms … 170 ms) | 24 MB |
| **Diskghost scan --mft** | 452 ms (435 ms … 466 ms) | 359 ms (345 ms … 384 ms) | 105 MB |
| **Diskghost du** | 1.02 s (996 ms … 1.34 s) | 3.51 s (3.37 s … 3.61 s) | 15 MB |
| pdu | 1.29 s (1.28 s … 1.30 s) | 4.05 s (3.99 s … 4.22 s) | 5.0 MB |
| dust | 1.38 s (1.36 s … 1.46 s) | 4.12 s (4.01 s … 4.21 s) | 24 MB |

| Duplicates: many small files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| czkawka | 812 ms (700 ms … 895 ms) | 7.62 s (7.58 s … 7.67 s) | 27 MB |
| **Diskghost dupes** | 963 ms (874 ms … 1.08 s) | 9.03 s (8.99 s … 9.08 s) | 25 MB |
| fclones | 1.27 s (1.17 s … 1.55 s) | 6.32 s (6.27 s … 6.35 s) | 19 MB |

| Duplicates: few large files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| fclones | 297 ms (288 ms … 309 ms) | 5.54 s (5.52 s … 5.56 s) | 11 MB |
| czkawka | 332 ms (311 ms … 354 ms) | 3.13 s (3.11 s … 3.15 s) | 21 MB |
| **Diskghost dupes** | 434 ms (422 ms … 449 ms) | 3.10 s (3.08 s … 3.11 s) | 141 MB |

Versions: Diskghost v0.15.0, Diskghost (the version before) v0.14.0, dust v1.2.8, dua v3.2.0, gdu v6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones v0.35.0 (GitHub has no checksum of its file).

</details>

## macOS

| Machine |  |
| --- | --- |
| Processor | Apple M1 (Virtual) (arm64) |
| Cores | 3 for this run |
| Memory | 7.0 GB |
| System | macOS 26.7.3 |
| GitHub's image | macos26 20261215.0569.1 |
| Drive | SSD, 343 GB, APFS |
| Measured | 2026-12-26 14:48 UTC |

<picture><source media="(prefers-color-scheme: dark)" srcset="result/time-macos-dark.svg"><img alt="Time on macOS; the figures are in the tables below" src="result/time-macos-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/memory-macos-dark.svg"><img alt="Memory on macOS; the figures are in the tables below" src="result/memory-macos-light.svg" width="860"></picture>

- pdu: only released for Intel: it ran translated (Rosetta), which costs it time.
- fclones: its releases have no program for macOS.

<details>
<summary><b>All figures</b></summary>

The middle one of all runs, in brackets the fastest and the slowest.

| Many folders | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| dua | 450 ms (408 ms … 509 ms) | 535 ms (455 ms … 2.78 s) | 9.2 MB |
| **Diskghost scan** | 687 ms (576 ms … 1.16 s) | 808 ms (655 ms … 1.10 s) | 22 MB |
| gdu | 688 ms (646 ms … 757 ms) | 669 ms (642 ms … 824 ms) | 24 MB |
| **Diskghost du** | 842 ms (741 ms … 1.65 s) | 1.23 s (821 ms … 1.39 s) | 7.5 MB |
| dust | 1.01 s (891 ms … 1.12 s) | 1.32 s (1.08 s … 1.53 s) | 61 MB |
| pdu | 1.79 s (1.59 s … 1.97 s) | 2.18 s (1.83 s … 3.20 s) | 5.9 MB |

| Few folders, many files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| dua | 82 ms (74 ms … 115 ms) | 111 ms (90 ms … 262 ms) | 8.8 MB |
| gdu | 107 ms (95 ms … 128 ms) | 202 ms (106 ms … 233 ms) | 25 MB |
| **Diskghost du** | 144 ms (129 ms … 177 ms) | 130 ms (119 ms … 252 ms) | 10 MB |
| **Diskghost scan** | 151 ms (116 ms … 186 ms) | 210 ms (147 ms … 225 ms) | 17 MB |
| dust | 159 ms (134 ms … 203 ms) | 190 ms (129 ms … 292 ms) | 28 MB |
| pdu | 464 ms (390 ms … 539 ms) | 780 ms (646 ms … 837 ms) | 6.4 MB |

| Duplicates: many small files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 706 ms (532 ms … 1.01 s) | 2.13 s (1.36 s … 4.90 s) | 33 MB |
| czkawka | 1.04 s (830 ms … 1.22 s) | 2.67 s (2.37 s … 3.12 s) | 28 MB |

| Duplicates: few large files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 624 ms (559 ms … 817 ms) | 1.27 s (1.24 s … 2.43 s) | 128 MB |
| czkawka | 1.47 s (1.03 s … 1.75 s) | 1.53 s (1.40 s … 1.64 s) | 17 MB |

Versions: Diskghost v0.15.0, Diskghost (the version before) v0.14.0, dust v1.2.8, dua v3.2.0, gdu v6.0.0, pdu 0.24.1, czkawka 12.0.2.

</details>

## Diskghost v0.15.0 against v0.14.0

Both ran by turns in the same measurement. **Bold** is what is certain: the middle values lie further apart than the fastest and the slowest run of either version, and more than 5 %, in at least five runs of each. *Not certain*: there are fewer runs, or they lie apart only where the fastest and the slowest run of each are left out, so a stray run, or chance, can be the reason. Only what is certain stands at the top of this page.

<details open>
<summary><b>Each measurement</b></summary>

| System | Folder |  | Command | Time | Memory |
| --- | --- | --- | --- | --- | --- |
| Linux | Many folders | read before | Diskghost scan | 118 ms → 126 ms, the same | 26 MB → 37 MB, the same |
| Linux | Many folders | read before | Diskghost du | 97 ms → 98 ms, the same | 4.1 MB → 4.4 MB, the same |
| Linux | Many folders | read for the first time | Diskghost scan | 395 ms → 403 ms, the same | – |
| Linux | Many folders | read for the first time | Diskghost du | 393 ms → 398 ms, the same | – |
| Linux | Few folders, many files | read before | Diskghost scan | 55 ms → 56 ms, the same | 13 MB → 14 MB, the same |
| Linux | Few folders, many files | read before | Diskghost du | 43 ms → 44 ms, the same | 7.5 MB → 7.9 MB, the same |
| Linux | Few folders, many files | read for the first time | Diskghost scan | 189 ms → 190 ms, the same | – |
| Linux | Few folders, many files | read for the first time | Diskghost du | 186 ms → 184 ms, the same | – |
| Linux | Duplicates: many small files | read before | Diskghost dupes | 138 ms → 154 ms, **▲ 12 % slower** | 21 MB → 27 MB, **▲ 26 % more** |
| Linux | Duplicates: many small files | read for the first time | Diskghost dupes | 1.48 s → 1.51 s, the same | – |
| Linux | Duplicates: few large files | read before | Diskghost dupes | 69 ms → 70 ms, the same | 142 MB → 153 MB, the same |
| Linux | Duplicates: few large files | read for the first time | Diskghost dupes | 3.24 s → 3.24 s, the same | – |
| Windows | Many folders | read before | Diskghost scan | 276 ms → 281 ms, the same | 25 MB → 26 MB, the same |
| Windows | Many folders | read before | Diskghost du | 1.65 s → 1.63 s, the same | 15 MB → 16 MB, the same |
| Windows | Many folders | read before | Diskghost scan --mft | 553 ms → 493 ms, ▼ 11 % faster, not certain | 105 MB → 104 MB, the same |
| Windows | Many folders | read for the first time | Diskghost scan | 4.01 s → 3.95 s, the same | – |
| Windows | Many folders | read for the first time | Diskghost du | 7.90 s → 7.88 s, the same | – |
| Windows | Many folders | read for the first time | Diskghost scan --mft | 390 ms → 394 ms, the same | – |
| Windows | Few folders, many files | read before | Diskghost scan | 49 ms → 51 ms, the same | 20 MB → 21 MB, the same |
| Windows | Few folders, many files | read before | Diskghost du | 1.03 s → 1.02 s, the same | 14 MB → 15 MB, the same |
| Windows | Few folders, many files | read before | Diskghost scan --mft | 592 ms → 452 ms, ▼ 24 % faster, not certain | 104 MB → 105 MB, the same |
| Windows | Few folders, many files | read for the first time | Diskghost scan | 113 ms → 123 ms, **▲ 9 % slower** | – |
| Windows | Few folders, many files | read for the first time | Diskghost du | 3.39 s → 3.51 s, the same | – |
| Windows | Few folders, many files | read for the first time | Diskghost scan --mft | 360 ms → 359 ms, the same | – |
| Windows | Duplicates: many small files | read before | Diskghost dupes | 676 ms → 963 ms, **▲ 42 % slower** | 24 MB → 25 MB, the same |
| Windows | Duplicates: many small files | read for the first time | Diskghost dupes | 8.69 s → 9.03 s, the same | – |
| Windows | Duplicates: few large files | read before | Diskghost dupes | 424 ms → 434 ms, the same | 130 MB → 141 MB, the same |
| Windows | Duplicates: few large files | read for the first time | Diskghost dupes | 3.10 s → 3.10 s, the same | – |
| macOS | Many folders | read before | Diskghost scan | 820 ms → 687 ms, the same | 22 MB → 22 MB, the same |
| macOS | Many folders | read before | Diskghost du | 774 ms → 842 ms, the same | 7.3 MB → 7.5 MB, the same |
| macOS | Many folders | read for the first time | Diskghost scan | 1.02 s → 808 ms, the same | – |
| macOS | Many folders | read for the first time | Diskghost du | 1.10 s → 1.23 s, the same | – |
| macOS | Few folders, many files | read before | Diskghost scan | 161 ms → 151 ms, the same | 17 MB → 17 MB, the same |
| macOS | Few folders, many files | read before | Diskghost du | 136 ms → 144 ms, the same | 9.8 MB → 10 MB, the same |
| macOS | Few folders, many files | read for the first time | Diskghost scan | 150 ms → 210 ms, the same | – |
| macOS | Few folders, many files | read for the first time | Diskghost du | 139 ms → 130 ms, the same | – |
| macOS | Duplicates: many small files | read before | Diskghost dupes | 608 ms → 706 ms, the same | 29 MB → 33 MB, **▲ 15 % more** |
| macOS | Duplicates: many small files | read for the first time | Diskghost dupes | 2.06 s → 2.13 s, the same | – |
| macOS | Duplicates: few large files | read before | Diskghost dupes | 589 ms → 624 ms, the same | 130 MB → 128 MB, the same |
| macOS | Duplicates: few large files | read for the first time | Diskghost dupes | 1.07 s → 1.27 s, the same | – |

</details>

## Over time

There is one result so far that was measured this way. From the second on, this shows how each program changes.

## How it is measured

- **When**: once a day it is asked whether any of the programs has a new release, and right after a release of Diskghost. Only then everything is measured, and all of it anew.
- **Where**: on GitHub's own machines for Linux, Windows and macOS. They are small, shared and not the same each time: compare programs within one result, not numbers of two results.
- **What**: folders made up by numbers, the same on every system and in every run. *Many folders*: 120,000 small files in folders nested up to nine deep. *Few folders, many files*: 80,000 files in 40 folders. *Many small files*: 19,201 files, 3,201 of them copies. *Few large files*: 36 files of 24 to 48 MB, 12 of them copies, and as many that differ in a few bytes in the middle alone.
- **How**: each program runs once unmeasured, then nine times over folders that were read before, and five times after the system has forgotten them, fewer where the time runs out, which is said there. The programs take turns, and each round begins with another one. The middle value counts. Time is from the start of the program to its end, memory what it had in use at its highest.
- **The same question to all**: how long are the files in this folder together, and which files are equal by content. What a program answers is held against what was written; one that is wrong is marked ⚠.
- **Not the same work**: `diskghost scan` also finds the largest folders and files, dua and `diskghost du` only add up. By default Diskghost and czkawka compare contents by BLAKE3, fclones by a faster hash that is not made against forgery. None of them is shown here with all it can do.
- **The programs** are the files of their own releases, held against the checksum GitHub has of them.

<details>
<summary><b>The commands</b></summary>

| Program | Command |
| --- | --- |
| Diskghost scan | `diskghost scan FOLDER --json` |
| Diskghost du | `diskghost du FOLDER --json` |
| Diskghost scan --mft | `diskghost scan FOLDER --json --mft` |
| dust | `dust --apparent-size --depth 0 --output-json --output-format b --no-progress FOLDER` |
| dua | `dua --apparent-size --format bytes aggregate FOLDER` |
| gdu | `gdu --non-interactive --no-progress --no-color --summarize --show-apparent-size --no-prefix FOLDER` |
| pdu | `pdu --quantity apparent-size --max-depth 1 --json-output FOLDER` |
| Diskghost dupes | `diskghost dupes FOLDER --min-mb 0 --json` |
| czkawka | `czkawka dup --directories FOLDER --minimal-file-size 1 --disable-cache --do-not-print-results --ignore-error-code-on-found --compact-file-to-save RESULT` |
| fclones | `fclones group FOLDER --min 1 --format json` |

</details>

## The other programs

- [dust](https://github.com/bootandy/dust) (Apache-2.0)
- [dua](https://github.com/Byron/dua-cli) (MIT)
- [gdu](https://github.com/dundee/gdu) (MIT)
- [pdu](https://github.com/KSXGitHub/parallel-disk-usage) (Apache-2.0)
- [czkawka](https://github.com/qarmin/czkawka) (MIT)
- [fclones](https://github.com/pkolaczk/fclones) (MIT)

Good programs, all of them. That times are drawn as bars, apart for folders read before and for the first time, was seen at gdu and pdu; the charts here are drawn by [a script of this branch](bench/charts.py).

## Earlier results

None yet. A result is never overwritten: the next one puts this one into `archived`.
