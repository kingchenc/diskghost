"""python -m unittest (in this folder): the scripts over tiny folders, with made-up programs."""

import contextlib
import copy
import datetime
import html
import io
import json
import os
import re
import shutil
import sys
import tempfile
import unittest
import xml.dom.minidom
from pathlib import Path

import charts
import measure
import need
import write

DEFINED = json.loads((Path(__file__).parent / "programs.json").read_text(encoding="utf-8"))
NOW = datetime.datetime(2030, 1, 2, tzinfo=datetime.timezone.utc)

# A program for each: some are right, the others fail in each way there is.
FAKE = r'''
import hashlib, json, os, sys, time
name, args = sys.argv[1], sys.argv[2:]
if "--version" in args: sys.exit(0)
folder = next(a for a in args if os.path.isdir(a))
files = [os.path.join(at, f) for at, _, fs in os.walk(folder) for f in fs]
size = sum(map(os.path.getsize, files))
groups = {}
if "dupes" in args or "dup" in args or "group" in args:
    for f in files:
        groups.setdefault(hashlib.sha256(open(f, "rb").read()).hexdigest(), []).append(f)
    groups = [g for g in groups.values() if len(g) > 1]
if name.startswith("diskghost"):
    if "scan" in args:
        used = size if os.name == "nt" else sum(os.lstat(f).st_blocks * 512 for f in files)
        print(json.dumps({"total_files": len(files), "total_size": used, "engine": "walk", "mft_fallback": "no administrator"}))
    elif "du" in args: print(json.dumps({"paths": [{"length": size}]}))
    else: print(json.dumps({"groups": [{"files": g, "size": os.path.getsize(g[0])} for g in groups]}))
elif name == "dust": print("error: unexpected argument '--output-json' found", file=sys.stderr); sys.exit(2)
elif name == "dua": print(f"\x1b[32m  5 b\x1b[39m {folder}/one\n\x1b[32m  {size} b\x1b[39m total")
elif name == "gdu": print(size - 7, folder)
elif name == "pdu": time.sleep(60)
elif name == "czkawka": open(args[args.index("--compact-file-to-save") + 1], "w").write("another form")
elif name == "fclones":
    n = sum(len(g) - 1 for g in groups); b = sum((len(g) - 1) * os.path.getsize(g[0]) for g in groups)
    print(json.dumps({"header": {"stats": {"group_count": len(groups), "redundant_file_count": n, "redundant_file_size": b}}}))
'''

NAMES = {
    "kingchenc/diskghost": "diskghost-x86_64-unknown-linux-gnu diskghost-x86_64-pc-windows-msvc.exe diskghost-aarch64-apple-darwin",
    "bootandy/dust": "dust-v1.0.0-x86_64-unknown-linux-gnu.tar.gz dust-v1.0.0-x86_64-pc-windows-msvc.zip dust-v1.0.0-aarch64-apple-darwin.tar.gz",
    "Byron/dua-cli": "dua-v1.0.0-x86_64-unknown-linux-musl.tar.gz dua-v1.0.0-x86_64-pc-windows-msvc.zip dua-v1.0.0-aarch64-apple-darwin.tar.gz",
    "dundee/gdu": "gdu_linux_amd64.tgz gdu_windows_amd64.exe.zip gdu_darwin_arm64.tgz",
    "KSXGitHub/parallel-disk-usage": "pdu-x86_64-unknown-linux-gnu pdu-x86_64-pc-windows-msvc.exe pdu-x86_64-apple-darwin",
    "qarmin/czkawka": "linux_czkawka_cli_x86_64 windows_czkawka_cli.exe mac_czkawka_cli_arm64",
    "pkolaczk/fclones": "fclones-1.0.0-linux-glibc-x86_64.tar.gz fclones-1.0.0-windows-x86_64.zip",
}


def release(version, names, days=2, **more):
    at = (NOW - datetime.timedelta(days=days)).isoformat().replace("+00:00", "Z")
    assets = [
        {"name": n, "browser_download_url": f"https://x/{n}", "size": 1, "digest": "sha256:ab"}
        for n in names.split()
    ]
    return {
        "tag_name": version, "published_at": at, "draft": False, "prerelease": False,
        "assets": assets, **more,
    }


def plan_with(change=None):
    """The plan, where GitHub says these releases of the programs."""
    of = {repo: [release("v1.0.0", n), release("v0.9.0", n, days=30)] for repo, n in NAMES.items()}
    of.update(change or {})
    ask = lambda path: of[re.fullmatch(r"repos/(.+)/releases\?per_page=20", path)[1]]
    return need.plan_of(DEFINED, ask, NOW)


class Need(unittest.TestCase):
    def test_a_run_only_where_a_release_is_new(self):
        plan = plan_with()
        self.assertEqual(plan["programs"]["diskghost-before"]["version"], "v0.9.0")
        self.assertNotIn("dust-before", plan["programs"])
        self.assertEqual(need.reasons(plan, None), ["the first run"])
        last = {"method": DEFINED["method"], "versions": need.versions(plan)}
        self.assertEqual(need.reasons(plan, last), [])
        newer = plan_with({"dundee/gdu": [release("v1.1.0", NAMES["dundee/gdu"])]})
        self.assertEqual(need.reasons(newer, last), ["gdu v1.0.0 → v1.1.0"])
        other = {**last, "method": 0}
        self.assertEqual(need.reasons(plan, other), ["it is measured in another way now"])

    def test_a_release_without_its_files_waits_and_then_counts(self):
        def chosen(days):
            new, old = release("v2.0.0", "other", days=days), release("v1.0.0", NAMES["dundee/gdu"], days=9)
            return plan_with({"dundee/gdu": [new, old]})["programs"]["gdu"]

        self.assertEqual(chosen(0.1)["version"], "v1.0.0")
        self.assertEqual((chosen(1)["version"], chosen(1)["files"]), ("v2.0.0", {}))

    def test_drafts_and_tests_are_none_and_silence_stops_nothing(self):
        n = NAMES["dundee/gdu"]
        gdu = [release("v3", n, prerelease=True), release("v2", n, draft=True), release("v1", n, days=5)]
        plan = plan_with({"dundee/gdu": gdu, "bootandy/dust": None})
        self.assertEqual(plan["programs"]["gdu"]["version"], "v1")
        self.assertNotIn("dust", plan["programs"])
        self.assertEqual(len(plan["unknown"]), 1)


class Whole(unittest.TestCase):
    """Measured, written, measured again: with programs that fail in every way."""

    @classmethod
    def setUpClass(cls):
        cls.dir = Path(tempfile.mkdtemp(prefix="bench-test-")).resolve()
        (cls.dir / "fake.py").write_text(FAKE, encoding="utf-8")
        cls.limit, measure.TIME_LIMIT = measure.TIME_LIMIT, 3
        cls.plan = {**plan_with(), "why": ["a try"]}
        with contextlib.redirect_stdout(io.StringIO()):
            cls.raw = measure.measure(DEFINED, cls.plan, cls.dir / "run", True, cls.load)

    @classmethod
    def tearDownClass(cls):
        measure.TIME_LIMIT = cls.limit
        shutil.rmtree(cls.dir, ignore_errors=True)

    @classmethod
    def load(cls, key, program, release, into):
        if key == "diskghost-before":
            raise measure.Failed("its file does not fit the checksum GitHub has of it")
        into.mkdir(exist_ok=True)
        windows = os.name == "nt"
        out = into / (f"{program}.cmd" if windows else program)
        head, rest = ("@", "%*") if windows else ("#!/bin/sh\nexec ", '"$@"')
        out.write_text(f'{head}"{sys.executable}" "{cls.dir / "fake.py"}" {program} {rest}\n')
        out.chmod(0o755)
        return out, "ab"

    def note(self, task, folder="many_folders"):
        fits = (n for n in self.raw["notes"] if (n["task"], n["set"]) == (task, folder))
        return next(fits, None)

    def test_one_that_fails_is_noted_and_the_others_go_on(self):
        self.assertIn("ended with code 2: error: unexpected argument", self.note("dust")["failed"])
        self.assertIn("not done after 3 seconds", self.note("pdu")["failed"])
        self.assertIn("has another form", self.note("czkawka", "many_small")["failed"])
        self.assertIn("says", self.note("gdu")["wrong"])
        if os.name == "nt":
            self.assertIn("no administrator", self.note("diskghost-mft")["failed"])
        for folder, good in (
            ("many_folders", "diskghost"), ("many_folders", "diskghost-du"), ("many_folders", "dua"),
            ("few_large", "diskghost"), ("many_small", "diskghost"), ("few_large", "fclones"),
        ):
            self.assertIsNone(self.note(good, folder), good)
        done = {(r["set"], r["task"]) for r in self.raw["runs"]}
        self.assertIn(("large_folders", "gdu"), done)
        self.assertNotIn(("large_folders", "dust"), done)
        self.assertEqual(self.raw["programs"]["diskghost-before"]["state"], "failed")
        self.assertTrue(all(len(r["seconds"]) == 2 and all(r["seconds"]) for r in self.raw["runs"]))
        self.assertTrue(self.raw["machine"]["cores"])

    def test_the_result_is_written_and_the_last_one_archived_unchanged(self):
        root = self.dir / "repo"
        root.mkdir()
        raws = {s: copy.deepcopy(self.raw) for s in write.SYSTEMS}
        write.write(root, DEFINED, self.plan, raws)
        first = {p.name: p.read_bytes() for p in (root / "result").iterdir()}
        said = (root / "README.md").read_text(encoding="utf-8")
        self.assertEqual(len(first), 13)
        for part in (
            "Needs update", "unexpected argument", "A try with tiny folders", "None yet",
            "Processor", "one result so far", "⚠",
        ):
            self.assertIn(part, said)
        dust = [n for n in said.splitlines() if n.startswith("> - dust")]
        self.assertEqual(len(dust), 1)
        self.assertIn("on Linux, Windows, macOS (many folders; few folders, many files):", dust[0])
        for r in raws.values():
            r["taken"] = "2030-02-03T04:05:06+00:00"
        write.write(root, DEFINED, self.plan, raws)
        into = next((root / "archived").iterdir())
        self.assertRegex(into.name, r"^\d{4}-\d\d-\d\d_\d\d-\d\d-\d\d$")
        kept = {p.name: p.read_bytes() for p in into.iterdir() if p.name != "README.md"}
        self.assertEqual(kept, first)
        self.assertNotIn('"result/', (into / "README.md").read_text(encoding="utf-8"))
        said = (root / "README.md").read_text(encoding="utf-8")
        self.assertIn(f"archived/{into.name}/README.md", said)
        self.assertIn("over-time-linux", said)
        # What is committed: the page, the new result, the old one at its new place.
        git = lambda *a: write.git(root, "-c", "user.name=t", "-c", "user.email=t@t", "-c", "core.hooksPath=", *a)
        git("init", "-q")
        self.assertEqual((len(write.changes(root)[0]), write.changes(root)[1]), (1 + 19 + 14, []))
        git("-c", "commit.gpgsign=false", "commit", "-qm", "x")
        (root / "result/time-linux-dark.svg").unlink()
        self.assertEqual(write.changes(root), ([], [{"path": "result/time-linux-dark.svg"}]))
        # A third of the same moment is put beside, never over.
        write.write(root, DEFINED, self.plan, raws)
        write.write(root, DEFINED, self.plan, raws)
        self.assertEqual(len(list((root / "archived").iterdir())), 3)
        for svg in (root / "result").glob("*.svg"):
            xml.dom.minidom.parse(str(svg))
        said = (root / "README.md").read_text(encoding="utf-8")
        for file in re.findall(r'(?:src|srcset)="([^"]+)"', said):
            self.assertTrue((root / file).exists(), file)

    def test_a_machine_that_broke_off_is_said(self):
        root = self.dir / "part"
        root.mkdir()
        write.write(root, DEFINED, self.plan, {"linux": self.raw})
        said = (root / "README.md").read_text(encoding="utf-8")
        self.assertIn("Windows: no machine of GitHub's was to be had, or it broke off", said)
        with self.assertRaises(SystemExit):
            write.write(root, DEFINED, self.plan, {})
        self.assertTrue((root / "result/result.json").exists())


class Said(unittest.TestCase):
    def slower(self, new, old, memory=(100, 100)):
        def run(task, times, mb):
            how = {"set": "many_folders", "mode": "warm", "task": task}
            return {**how, "seconds": times, "memory": [mb << 20] * 3}

        runs = [run("diskghost", new, memory[0]), run("diskghost-before", old, memory[1])]
        one = {"runs": runs, "notes": [], "programs": {}}
        return write.before_part({"systems": {"linux": one}}, DEFINED)[1]

    def test_slower_counts_only_beyond_the_runs(self):
        self.assertEqual(self.slower([1.0, 1.1, 1.3], [1.0, 1.05, 1.2]), [])
        self.assertEqual(self.slower([1.04] * 3, [1.0] * 3), [])
        self.assertEqual(self.slower([0.5] * 3, [1.0] * 3), [])
        self.assertIn("50 % slower", self.slower([1.5, 1.5, 1.52], [1.0, 1.0, 1.02])[0])
        self.assertIn("20 % more memory", self.slower([1.0] * 3, [1.0] * 3, (120, 100))[0])
        # One run that hangs behind neither makes it slower nor hides that it is.
        self.assertEqual(self.slower([1.0] * 4 + [9.0], [1.0] * 5), [])
        self.assertIn("50 % slower", self.slower([1.5] * 4 + [9.0], [1.0] * 5)[0])

    def test_words_of_others_stay_words(self):
        said = write.words("a|b <img src=x> [l](https://x) @someone `c`\n# d")
        for bad in ("|", "<", "[", "@", "`", "\n", "://"):
            self.assertNotIn(bad, said)
        self.assertEqual(write.words(None), "unknown")
        self.assertEqual(write.words("CPU @ 2 GHz, x86_64 & more_"), "CPU &#64; 2 GHz, x86_64 &#38; more&#95;")
        # Each sign once: read as a page shows it, it is what was said.
        for said in ("x86_64", "_a_ #1 & <b> | c* `d` [e] ~f~", "&#95; &amp;", "a \\ b"):
            shown = write.words(said)
            self.assertEqual(html.unescape(shown), said)
            self.assertNotRegex(shown, r"[<>|*`~\[\]\\]|&(?!#\d+;)|(?<!\w)_|_(?!\w)")
        self.assertEqual([write.number(v) for v in (float("nan"), "5", True, -1)], [None] * 4)

    def test_numbers_in_words(self):
        said = [write.seconds(v) for v in (0, 0.0042, 0.123, 1.5, 120)]
        self.assertEqual(said, ["0", "4.2 ms", "123 ms", "1.50 s", "120 s"])
        self.assertEqual([write.megabytes(v * (1 << 20)) for v in (2.5, 1234)], ["2.5 MB", "1,234 MB"])

    def test_the_folders_are_the_same_each_time(self):
        with tempfile.TemporaryDirectory() as d:
            seen = []
            for n in "ab":
                root = Path(d) / n
                root.mkdir()
                seen.append(measure.many_small(root, True))
        self.assertEqual(seen[0], seen[1])
        self.assertEqual(seen[0]["groups"], 10)

    def test_a_disk_is_known_by_the_kernel(self):
        with tempfile.TemporaryDirectory() as d:
            disk = Path(d) / "nvme0n1"
            for file, text in (("device/model", "Some NVMe  \n"), ("queue/rotational", "0\n"), ("nvme0n1p1/partition", "1\n")):
                (disk / file).parent.mkdir(parents=True, exist_ok=True)
                (disk / file).write_text(text)
            self.assertEqual(measure.linux_drive(disk / "nvme0n1p1"), "Some NVMe, SSD")
            (disk / "queue/rotational").write_text("1\n")
            (disk / "device/model").unlink()
            self.assertEqual(measure.linux_drive(disk), "virtual disk, hard disk (as the system says)")
            with self.assertRaises(OSError):
                measure.linux_drive(disk / "none")

    def test_folders_counted_in_are_no_wrong_answer(self):
        known = {"bytes": 1000, "folder_bytes": 300, "root_bytes": 40}
        said = [measure.says_bytes(v, known) for v in (1000, 1300, 1260, 999, 1040)]
        self.assertEqual([s is None for s in said], [True, True, True, False, False])
        self.assertIsNone(measure.dua("\x1b[32m 40 b\x1b[39m a\n 1260 b total\n", known))

    def test_labels_keep_apart_and_scales_are_round(self):
        for marks in ([10, 11, 12, 80], [170, 169, 168, 167, 170, 20, 170], [0, 0, 1]):
            at = charts.spread(marks, 14, 0, 170)
            self.assertEqual(sorted(range(len(at)), key=lambda i: at[i]), sorted(range(len(at)), key=lambda i: marks[i]))
            self.assertTrue(0 <= min(at) and max(at) <= 170, at)
            at.sort()
            self.assertTrue(all(b - a > 13.9 for a, b in zip(at, at[1:])), at)
        for most in (0.0003, 0.9, 37, 1200):
            self.assertGreaterEqual(charts.ticks(most)[-1], most)
            self.assertLessEqual(len(charts.ticks(most)), 6)


if __name__ == "__main__":
    unittest.main()
class Slow(unittest.TestCase):
    """One that stays below the limit of a single run each time, and still takes too long."""

    def measure(self, share, whole):
        slow = "import sys, time\ntime.sleep(0 if '--version' in sys.argv else float(sys.argv[1]))\nprint(7)\n"
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as d:
            d = Path(d).resolve()
            (d / "slow.py").write_text(slow, encoding="utf-8")

            def load(key, program, release, into):
                into.mkdir(exist_ok=True)
                windows = os.name == "nt"
                out = into / (f"{program}.cmd" if windows else program)
                head, rest = ("@", "%*") if windows else ("#!/bin/sh\nexec ", '"$@"')
                wait = 1.2 if program == "gdu" else 0
                out.write_text(f'{head}"{sys.executable}" "{d / "slow.py"}" {wait} {rest}\n')
                out.chmod(0o755)
                return out, "ab"

            two = {"usage": [{"id": k, "program": k, "args": ["{folder}"], "reads": "first_number"} for k in ("gdu", "dua")]}
            plan = {"programs": {k: v for k, v in plan_with()["programs"].items() if k in ("gdu", "dua")}}
            kept = measure.SETS, measure.SHARE, measure.WHOLE
            measure.SETS, measure.SHARE, measure.WHOLE = measure.SETS[:1], share, whole
            try:
                with contextlib.redirect_stdout(io.StringIO()):
                    return measure.measure({**DEFINED, **two}, plan, d / "run", True, load)
            finally:
                measure.SETS, measure.SHARE, measure.WHOLE = kept

    def test_one_that_uses_up_its_share_is_noted_and_the_others_stay(self):
        raw = self.measure(share=3, whole=3600)
        failed = {n["task"]: n["failed"] for n in raw["notes"] if "failed" in n}
        self.assertEqual(list(failed), ["gdu"])
        self.assertIn("too slow: its runs over this folder took more than 3 seconds", failed["gdu"])
        self.assertEqual([(r["task"], len(r["seconds"])) for r in raw["runs"]], [("dua", 2)])

    def test_when_all_the_time_is_gone_a_result_is_there(self):
        raw = self.measure(share=300, whole=0)
        self.assertEqual({n["task"] for n in raw["notes"] if "no time was left" in n.get("failed", "")}, {"gdu", "dua"})
        self.assertEqual(raw["runs"], [])
        self.assertTrue(raw["machine"]["cores"])

    def test_all_of_it_ends_well_inside_the_time_of_the_job(self):
        flow = (Path(__file__).parents[1] / ".github/workflows/benchmark.yml").read_text(encoding="utf-8")
        jobs = [int(m) for m in re.findall(r"timeout-minutes: (\d+)", flow)]
        self.assertEqual(jobs.count(90), 2)
        self.assertLessEqual(measure.WHOLE + measure.TIME_LIMIT, 70 * 60)
        self.assertRegex(flow, r"(?m)^cache-mode: none$")


