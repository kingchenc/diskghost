# Diskghost, measured

How fast is [Diskghost](https://github.com/kingchenc/diskghost), and how much memory does it need - beside other programs for the same work? All of them run on the same machine, by turns, over the same folders. The numbers stand here as they came out, also where another program is faster.

**2026-12-27 06:30 UTC** · measured on GitHub's machines · because: it is measured in another way now

> [!WARNING]
> **Diskghost v0.17.0 is worse than v0.16.0 in 1 of the measurements:**
> - Diskghost du on Windows, many folders, read before: 14 % more memory (16 MB → 18 MB)

## At a glance

Time of Diskghost's ordinary command, `diskghost scan` or `diskghost dupes`, and its place among the programs. *Read before*: the system still has the folder in memory. *Read for the first time*: it has to come from the drive.

| Folder |  | Linux | Windows | macOS |
| --- | --- | --- | --- | --- |
| Many folders | read before | 3rd of 5, 161 ms<br>fastest: gdu 126 ms | **1st** of 5, 148 ms<br>next: dua 170 ms | 2nd of 5, 531 ms<br>fastest: dua 492 ms |
| Many folders | read for the first time | **1st** of 5, 407 ms<br>next: gdu 472 ms | 2nd of 5, 1.97 s<br>fastest: dua 1.94 s | 3rd of 5, 960 ms<br>fastest: dua 489 ms |
| Few folders, many files | read before | 2nd of 5, 65 ms<br>fastest: pdu 64 ms | 2nd of 5, 32 ms<br>fastest: dua 28 ms | 2nd of 5, 100 ms<br>fastest: dua 86 ms |
| Few folders, many files | read for the first time | **1st** of 5, 212 ms<br>next: pdu 228 ms | 2nd of 5, 63 ms<br>fastest: dua 60 ms | 2nd of 5, 127 ms<br>fastest: dua 95 ms |
| Duplicates: many small files | read before | **1st** of 3, 153 ms<br>next: czkawka 186 ms | **1st** of 3, 258 ms<br>next: czkawka 385 ms | **1st** of 2, 615 ms<br>next: czkawka 1.07 s |
| Duplicates: many small files | read for the first time | **1st** of 3, 1.03 s<br>next: fclones 1.57 s | **1st** of 3, 2.68 s<br>next: fclones 2.94 s | **1st** of 2, 1.60 s<br>next: czkawka 2.73 s |
| Duplicates: few large files | read before | **1st** of 3, 66 ms<br>next: fclones 118 ms | 2nd of 3, 104 ms<br>fastest: fclones 92 ms | **1st** of 2, 475 ms<br>next: czkawka 1.41 s |
| Duplicates: few large files | read for the first time | 2nd of 3, 3.24 s<br>fastest: fclones 3.22 s | **1st** of 3, 2.44 s<br>next: czkawka 2.51 s | **1st** of 2, 671 ms<br>next: czkawka 1.41 s |

## Linux

| Machine |  |
| --- | --- |
| Processor | AMD EPYC 9V45 96-Core Processor (x86_64) |
| Cores | 4 for this run |
| Memory | 15.6 GB |
| System | Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure |
| GitHub's image | ubuntu26 20261214.36.1 |
| Drive | MSFT NVMe Accelerator v1.0, SSD, 155 GB, ext4 |
| Measured | 2026-12-27 06:30 UTC |

<picture><source media="(prefers-color-scheme: dark)" srcset="result/time-linux-dark.svg"><img alt="Time on Linux; the figures are in the tables below" src="result/time-linux-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/memory-linux-dark.svg"><img alt="Memory on Linux; the figures are in the tables below" src="result/memory-linux-light.svg" width="860"></picture>

<details>
<summary><b>All figures</b></summary>

The middle one of all runs, in brackets the fastest and the slowest.

| Many folders | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost du** | 108 ms (107 ms … 112 ms) | 396 ms (384 ms … 416 ms) | 4.6 MB |
| gdu | 126 ms (124 ms … 133 ms) | 472 ms (462 ms … 475 ms) | 21 MB |
| pdu | 148 ms (146 ms … 152 ms) | 672 ms (657 ms … 692 ms) | 3.8 MB |
| **Diskghost scan** | 161 ms (145 ms … 166 ms) | 407 ms (400 ms … 421 ms) | 46 MB |
| dust | 185 ms (183 ms … 192 ms) | 712 ms (700 ms … 748 ms) | 54 MB |
| dua | 215 ms (206 ms … 224 ms) | 686 ms (681 ms … 754 ms) | 3.8 MB |

| Few folders, many files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost du** | 50 ms (48 ms … 52 ms) | 202 ms (201 ms … 203 ms) | 8.0 MB |
| pdu | 64 ms (62 ms … 65 ms) | 228 ms (226 ms … 233 ms) | 4.2 MB |
| **Diskghost scan** | 65 ms (63 ms … 67 ms) | 212 ms (206 ms … 216 ms) | 15 MB |
| gdu | 71 ms (68 ms … 73 ms) | 233 ms (228 ms … 256 ms) | 21 MB |
| dust | 79 ms (78 ms … 85 ms) | 245 ms (242 ms … 250 ms) | 24 MB |
| dua | 106 ms (102 ms … 110 ms) | 249 ms (245 ms … 271 ms) | 4.5 MB |

| Duplicates: many small files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 153 ms (149 ms … 158 ms) | 1.03 s (1.01 s … 1.03 s) | 19 MB |
| czkawka | 186 ms (185 ms … 188 ms) | 1.75 s (1.71 s … 1.75 s) | 21 MB |
| fclones | 212 ms (204 ms … 233 ms) | 1.57 s (1.54 s … 1.60 s) | 15 MB |

| Duplicates: few large files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 66 ms (65 ms … 69 ms) | 3.24 s (3.03 s … 3.25 s) | 6.1 MB |
| fclones | 118 ms (115 ms … 126 ms) | 3.22 s (3.22 s … 3.25 s) | 7.2 MB |
| czkawka | 182 ms (161 ms … 205 ms) | 3.27 s (3.27 s … 3.29 s) | 18 MB |

Versions: Diskghost v0.17.0, Diskghost (the version before) v0.16.0, dust v1.2.8, dua v3.2.0, gdu v6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones v0.35.0 (GitHub has no checksum of its file).

</details>

## Windows

| Machine |  |
| --- | --- |
| Processor | AMD EPYC 9V45 96-Core Processor (AMD64) |
| Cores | 4 for this run |
| Memory | 16.0 GB |
| System | Microsoft Windows Server 2025 Datacenter 10.0.26100 |
| GitHub's image | win25-vs2026 20261213.340.1 |
| Drive | a virtual disk of its own (VHDX) on Microsoft NVMe Direct Disk v2, 17 GB, NTFS |
| Measured | 2026-12-27 06:30 UTC |

<picture><source media="(prefers-color-scheme: dark)" srcset="result/time-windows-dark.svg"><img alt="Time on Windows; the figures are in the tables below" src="result/time-windows-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/memory-windows-dark.svg"><img alt="Memory on Windows; the figures are in the tables below" src="result/memory-windows-light.svg" width="860"></picture>

<details>
<summary><b>All figures</b></summary>

The middle one of all runs, in brackets the fastest and the slowest.

| Many folders | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost scan** | 148 ms (142 ms … 158 ms) | 1.97 s (1.92 s … 2.00 s) | 26 MB |
| dua | 170 ms (158 ms … 182 ms) | 1.94 s (1.90 s … 1.95 s) | 18 MB |
| gdu | 215 ms (192 ms … 231 ms) | 2.01 s (1.98 s … 2.04 s) | 19 MB |
| **Diskghost scan --mft** | 596 ms (540 ms … 608 ms) | 522 ms (511 ms … 525 ms) | 107 MB |
| **Diskghost du** | 748 ms (688 ms … 772 ms) | 3.77 s (3.67 s … 3.88 s) | 18 MB |
| pdu | 882 ms (825 ms … 918 ms) | 3.78 s (3.73 s … 4.08 s) | 5.1 MB |
| dust | 982 ms (939 ms … 1.05 s) | 3.83 s (3.80 s … 4.01 s) | 50 MB |

| Few folders, many files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| dua | 28 ms (27 ms … 36 ms) | 60 ms (58 ms … 64 ms) | 14 MB |
| **Diskghost scan** | 32 ms (28 ms … 37 ms) | 63 ms (60 ms … 68 ms) | 20 MB |
| gdu | 54 ms (52 ms … 58 ms) | 83 ms (78 ms … 93 ms) | 24 MB |
| **Diskghost du** | 455 ms (427 ms … 464 ms) | 1.69 s (1.68 s … 1.72 s) | 16 MB |
| pdu | 491 ms (485 ms … 525 ms) | 2.06 s (2.03 s … 2.15 s) | 4.9 MB |
| **Diskghost scan --mft** | 535 ms (498 ms … 562 ms) | 477 ms (471 ms … 483 ms) | 107 MB |
| dust | 537 ms (517 ms … 582 ms) | 2.12 s (2.05 s … 2.24 s) | 24 MB |

| Duplicates: many small files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 258 ms (237 ms … 347 ms) | 2.68 s (2.66 s … 2.74 s) | 23 MB |
| czkawka | 385 ms (370 ms … 469 ms) | 4.19 s (4.15 s … 4.22 s) | 27 MB |
| fclones | 414 ms (401 ms … 491 ms) | 2.94 s (2.92 s … 3.14 s) | 19 MB |

| Duplicates: few large files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| fclones | 92 ms (91 ms … 136 ms) | 2.58 s (2.56 s … 2.62 s) | 11 MB |
| **Diskghost dupes** | 104 ms (102 ms … 113 ms) | 2.44 s (2.43 s … 2.44 s) | 9.7 MB |
| czkawka | 197 ms (176 ms … 203 ms) | 2.51 s (2.51 s … 2.51 s) | 21 MB |

Versions: Diskghost v0.17.0, Diskghost (the version before) v0.16.0, dust v1.2.8, dua v3.2.0, gdu v6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones v0.35.0 (GitHub has no checksum of its file).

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
| Measured | 2026-12-27 06:35 UTC |

<picture><source media="(prefers-color-scheme: dark)" srcset="result/time-macos-dark.svg"><img alt="Time on macOS; the figures are in the tables below" src="result/time-macos-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/memory-macos-dark.svg"><img alt="Memory on macOS; the figures are in the tables below" src="result/memory-macos-light.svg" width="860"></picture>

- pdu: only released for Intel: it ran translated (Rosetta), which costs it time.
- fclones: its releases have no program for macOS.

<details>
<summary><b>All figures</b></summary>

The middle one of all runs, in brackets the fastest and the slowest.

| Many folders | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| dua | 492 ms (350 ms … 550 ms) | 489 ms (368 ms … 960 ms) | 9.2 MB |
| **Diskghost scan** | 531 ms (382 ms … 707 ms) | 960 ms (552 ms … 1.61 s) | 18 MB |
| **Diskghost du** | 537 ms (461 ms … 774 ms) | 551 ms (437 ms … 1.50 s) | 7.6 MB |
| gdu | 662 ms (444 ms … 1.49 s) | 834 ms (641 ms … 1.59 s) | 23 MB |
| dust | 1.09 s (776 ms … 2.52 s) | 1.55 s (1.21 s … 1.87 s) | 61 MB |
| pdu | 2.07 s (1.42 s … 10.48 s) | 2.22 s (1.76 s … 3.28 s) | 5.9 MB |

| Few folders, many files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost du** | 81 ms (67 ms … 104 ms) | 98 ms (67 ms … 137 ms) | 10 MB |
| dua | 86 ms (70 ms … 140 ms) | 95 ms (82 ms … 128 ms) | 8.8 MB |
| **Diskghost scan** | 100 ms (81 ms … 131 ms) | 127 ms (110 ms … 141 ms) | 18 MB |
| gdu | 111 ms (91 ms … 152 ms) | 130 ms (80 ms … 189 ms) | 25 MB |
| dust | 166 ms (111 ms … 246 ms) | 155 ms (102 ms … 286 ms) | 28 MB |
| pdu | 468 ms (386 ms … 533 ms) | 695 ms (549 ms … 887 ms) | 6.3 MB |

| Duplicates: many small files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 615 ms (539 ms … 872 ms) | 1.60 s (1.40 s … 3.23 s) | 26 MB |
| czkawka | 1.07 s (694 ms … 1.38 s) | 2.73 s (2.34 s … 3.47 s) | 28 MB |

| Duplicates: few large files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 475 ms (430 ms … 682 ms) | 671 ms (565 ms … 985 ms) | 9.0 MB |
| czkawka | 1.41 s (1.06 s … 1.59 s) | 1.41 s (1.14 s … 2.06 s) | 17 MB |

Versions: Diskghost v0.17.0, Diskghost (the version before) v0.16.0, dust v1.2.8, dua v3.2.0, gdu v6.0.0, pdu 0.24.1, czkawka 12.0.2.

</details>

## Diskghost v0.17.0 against v0.16.0

Both ran by turns in the same measurement. **Bold** is what is certain: the middle values lie further apart than the fastest and the slowest run of either version, and more than 5 %, in at least five runs of each. *Not certain*: there are fewer runs, or they lie apart only where the fastest and the slowest run of each are left out, so a stray run, or chance, can be the reason. Only what is certain stands at the top of this page.

<details open>
<summary><b>Each measurement</b></summary>

| System | Folder |  | Command | Time | Memory |
| --- | --- | --- | --- | --- | --- |
| Linux | Many folders | read before | Diskghost scan | 156 ms → 161 ms, the same | 37 MB → 46 MB, the same |
| Linux | Many folders | read before | Diskghost du | 109 ms → 108 ms, the same | 4.6 MB → 4.6 MB, the same |
| Linux | Many folders | read for the first time | Diskghost scan | 414 ms → 407 ms, the same | – |
| Linux | Many folders | read for the first time | Diskghost du | 401 ms → 396 ms, the same | – |
| Linux | Few folders, many files | read before | Diskghost scan | 65 ms → 65 ms, the same | 14 MB → 15 MB, the same |
| Linux | Few folders, many files | read before | Diskghost du | 49 ms → 50 ms, the same | 8.0 MB → 8.0 MB, the same |
| Linux | Few folders, many files | read for the first time | Diskghost scan | 216 ms → 212 ms, the same | – |
| Linux | Few folders, many files | read for the first time | Diskghost du | 206 ms → 202 ms, the same | – |
| Linux | Duplicates: many small files | read before | Diskghost dupes | 152 ms → 153 ms, the same | 19 MB → 19 MB, the same |
| Linux | Duplicates: many small files | read for the first time | Diskghost dupes | 1.03 s → 1.03 s, the same | – |
| Linux | Duplicates: few large files | read before | Diskghost dupes | 67 ms → 66 ms, the same | 6.0 MB → 6.1 MB, the same |
| Linux | Duplicates: few large files | read for the first time | Diskghost dupes | 3.23 s → 3.24 s, the same | – |
| Windows | Many folders | read before | Diskghost scan | 146 ms → 148 ms, the same | 23 MB → 26 MB, the same |
| Windows | Many folders | read before | Diskghost du | 739 ms → 748 ms, the same | 16 MB → 18 MB, **▲ 14 % more** |
| Windows | Many folders | read before | Diskghost scan --mft | 584 ms → 596 ms, the same | 107 MB → 107 MB, the same |
| Windows | Many folders | read for the first time | Diskghost scan | 1.95 s → 1.97 s, the same | – |
| Windows | Many folders | read for the first time | Diskghost du | 3.77 s → 3.77 s, the same | – |
| Windows | Many folders | read for the first time | Diskghost scan --mft | 519 ms → 522 ms, the same | – |
| Windows | Few folders, many files | read before | Diskghost scan | 35 ms → 32 ms, the same | 22 MB → 20 MB, the same |
| Windows | Few folders, many files | read before | Diskghost du | 462 ms → 455 ms, the same | 15 MB → 16 MB, the same |
| Windows | Few folders, many files | read before | Diskghost scan --mft | 542 ms → 535 ms, the same | 107 MB → 107 MB, the same |
| Windows | Few folders, many files | read for the first time | Diskghost scan | 63 ms → 63 ms, the same | – |
| Windows | Few folders, many files | read for the first time | Diskghost du | 1.68 s → 1.69 s, the same | – |
| Windows | Few folders, many files | read for the first time | Diskghost scan --mft | 483 ms → 477 ms, the same | – |
| Windows | Duplicates: many small files | read before | Diskghost dupes | 257 ms → 258 ms, the same | 23 MB → 23 MB, the same |
| Windows | Duplicates: many small files | read for the first time | Diskghost dupes | 2.67 s → 2.68 s, the same | – |
| Windows | Duplicates: few large files | read before | Diskghost dupes | 105 ms → 104 ms, the same | 9.8 MB → 9.7 MB, the same |
| Windows | Duplicates: few large files | read for the first time | Diskghost dupes | 2.44 s → 2.44 s, the same | – |
| macOS | Many folders | read before | Diskghost scan | 536 ms → 531 ms, the same | 18 MB → 18 MB, the same |
| macOS | Many folders | read before | Diskghost du | 553 ms → 537 ms, the same | 7.5 MB → 7.6 MB, the same |
| macOS | Many folders | read for the first time | Diskghost scan | 704 ms → 960 ms, the same | – |
| macOS | Many folders | read for the first time | Diskghost du | 701 ms → 551 ms, the same | – |
| macOS | Few folders, many files | read before | Diskghost scan | 95 ms → 100 ms, the same | 19 MB → 18 MB, the same |
| macOS | Few folders, many files | read before | Diskghost du | 75 ms → 81 ms, the same | 10 MB → 10 MB, the same |
| macOS | Few folders, many files | read for the first time | Diskghost scan | 123 ms → 127 ms, the same | – |
| macOS | Few folders, many files | read for the first time | Diskghost du | 90 ms → 98 ms, the same | – |
| macOS | Duplicates: many small files | read before | Diskghost dupes | 619 ms → 615 ms, the same | 27 MB → 26 MB, the same |
| macOS | Duplicates: many small files | read for the first time | Diskghost dupes | 1.59 s → 1.60 s, the same | – |
| macOS | Duplicates: few large files | read before | Diskghost dupes | 474 ms → 475 ms, the same | 8.9 MB → 9.0 MB, the same |
| macOS | Duplicates: few large files | read for the first time | Diskghost dupes | 697 ms → 671 ms, the same | – |

</details>

## Over time

3 earlier results were measured in another way, and cannot be drawn beside these.

There is one result so far that was measured this way. From the second on, this shows how each program changes.

## How it is measured

- **When**: once a day it is asked whether any of the programs has a new release, and right after a release of Diskghost. Only then everything is measured, and all of it anew. A system that GitHub had no machine for is measured alone, once there is one, and put to the others of that result.
- **Where**: on GitHub's own machines for Linux, Windows and macOS. They are small, shared and not the same each time: compare programs within one result, not numbers of two results.
- **What**: folders made up by numbers, the same on every system and in every run. *Many folders*: 120,000 small files in folders nested up to nine deep. *Few folders, many files*: 80,000 files in 40 folders. *Many small files*: 19,201 files, 3,201 of them copies. *Few large files*: 36 files of 24 to 48 MB, 12 of them copies, and as many that differ in a few bytes in the middle alone.
- **How**: each program runs once unmeasured, then nine times over folders that were read before, and five times after the system has forgotten them, fewer where the time runs out, which is said there. The programs take turns, each round in another order, so that no program always runs behind the same one. The middle value counts. Time is from the start of the program to its end, memory what it had in use at its highest.
- **The same question to all**: how long are the files in this folder together, and which files are equal by content. What a program answers is held against what was written; one that is wrong is marked ⚠.
- **Not the same work**: `diskghost scan` also finds the largest folders and files, dua and `diskghost du` only add up. By default Diskghost and czkawka compare contents by BLAKE3, fclones by a faster hash that is not made against forgery. None of them is shown here with all it can do.
- **The programs** are the files of their own releases, held against the checksum GitHub has of them.

<details>
<summary><b>The commands</b></summary>

| Program | Command |
| --- | --- |
| Diskghost scan | `diskghost scan FOLDER --json [--no-mft]` |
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

- [2026-12-27 04-57-48](archived/2026-12-27_04-57-48/README.md)
- [2026-12-26 20-46-47](archived/2026-12-26_20-46-47/README.md)
- [2026-12-26 14-43-11](archived/2026-12-26_14-43-11/README.md)
