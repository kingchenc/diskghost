# Diskghost, measured

How fast is [Diskghost](https://github.com/kingchenc/diskghost), and how much memory does it need - beside other programs for the same work? All of them run on the same machine, by turns, over the same folders. The numbers stand here as they came out, also where another program is faster.

**2026-12-26 20:46 UTC** · measured on GitHub's machines · because: diskghost v0.15.0 → v0.16.0; macOS was not measured

> Where both were measured, Diskghost v0.16.0 is not slower than v0.15.0, and does not need more memory, beyond what the runs themselves lie apart.

> Not compared with the version before: Linux: many folders (Diskghost scan); few folders, many files (Diskghost scan). Windows: many folders (Diskghost scan); few folders, many files (Diskghost scan). macOS: many folders (Diskghost scan); few folders, many files (Diskghost scan).

> [!NOTE]
> **Needs update** - these did not run, the others went on:
> - Diskghost (the version before) v0.15.0 on Linux, Windows, macOS (many folders; few folders, many files): it ended with code 2: error: unexpected argument '--no-mft' found

## At a glance

Time of Diskghost's ordinary command, `diskghost scan` or `diskghost dupes`, and its place among the programs. *Read before*: the system still has the folder in memory. *Read for the first time*: it has to come from the drive.

| Folder |  | Linux | Windows | macOS |
| --- | --- | --- | --- | --- |
| Many folders | read before | 3rd of 5, 177 ms<br>fastest: gdu 143 ms | **1st** of 5, 287 ms<br>next: dua 377 ms | 2nd of 5, 333 ms<br>fastest: dua 327 ms |
| Many folders | read for the first time | **1st** of 5, 496 ms<br>next: gdu 595 ms | 2nd of 5, 4.17 s<br>fastest: dua 4.12 s | 2nd of 5, 337 ms<br>fastest: dua 283 ms |
| Few folders, many files | read before | 2nd of 5, 74 ms<br>fastest: pdu 69 ms | 2nd of 5, 52 ms<br>fastest: dua 49 ms | 2nd of 5, 59 ms<br>fastest: dua 53 ms |
| Few folders, many files | read for the first time | **1st** of 5, 239 ms<br>next: pdu 241 ms | 2nd of 5, 133 ms<br>fastest: dua 123 ms | 2nd of 5, 63 ms<br>fastest: dua 58 ms |
| Duplicates: many small files | read before | **1st** of 3, 181 ms<br>next: czkawka 207 ms | **1st** of 3, 620 ms<br>next: czkawka 805 ms | **1st** of 2, 358 ms<br>next: czkawka 605 ms |
| Duplicates: many small files | read for the first time | **1st** of 3, 1.04 s<br>next: fclones 1.53 s | **1st** of 3, 5.62 s<br>next: fclones 6.64 s | **1st** of 2, 1.11 s<br>next: czkawka 1.72 s |
| Duplicates: few large files | read before | **1st** of 3, 120 ms<br>next: fclones 185 ms | **1st** of 3, 227 ms<br>next: fclones 298 ms | **1st** of 2, 380 ms<br>next: czkawka 1.07 s |
| Duplicates: few large files | read for the first time | 2nd of 3, 3.25 s<br>fastest: fclones 3.23 s | **1st** of 3, 3.10 s<br>next: czkawka 3.15 s | **1st** of 2, 823 ms<br>next: czkawka 1.58 s |

## Linux

| Machine |  |
| --- | --- |
| Processor | AMD EPYC 9V74 80-Core Processor (x86_64) |
| Cores | 4 for this run |
| Memory | 15.6 GB |
| System | Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure |
| GitHub's image | ubuntu26 20261214.36.1 |
| Drive | MSFT NVMe Accelerator v1.0, SSD, 155 GB, ext4 |
| Measured | 2026-12-26 20:46 UTC |

<picture><source media="(prefers-color-scheme: dark)" srcset="result/time-linux-dark.svg"><img alt="Time on Linux; the figures are in the tables below" src="result/time-linux-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/memory-linux-dark.svg"><img alt="Memory on Linux; the figures are in the tables below" src="result/memory-linux-light.svg" width="860"></picture>

<details>
<summary><b>All figures</b></summary>

The middle one of all runs, in brackets the fastest and the slowest.

| Many folders | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost du** | 120 ms (118 ms … 121 ms) | 453 ms (421 ms … 459 ms) | 4.6 MB |
| gdu | 143 ms (140 ms … 147 ms) | 595 ms (581 ms … 825 ms) | 21 MB |
| pdu | 158 ms (157 ms … 161 ms) | 772 ms (762 ms … 1.00 s) | 3.9 MB |
| **Diskghost scan** | 177 ms (161 ms … 184 ms) | 496 ms (466 ms … 565 ms) | 47 MB |
| dust | 206 ms (205 ms … 207 ms) | 805 ms (793 ms … 844 ms) | 54 MB |
| dua | 273 ms (270 ms … 278 ms) | 811 ms (809 ms … 841 ms) | 3.8 MB |

| Few folders, many files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost du** | 55 ms (53 ms … 56 ms) | 231 ms (216 ms … 437 ms) | 8.0 MB |
| pdu | 69 ms (68 ms … 104 ms) | 241 ms (237 ms … 693 ms) | 4.0 MB |
| **Diskghost scan** | 74 ms (73 ms … 78 ms) | 239 ms (235 ms … 273 ms) | 15 MB |
| gdu | 81 ms (79 ms … 87 ms) | 252 ms (241 ms … 271 ms) | 20 MB |
| dust | 88 ms (87 ms … 89 ms) | 271 ms (263 ms … 537 ms) | 24 MB |
| dua | 137 ms (132 ms … 142 ms) | 288 ms (277 ms … 323 ms) | 4.5 MB |

| Duplicates: many small files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 181 ms (178 ms … 184 ms) | 1.04 s (1.04 s … 1.05 s) | 19 MB |
| czkawka | 207 ms (206 ms … 208 ms) | 1.75 s (1.72 s … 1.77 s) | 21 MB |
| fclones | 248 ms (240 ms … 270 ms) | 1.53 s (1.51 s … 1.56 s) | 15 MB |

| Duplicates: few large files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 120 ms (118 ms … 123 ms) | 3.25 s (3.04 s … 3.26 s) | 6.0 MB |
| fclones | 185 ms (183 ms … 192 ms) | 3.23 s (3.22 s … 3.24 s) | 7.3 MB |
| czkawka | 242 ms (223 ms … 262 ms) | 3.29 s (3.29 s … 3.30 s) | 18 MB |

Versions: Diskghost v0.16.0, Diskghost (the version before) v0.15.0, dust v1.2.8, dua v3.2.0, gdu v6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones v0.35.0 (GitHub has no checksum of its file).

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
| Measured | 2026-12-26 20:46 UTC |

<picture><source media="(prefers-color-scheme: dark)" srcset="result/time-windows-dark.svg"><img alt="Time on Windows; the figures are in the tables below" src="result/time-windows-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/memory-windows-dark.svg"><img alt="Memory on Windows; the figures are in the tables below" src="result/memory-windows-light.svg" width="860"></picture>

<details>
<summary><b>All figures</b></summary>

The middle one of all runs, in brackets the fastest and the slowest.

| Many folders | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost scan** | 287 ms (275 ms … 340 ms) | 4.17 s (3.94 s … 4.35 s) | 26 MB |
| dua | 377 ms (372 ms … 396 ms) | 4.12 s (4.05 s … 4.77 s) | 18 MB |
| gdu | 493 ms (488 ms … 537 ms) | 4.33 s (4.24 s … 4.66 s) | 19 MB |
| **Diskghost scan --mft** | 511 ms (503 ms … 536 ms) | 410 ms (398 ms … 435 ms) | 108 MB |
| **Diskghost du** | 1.66 s (1.63 s … 1.71 s) | 8.15 s (8.03 s … 8.59 s) | 16 MB |
| pdu | 2.24 s (2.21 s … 2.26 s) | 8.69 s (8.40 s … 8.77 s) | 5.1 MB |
| dust | 2.44 s (2.39 s … 2.48 s) | 8.47 s (8.33 s … 9.34 s) | 50 MB |

| Few folders, many files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| dua | 49 ms (44 ms … 51 ms) | 123 ms (115 ms … 130 ms) | 14 MB |
| **Diskghost scan** | 52 ms (49 ms … 58 ms) | 133 ms (121 ms … 146 ms) | 20 MB |
| gdu | 96 ms (95 ms … 104 ms) | 171 ms (157 ms … 182 ms) | 24 MB |
| **Diskghost scan --mft** | 431 ms (396 ms … 442 ms) | 345 ms (333 ms … 394 ms) | 109 MB |
| **Diskghost du** | 1.04 s (1.03 s … 1.06 s) | 3.87 s (3.87 s … 3.97 s) | 15 MB |
| pdu | 1.35 s (1.34 s … 1.42 s) | 4.76 s (4.70 s … 5.31 s) | 5.0 MB |
| dust | 1.46 s (1.41 s … 1.49 s) | 4.82 s (4.79 s … 4.87 s) | 24 MB |

| Duplicates: many small files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 620 ms (536 ms … 647 ms) | 5.62 s (5.46 s … 5.88 s) | 23 MB |
| czkawka | 805 ms (739 ms … 875 ms) | 8.60 s (8.34 s … 8.70 s) | 28 MB |
| fclones | 1.29 s (1.20 s … 1.31 s) | 6.64 s (6.59 s … 6.92 s) | 19 MB |

| Duplicates: few large files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 227 ms (223 ms … 239 ms) | 3.10 s (3.09 s … 3.11 s) | 9.8 MB |
| fclones | 298 ms (285 ms … 312 ms) | 6.35 s (6.26 s … 6.90 s) | 10 MB |
| czkawka | 334 ms (315 ms … 364 ms) | 3.15 s (3.11 s … 3.15 s) | 21 MB |

Versions: Diskghost v0.16.0, Diskghost (the version before) v0.15.0, dust v1.2.8, dua v3.2.0, gdu v6.0.0, pdu 0.24.1, czkawka 12.0.2, fclones v0.35.0 (GitHub has no checksum of its file).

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
| Measured | 2026-12-26 22:29 UTC |

<picture><source media="(prefers-color-scheme: dark)" srcset="result/time-macos-dark.svg"><img alt="Time on macOS; the figures are in the tables below" src="result/time-macos-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/memory-macos-dark.svg"><img alt="Memory on macOS; the figures are in the tables below" src="result/memory-macos-light.svg" width="860"></picture>

- pdu: only released for Intel: it ran translated (Rosetta), which costs it time.
- fclones: its releases have no program for macOS.

<details>
<summary><b>All figures</b></summary>

The middle one of all runs, in brackets the fastest and the slowest.

| Many folders | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| dua | 327 ms (296 ms … 768 ms) | 283 ms (264 ms … 423 ms) | 9.2 MB |
| **Diskghost scan** | 333 ms (279 ms … 428 ms) | 337 ms (307 ms … 444 ms) | 18 MB |
| **Diskghost du** | 342 ms (289 ms … 454 ms) | 420 ms (323 ms … 454 ms) | 7.5 MB |
| gdu | 433 ms (343 ms … 584 ms) | 463 ms (420 ms … 1.13 s) | 23 MB |
| dust | 730 ms (567 ms … 1.20 s) | 806 ms (710 ms … 1.05 s) | 61 MB |
| pdu | 1.25 s (1.09 s … 2.36 s) | 1.49 s (1.26 s … 1.67 s) | 5.9 MB |

| Few folders, many files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost du** | 49 ms (48 ms … 61 ms) | 50 ms (49 ms … 51 ms) | 10 MB |
| dua | 53 ms (51 ms … 75 ms) | 58 ms (52 ms … 81 ms) | 8.7 MB |
| **Diskghost scan** | 59 ms (57 ms … 93 ms) | 63 ms (59 ms … 118 ms) | 19 MB |
| gdu | 72 ms (65 ms … 121 ms) | 77 ms (67 ms … 105 ms) | 25 MB |
| dust | 95 ms (94 ms … 112 ms) | 99 ms (95 ms … 121 ms) | 28 MB |
| pdu | 366 ms (305 ms … 567 ms) | 482 ms (425 ms … 566 ms) | 6.3 MB |

| Duplicates: many small files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 358 ms (330 ms … 386 ms) | 1.11 s (1.00 s … 2.67 s) | 27 MB |
| czkawka | 605 ms (456 ms … 691 ms) | 1.72 s (1.65 s … 1.91 s) | 28 MB |

| Duplicates: few large files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 380 ms (348 ms … 496 ms) | 823 ms (516 ms … 1.64 s) | 8.9 MB |
| czkawka | 1.07 s (899 ms … 1.40 s) | 1.58 s (1.20 s … 1.78 s) | 17 MB |

Versions: Diskghost v0.16.0, Diskghost (the version before) v0.15.0, dust v1.2.8, dua v3.2.0, gdu v6.0.0, pdu 0.24.1, czkawka 12.0.2.

</details>

## Diskghost v0.16.0 against v0.15.0

Both ran by turns in the same measurement. **Bold** is what is certain: the middle values lie further apart than the fastest and the slowest run of either version, and more than 5 %, in at least five runs of each. *Not certain*: there are fewer runs, or they lie apart only where the fastest and the slowest run of each are left out, so a stray run, or chance, can be the reason. Only what is certain stands at the top of this page.

<details>
<summary><b>Each measurement</b></summary>

| System | Folder |  | Command | Time | Memory |
| --- | --- | --- | --- | --- | --- |
| Linux | Many folders | read before | Diskghost du | 119 ms → 120 ms, the same | 4.4 MB → 4.6 MB, the same |
| Linux | Many folders | read for the first time | Diskghost du | 461 ms → 453 ms, the same | – |
| Linux | Few folders, many files | read before | Diskghost du | 55 ms → 55 ms, the same | 7.8 MB → 8.0 MB, the same |
| Linux | Few folders, many files | read for the first time | Diskghost du | 223 ms → 231 ms, the same | – |
| Linux | Duplicates: many small files | read before | Diskghost dupes | 212 ms → 181 ms, **▼ 15 % faster** | 27 MB → 19 MB, **▼ 29 % less** |
| Linux | Duplicates: many small files | read for the first time | Diskghost dupes | 1.55 s → 1.04 s, **▼ 33 % faster** | – |
| Linux | Duplicates: few large files | read before | Diskghost dupes | 138 ms → 120 ms, **▼ 13 % faster** | 142 MB → 6.0 MB, **▼ 96 % less** |
| Linux | Duplicates: few large files | read for the first time | Diskghost dupes | 3.23 s → 3.25 s, the same | – |
| Windows | Many folders | read before | Diskghost du | 1.69 s → 1.66 s, the same | 16 MB → 16 MB, the same |
| Windows | Many folders | read before | Diskghost scan --mft | 596 ms → 511 ms, **▼ 14 % faster** | 105 MB → 108 MB, the same |
| Windows | Many folders | read for the first time | Diskghost du | 8.15 s → 8.15 s, the same | – |
| Windows | Many folders | read for the first time | Diskghost scan --mft | 415 ms → 410 ms, the same | – |
| Windows | Few folders, many files | read before | Diskghost du | 1.06 s → 1.04 s, the same | 15 MB → 15 MB, the same |
| Windows | Few folders, many files | read before | Diskghost scan --mft | 595 ms → 431 ms, **▼ 28 % faster** | 105 MB → 109 MB, the same |
| Windows | Few folders, many files | read for the first time | Diskghost du | 3.89 s → 3.87 s, the same | – |
| Windows | Few folders, many files | read for the first time | Diskghost scan --mft | 365 ms → 345 ms, the same | – |
| Windows | Duplicates: many small files | read before | Diskghost dupes | 994 ms → 620 ms, **▼ 38 % faster** | 25 MB → 23 MB, **▼ 9 % less** |
| Windows | Duplicates: many small files | read for the first time | Diskghost dupes | 10.06 s → 5.62 s, **▼ 44 % faster** | – |
| Windows | Duplicates: few large files | read before | Diskghost dupes | 430 ms → 227 ms, **▼ 47 % faster** | 141 MB → 9.8 MB, **▼ 93 % less** |
| Windows | Duplicates: few large files | read for the first time | Diskghost dupes | 3.11 s → 3.10 s, the same | – |
| macOS | Many folders | read before | Diskghost du | 528 ms → 342 ms, the same | 7.5 MB → 7.5 MB, the same |
| macOS | Many folders | read for the first time | Diskghost du | 683 ms → 420 ms, ▼ 39 % faster, not certain | – |
| macOS | Few folders, many files | read before | Diskghost du | 80 ms → 49 ms, ▼ 38 % faster, not certain | 10 MB → 10 MB, the same |
| macOS | Few folders, many files | read for the first time | Diskghost du | 100 ms → 50 ms, ▼ 50 % faster, not certain | – |
| macOS | Duplicates: many small files | read before | Diskghost dupes | 388 ms → 358 ms, the same | 32 MB → 27 MB, **▼ 16 % less** |
| macOS | Duplicates: many small files | read for the first time | Diskghost dupes | 1.51 s → 1.11 s, the same | – |
| macOS | Duplicates: few large files | read before | Diskghost dupes | 369 ms → 380 ms, the same | 131 MB → 8.9 MB, **▼ 93 % less** |
| macOS | Duplicates: few large files | read for the first time | Diskghost dupes | 1.02 s → 823 ms, the same | – |

</details>

## Over time

<picture><source media="(prefers-color-scheme: dark)" srcset="result/over-time-linux-dark.svg"><img alt="Time over 2 results on Linux" src="result/over-time-linux-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/over-time-windows-dark.svg"><img alt="Time over 2 results on Windows" src="result/over-time-windows-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/over-time-macos-dark.svg"><img alt="Time over 2 results on macOS" src="result/over-time-macos-light.svg" width="860"></picture>

## How it is measured

- **When**: once a day it is asked whether any of the programs has a new release, and right after a release of Diskghost. Only then everything is measured, and all of it anew. A system that GitHub had no machine for is measured alone, once there is one, and put to the others of that result.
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

- [2026-12-26 14-43-11](archived/2026-12-26_14-43-11/README.md)
