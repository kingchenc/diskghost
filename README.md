# Diskghost, measured

How fast is [Diskghost](https://github.com/kingchenc/diskghost), and how much memory does it need - beside other programs for the same work? All of them run on the same machine, by turns, over the same folders. The numbers stand here as they came out, also where another program is faster.

**2026-12-27 04:57 UTC** · measured on GitHub's machines · because: diskghost v0.16.0 → v0.17.0

> [!WARNING]
> **Diskghost v0.17.0 is worse than v0.16.0 in 1 of the measurements:**
> - Diskghost du on Windows, many folders, read before: 13 % more memory (16 MB → 18 MB)

> Not compared with the version before: Linux: many folders (Diskghost scan); few folders, many files (Diskghost scan). Windows: many folders (Diskghost scan); few folders, many files (Diskghost scan). macOS: many folders (Diskghost scan); few folders, many files (Diskghost scan).

> [!NOTE]
> **Needs update** - these did not run, the others went on:
> - Diskghost (the version before) v0.16.0 on Linux, Windows, macOS (many folders; few folders, many files): it ended with code 2: error: the argument '--no-mft' cannot be used multiple times

## At a glance

Time of Diskghost's ordinary command, `diskghost scan` or `diskghost dupes`, and its place among the programs. *Read before*: the system still has the folder in memory. *Read for the first time*: it has to come from the drive.

| Folder |  | Linux | Windows | macOS |
| --- | --- | --- | --- | --- |
| Many folders | read before | 3rd of 5, 161 ms<br>fastest: gdu 136 ms | **1st** of 5, 140 ms<br>next: dua 170 ms | 2nd of 5, 461 ms<br>fastest: dua 459 ms |
| Many folders | read for the first time | **1st** of 5, 436 ms<br>next: gdu 531 ms | **1st** of 5, 1.77 s<br>next: dua 1.79 s | 3rd of 5, 749 ms<br>fastest: dua 513 ms |
| Few folders, many files | read before | 2nd of 5, 69 ms<br>fastest: pdu 66 ms | 2nd of 5, 33 ms<br>fastest: dua 31 ms | 2nd of 5, 134 ms<br>fastest: dua 110 ms |
| Few folders, many files | read for the first time | **1st** of 5, 217 ms<br>next: gdu 226 ms | **1st** of 5, 56 ms<br>next: dua 57 ms | **1st** of 5, 116 ms<br>next: dua 132 ms |
| Duplicates: many small files | read before | **1st** of 3, 164 ms<br>next: czkawka 184 ms | **1st** of 3, 297 ms<br>next: czkawka 440 ms | **1st** of 2, 652 ms<br>next: czkawka 1.10 s |
| Duplicates: many small files | read for the first time | **1st** of 3, 1.04 s<br>next: fclones 1.49 s | **1st** of 3, 2.30 s<br>next: fclones 2.72 s | **1st** of 2, 3.13 s<br>next: czkawka 3.71 s |
| Duplicates: few large files | read before | **1st** of 3, 118 ms<br>next: fclones 180 ms | 2nd of 3, 107 ms<br>fastest: fclones 98 ms | **1st** of 2, 729 ms<br>next: czkawka 1.61 s |
| Duplicates: few large files | read for the first time | 2nd of 3, 3.25 s<br>fastest: fclones 3.24 s | **1st** of 3, 2.39 s<br>next: czkawka 2.47 s | **1st** of 2, 1.23 s<br>next: czkawka 2.12 s |

## Linux

| Machine |  |
| --- | --- |
| Processor | AMD EPYC 9V74 80-Core Processor (x86_64) |
| Cores | 4 for this run |
| Memory | 15.6 GB |
| System | Ubuntu 26.04.1 LTS, Linux 7.0.0-1024-azure |
| GitHub's image | ubuntu26 20261214.36.1 |
| Drive | MSFT NVMe Accelerator v1.0, SSD, 155 GB, ext4 |
| Measured | 2026-12-27 04:57 UTC |

<picture><source media="(prefers-color-scheme: dark)" srcset="result/time-linux-dark.svg"><img alt="Time on Linux; the figures are in the tables below" src="result/time-linux-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/memory-linux-dark.svg"><img alt="Memory on Linux; the figures are in the tables below" src="result/memory-linux-light.svg" width="860"></picture>

<details>
<summary><b>All figures</b></summary>

The middle one of all runs, in brackets the fastest and the slowest.

| Many folders | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost du** | 115 ms (115 ms … 116 ms) | 416 ms (403 ms … 431 ms) | 4.5 MB |
| gdu | 136 ms (133 ms … 139 ms) | 531 ms (526 ms … 573 ms) | 21 MB |
| pdu | 154 ms (153 ms … 155 ms) | 672 ms (664 ms … 741 ms) | 3.8 MB |
| **Diskghost scan** | 161 ms (153 ms … 166 ms) | 436 ms (420 ms … 482 ms) | 44 MB |
| dust | 195 ms (193 ms … 196 ms) | 732 ms (710 ms … 776 ms) | 54 MB |
| dua | 267 ms (262 ms … 278 ms) | 719 ms (712 ms … 810 ms) | 3.8 MB |

| Few folders, many files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost du** | 52 ms (51 ms … 63 ms) | 204 ms (202 ms … 209 ms) | 8.0 MB |
| pdu | 66 ms (66 ms … 82 ms) | 227 ms (226 ms … 229 ms) | 4.0 MB |
| **Diskghost scan** | 69 ms (69 ms … 81 ms) | 217 ms (214 ms … 218 ms) | 16 MB |
| gdu | 76 ms (75 ms … 84 ms) | 226 ms (222 ms … 234 ms) | 21 MB |
| dust | 83 ms (82 ms … 85 ms) | 247 ms (244 ms … 259 ms) | 24 MB |
| dua | 136 ms (130 ms … 151 ms) | 259 ms (257 ms … 267 ms) | 4.5 MB |

| Duplicates: many small files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 164 ms (163 ms … 168 ms) | 1.04 s (1.02 s … 1.06 s) | 19 MB |
| czkawka | 184 ms (183 ms … 204 ms) | 1.74 s (1.74 s … 1.75 s) | 21 MB |
| fclones | 235 ms (217 ms … 251 ms) | 1.49 s (1.45 s … 1.51 s) | 15 MB |

| Duplicates: few large files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 118 ms (116 ms … 121 ms) | 3.25 s (3.04 s … 3.27 s) | 6.0 MB |
| fclones | 180 ms (179 ms … 184 ms) | 3.24 s (3.22 s … 3.26 s) | 7.2 MB |
| czkawka | 241 ms (221 ms … 261 ms) | 3.28 s (3.26 s … 3.30 s) | 18 MB |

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
| Measured | 2026-12-27 04:57 UTC |

<picture><source media="(prefers-color-scheme: dark)" srcset="result/time-windows-dark.svg"><img alt="Time on Windows; the figures are in the tables below" src="result/time-windows-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/memory-windows-dark.svg"><img alt="Memory on Windows; the figures are in the tables below" src="result/memory-windows-light.svg" width="860"></picture>

<details>
<summary><b>All figures</b></summary>

The middle one of all runs, in brackets the fastest and the slowest.

| Many folders | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost scan** | 140 ms (137 ms … 148 ms) | 1.77 s (1.73 s … 1.84 s) | 26 MB |
| dua | 170 ms (163 ms … 192 ms) | 1.79 s (1.71 s … 1.82 s) | 18 MB |
| gdu | 214 ms (196 ms … 258 ms) | 1.89 s (1.79 s … 2.05 s) | 20 MB |
| **Diskghost scan --mft** | 581 ms (568 ms … 600 ms) | 517 ms (512 ms … 521 ms) | 107 MB |
| **Diskghost du** | 715 ms (699 ms … 766 ms) | 3.42 s (3.38 s … 3.64 s) | 18 MB |
| pdu | 854 ms (828 ms … 865 ms) | 3.50 s (3.45 s … 3.56 s) | 5.1 MB |
| dust | 968 ms (949 ms … 1.01 s) | 3.71 s (3.54 s … 3.75 s) | 51 MB |

| Few folders, many files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| dua | 31 ms (28 ms … 32 ms) | 57 ms (56 ms … 59 ms) | 14 MB |
| **Diskghost scan** | 33 ms (30 ms … 38 ms) | 56 ms (54 ms … 58 ms) | 18 MB |
| gdu | 58 ms (55 ms … 63 ms) | 83 ms (75 ms … 86 ms) | 24 MB |
| **Diskghost du** | 486 ms (468 ms … 502 ms) | 1.59 s (1.53 s … 1.65 s) | 16 MB |
| **Diskghost scan --mft** | 520 ms (510 ms … 527 ms) | 471 ms (466 ms … 481 ms) | 107 MB |
| pdu | 534 ms (497 ms … 572 ms) | 1.90 s (1.87 s … 2.03 s) | 5.0 MB |
| dust | 604 ms (549 ms … 650 ms) | 1.99 s (1.97 s … 2.02 s) | 25 MB |

| Duplicates: many small files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 297 ms (243 ms … 380 ms) | 2.30 s (2.19 s … 2.54 s) | 23 MB |
| czkawka | 440 ms (378 ms … 544 ms) | 3.78 s (3.61 s … 3.93 s) | 27 MB |
| fclones | 525 ms (420 ms … 661 ms) | 2.72 s (2.64 s … 2.76 s) | 19 MB |

| Duplicates: few large files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| fclones | 98 ms (93 ms … 113 ms) | 2.49 s (2.44 s … 2.56 s) | 11 MB |
| **Diskghost dupes** | 107 ms (102 ms … 133 ms) | 2.39 s (2.39 s … 2.45 s) | 9.7 MB |
| czkawka | 200 ms (198 ms … 223 ms) | 2.47 s (2.46 s … 2.49 s) | 21 MB |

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
| Measured | 2026-12-27 05:02 UTC |

<picture><source media="(prefers-color-scheme: dark)" srcset="result/time-macos-dark.svg"><img alt="Time on macOS; the figures are in the tables below" src="result/time-macos-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/memory-macos-dark.svg"><img alt="Memory on macOS; the figures are in the tables below" src="result/memory-macos-light.svg" width="860"></picture>

- pdu: only released for Intel: it ran translated (Rosetta), which costs it time.
- fclones: its releases have no program for macOS.

<details>
<summary><b>All figures</b></summary>

The middle one of all runs, in brackets the fastest and the slowest.

| Many folders | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| dua | 459 ms (406 ms … 606 ms) | 513 ms (477 ms … 903 ms) | 9.2 MB |
| **Diskghost scan** | 461 ms (407 ms … 549 ms) | 749 ms (631 ms … 1.51 s) | 18 MB |
| **Diskghost du** | 536 ms (445 ms … 575 ms) | 656 ms (442 ms … 1.13 s) | 7.6 MB |
| gdu | 691 ms (524 ms … 803 ms) | 721 ms (622 ms … 932 ms) | 23 MB |
| dust | 1.10 s (901 ms … 1.42 s) | 2.22 s (1.21 s … 3.38 s) | 61 MB |
| pdu | 1.96 s (1.65 s … 3.61 s) | 2.34 s (1.86 s … 4.04 s) | 5.9 MB |

| Few folders, many files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| dua | 110 ms (78 ms … 128 ms) | 132 ms (78 ms … 154 ms) | 8.8 MB |
| **Diskghost du** | 112 ms (82 ms … 177 ms) | 116 ms (108 ms … 167 ms) | 10 MB |
| **Diskghost scan** | 134 ms (105 ms … 150 ms) | 116 ms (99 ms … 168 ms) | 18 MB |
| gdu | 136 ms (97 ms … 193 ms) | 155 ms (144 ms … 246 ms) | 25 MB |
| dust | 220 ms (203 ms … 280 ms) | 165 ms (129 ms … 281 ms) | 28 MB |
| pdu | 509 ms (459 ms … 733 ms) | 1.16 s (803 ms … 1.30 s) | 6.4 MB |

| Duplicates: many small files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 652 ms (561 ms … 908 ms) | 3.13 s (2.19 s … 3.46 s) | 26 MB |
| czkawka | 1.10 s (1.01 s … 1.35 s) | 3.71 s (2.84 s … 4.83 s) | 28 MB |

| Duplicates: few large files | Read before | Read for the first time | Memory |
| --- | ---: | ---: | ---: |
| **Diskghost dupes** | 729 ms (581 ms … 1.12 s) | 1.23 s (890 ms … 1.94 s) | 9.0 MB |
| czkawka | 1.61 s (1.27 s … 2.02 s) | 2.12 s (1.81 s … 2.25 s) | 17 MB |

Versions: Diskghost v0.17.0, Diskghost (the version before) v0.16.0, dust v1.2.8, dua v3.2.0, gdu v6.0.0, pdu 0.24.1, czkawka 12.0.2.

</details>

## Diskghost v0.17.0 against v0.16.0

Both ran by turns in the same measurement. **Bold** is what is certain: the middle values lie further apart than the fastest and the slowest run of either version, and more than 5 %, in at least five runs of each. *Not certain*: there are fewer runs, or they lie apart only where the fastest and the slowest run of each are left out, so a stray run, or chance, can be the reason. Only what is certain stands at the top of this page.

<details open>
<summary><b>Each measurement</b></summary>

| System | Folder |  | Command | Time | Memory |
| --- | --- | --- | --- | --- | --- |
| Linux | Many folders | read before | Diskghost du | 115 ms → 115 ms, the same | 4.5 MB → 4.5 MB, the same |
| Linux | Many folders | read for the first time | Diskghost du | 423 ms → 416 ms, the same | – |
| Linux | Few folders, many files | read before | Diskghost du | 52 ms → 52 ms, the same | 8.0 MB → 8.0 MB, the same |
| Linux | Few folders, many files | read for the first time | Diskghost du | 202 ms → 204 ms, the same | – |
| Linux | Duplicates: many small files | read before | Diskghost dupes | 166 ms → 164 ms, the same | 19 MB → 19 MB, the same |
| Linux | Duplicates: many small files | read for the first time | Diskghost dupes | 1.04 s → 1.04 s, the same | – |
| Linux | Duplicates: few large files | read before | Diskghost dupes | 119 ms → 118 ms, the same | 6.0 MB → 6.0 MB, the same |
| Linux | Duplicates: few large files | read for the first time | Diskghost dupes | 3.25 s → 3.25 s, the same | – |
| Windows | Many folders | read before | Diskghost du | 724 ms → 715 ms, the same | 16 MB → 18 MB, **▲ 13 % more** |
| Windows | Many folders | read before | Diskghost scan --mft | 534 ms → 581 ms, ▲ 9 % slower, not certain | 107 MB → 107 MB, the same |
| Windows | Many folders | read for the first time | Diskghost du | 3.44 s → 3.42 s, the same | – |
| Windows | Many folders | read for the first time | Diskghost scan --mft | 517 ms → 517 ms, the same | – |
| Windows | Few folders, many files | read before | Diskghost du | 488 ms → 486 ms, the same | 15 MB → 16 MB, the same |
| Windows | Few folders, many files | read before | Diskghost scan --mft | 479 ms → 520 ms, ▲ 9 % slower, not certain | 107 MB → 107 MB, the same |
| Windows | Few folders, many files | read for the first time | Diskghost du | 1.66 s → 1.59 s, the same | – |
| Windows | Few folders, many files | read for the first time | Diskghost scan --mft | 471 ms → 471 ms, the same | – |
| Windows | Duplicates: many small files | read before | Diskghost dupes | 276 ms → 297 ms, the same | 22 MB → 23 MB, the same |
| Windows | Duplicates: many small files | read for the first time | Diskghost dupes | 2.28 s → 2.30 s, the same | – |
| Windows | Duplicates: few large files | read before | Diskghost dupes | 109 ms → 107 ms, the same | 9.9 MB → 9.7 MB, the same |
| Windows | Duplicates: few large files | read for the first time | Diskghost dupes | 2.40 s → 2.39 s, the same | – |
| macOS | Many folders | read before | Diskghost du | 536 ms → 536 ms, the same | 7.5 MB → 7.6 MB, the same |
| macOS | Many folders | read for the first time | Diskghost du | 880 ms → 656 ms, the same | – |
| macOS | Few folders, many files | read before | Diskghost du | 106 ms → 112 ms, the same | 10 MB → 10 MB, the same |
| macOS | Few folders, many files | read for the first time | Diskghost du | 108 ms → 116 ms, the same | – |
| macOS | Duplicates: many small files | read before | Diskghost dupes | 656 ms → 652 ms, the same | 27 MB → 26 MB, the same |
| macOS | Duplicates: many small files | read for the first time | Diskghost dupes | 2.44 s → 3.13 s, the same | – |
| macOS | Duplicates: few large files | read before | Diskghost dupes | 625 ms → 729 ms, the same | 9.0 MB → 9.0 MB, the same |
| macOS | Duplicates: few large files | read for the first time | Diskghost dupes | 1.24 s → 1.23 s, the same | – |

</details>

## Over time

<picture><source media="(prefers-color-scheme: dark)" srcset="result/over-time-linux-dark.svg"><img alt="Time over 3 results on Linux" src="result/over-time-linux-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/over-time-windows-dark.svg"><img alt="Time over 3 results on Windows" src="result/over-time-windows-light.svg" width="860"></picture>

<picture><source media="(prefers-color-scheme: dark)" srcset="result/over-time-macos-dark.svg"><img alt="Time over 3 results on macOS" src="result/over-time-macos-light.svg" width="860"></picture>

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

- [2026-12-26 20-46-47](archived/2026-12-26_20-46-47/README.md)
- [2026-12-26 14-43-11](archived/2026-12-26_14-43-11/README.md)
