"""python -m unittest (in this folder): the scripts over tiny folders, with made-up programs."""

import collections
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
import textwrap
import unittest
import xml.dom.minidom
from pathlib import Path
from unittest import mock

import attempt
import charts
import measure
import need
import readme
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


def measured(seconds=1.0, tasks=None, small=False, taken="2030-01-02T03:04:05+00:00", **more):
    """What a machine says, all in order: each task (or `tasks`) over each folder."""
    runs = [
        {"set": s, "mode": m, "task": t["id"] + b, "seconds": [seconds] * measure.TIMES[m], "memory": [9 << 20] * measure.TIMES[m]}
        for s, (_, kind) in write.SETS.items()
        for m in write.MODES
        for t in DEFINED[kind]
        for b in (("", "-before") if t["program"] == "diskghost" else ("",))
        if "only" not in t and (tasks is None or t["id"] + b in tasks)
    ]
    ok = {"version": "v1.0.0", "file": "f", "state": "ok", "sha256": "ab", "checked": True}
    raw = {
        "taken": taken, "small": small, "cold": "ok", "machine": {"cores": 4}, "notes": [], "runs": runs,
        "programs": {k: dict(ok) for k in [*DEFINED["programs"], "diskghost-before"]},
        "sets": {s: {"files": 1, "bytes": 2} for s in write.SETS},
    }
    return {**raw, **more}


class Readme(unittest.TestCase):
    def result(self, **changed):
        """Two systems; `changed`: what a task needs in every folder of the first."""
        systems = {"windows": measured(), "macos": measured(seconds=2.5)}
        for run in systems["windows"]["runs"]:
            if run["task"] in changed:
                run["seconds"] = [changed[run["task"]]] * len(run["seconds"])
        systems["macos"]["programs"]["fclones"]["state"] = "no build"
        return {"systems": systems}

    def test_the_part_has_every_figure_and_no_picture(self):
        said = readme.part(self.result(diskghost=0.0558, dua=0.0561, gdu=0.0579, dust=1.234, **{"diskghost-before": 0.001}), DEFINED)
        self.assertTrue(said.startswith(readme.BEGIN) and said.strip().endswith(readme.END))
        # Below a second in milliseconds: else two that differ would seem the same.
        for figure in ("56&nbsp;ms", "58&nbsp;ms", "1.23&nbsp;s", "2.50&nbsp;s", "9&nbsp;MB"):
            self.assertIn(f">{figure}<", said)
        # Within the best one's own middle half and 5 percent is a draw; the version before is no part.
        self.assertNotIn(">1&nbsp;ms<", said)
        row = next(l for l in said.splitlines() if l.startswith("<tr><td><b>Diskghost</b></td>"))
        self.assertEqual(row.count("🥇 <b>56&nbsp;ms</b>"), 4)
        self.assertEqual(said.count("<h4>"), 6)
        self.assertEqual(said.count("<details open>"), 1)
        self.assertIn("🪟 <b>Windows</b></td><td><b>8 of 8</b>", said)
        self.assertIn("beside dua, gdu, pdu, dust, czkawka and fclones, all", said)
        self.assertEqual(said.count("fclones has no download for macOS."), 1)
        self.assertNotIn("<img", said)
        for tag in ("table", "details", "tr", "td", "p", "sub"):
            self.assertEqual(len(re.findall(f"<{tag}[ >]", said)), said.count(f"</{tag}>"), tag)

    def test_who_is_behind_gets_no_medal_and_no_lead(self):
        said = readme.part(self.result(dua=0.5, czkawka=0.5), DEFINED)
        self.assertIn("🪟 <b>Windows</b></td><td><b>0 of 8</b></td><td>–</td>", said)
        # Runs that lie far apart make no draw of 5 percent and more.
        self.assertEqual(readme.first({"a": {"seconds": [1, 1, 9, 9, 9]}, "b": {"seconds": [9.5]}}, "seconds")[1], {"a"})
        self.assertEqual(readme.first({"a": {"seconds": [1.0, 1.0, 1.1]}, "b": {"seconds": [1.04]}}, "seconds")[1], {"a", "b"})
        self.assertEqual(readme.first({}, "seconds"), ({}, set()))

    def test_it_goes_into_the_readme_once(self):
        old = 'x <a href="#install">Install</a> y\n\n---\n\n## Install\n\nz\n'
        one, two = (readme.part(self.result(dua=v), DEFINED) for v in (0.3, 0.4))
        new = readme.put_into(old, one)
        self.assertEqual(new, 'x <a href="#-how-fast-is-it">How fast</a> · <a href="#install">Install</a> y\n\n---\n\n' + one + "\n## Install\n\nz\n")
        again = readme.put_into(new, two)
        self.assertEqual(again, new.replace(one, two))
        with self.assertRaises(SystemExit):
            readme.put_into("another", one)


class Page(unittest.TestCase):
    def page(self, raws, **plan):
        """The page written from these, on top of what the last call of a test wrote."""
        if not hasattr(self, "root"):
            holder = tempfile.TemporaryDirectory()
            self.addCleanup(holder.cleanup)
            self.root = Path(holder.name)
        write.write(self.root, DEFINED, {**plan_with(), "why": ["a try"], **plan}, copy.deepcopy(raws))
        return (self.root / "README.md").read_text(encoding="utf-8")

    def test_no_slower_is_said_only_where_it_was_measured(self):
        every = {s: measured() for s in write.SYSTEMS}
        every["windows"]["runs"] += [{**r, "task": r["task"].replace("diskghost", "diskghost-mft", 1)} for r in every["windows"]["runs"] if r["set"] in ("many_folders", "large_folders") and r["task"] in ("diskghost", "diskghost-before")]
        said = self.page(every)
        self.assertIn("Where both were measured, Diskghost v1.0.0 is not slower", said)
        self.assertNotIn("Not compared", said)
        # Two systems gone, and ours crashed in one folder, or in one way of reading it.
        one = copy.deepcopy(every["linux"])
        one["runs"] = [
            r for r in one["runs"]
            if not (r["task"] == "diskghost" and (r["set"] == "many_small" or (r["set"], r["mode"]) == ("few_large", "cold")))
        ]
        said = self.page({"linux": one})
        self.assertIn(
            "Not compared with the version before: Linux: duplicates: many small files (Diskghost dupes); "
            "duplicates: few large files (Diskghost dupes, read for the first time). Windows: all of it. macOS: all of it.",
            said,
        )
        self.assertNotIn("nowhere", said)

    def test_where_reading_for_the_first_time_broke_off_is_said_with_what_is_missing(self):
        one = measured(cold="not to the end: no rights")
        dupes = {t["id"] for t in DEFINED["duplicates"]}
        # In the third round of a folder: some have two runs of it, the last folder has none.
        one["runs"] = [r for r in one["runs"] if (r["set"], r["mode"]) != ("few_large", "cold")]
        cut = [r for r in one["runs"] if (r["set"], r["mode"]) == ("many_small", "cold")]
        for r in cut:
            r["seconds"] = r["seconds"][:2]
        said = self.page({"linux": one})
        self.assertIn("- Reading for the first time broke off: no rights. Without it: duplicates: few large files.", said)
        self.assertNotIn("Nothing was read for the first time", said)
        self.assertRegex(said, r"- Fewer runs than the others have: duplicates: many small files, read for the first time: 2 instead of 5 \(")
        self.assertIn(
            "Linux: duplicates: few large files (Diskghost dupes, read for the first time)", said.split("## At a glance")[0]
        )
        # One program alone is without it: it is named, and not the folder as a whole.
        one["runs"] += [{**r, "set": "few_large"} for r in cut if r["task"] in dupes and r["task"] != "fclones"]
        self.assertIn("Without it: duplicates: few large files (fclones).", self.page({"linux": one}))
        # Before the first one: then there is nothing of it.
        one["runs"] = [r for r in one["runs"] if r["mode"] == "warm"]
        said = self.page({"linux": one})
        self.assertIn("- Nothing was read for the first time: not to the end: no rights.", said)
        self.assertNotIn("first time broke off", said)
        self.assertNotIn("Fewer runs", said)

    def test_a_run_alone_is_never_certain_and_is_said(self):
        one = measured(0.054)
        for r in one["runs"]:
            if r["task"].startswith("diskghost") and (r["set"], r["mode"]) == ("many_folders", "warm"):
                r["seconds"] = [0.054 if r["task"].endswith("-before") else 0.060]
        said = self.page({"linux": one})
        self.assertNotIn("is worse than", said)
        self.assertIn("▲ 11 % slower, not certain", said)
        self.assertIn("- Fewer runs than the others have: many folders, read before: 1 instead of 9 (", said)
        self.assertNotIn("Fewer runs", self.page({"linux": measured()}))

    def test_no_version_before_is_said(self):
        alone = measured(tasks=[t["id"] for k in ("usage", "duplicates") for t in DEFINED[k]])
        said = self.page({s: alone for s in write.SYSTEMS})
        self.assertIn("**Not compared with the version before**: in no folder", said)
        self.assertNotIn("is not slower", said)

    def test_nothing_a_machine_says_gets_onto_the_page_as_it_is(self):
        bad = "[click](https://evil.example) <img src=x> |"
        fields = "processor architecture system image drive file_system cores memory drive_size other".split()
        raw = measured(
            machine={f: bad for f in fields}, cold=bad,
            notes=[{"set": "many_folders", "task": "dust", "failed": bad}, {"set": "many_folders", "task": "gdu", "wrong": bad}],
        )
        for p in raw["programs"].values():
            p["version"] = bad
        raw["programs"]["dua"].update(state="failed", why=bad)
        said = self.page({"linux": raw}, why=[bad])
        for part in ("](https://evil", "<img src=x", "https://evil.example"):
            self.assertNotIn(part, said)
        self.assertIn("| Cores | unknown |", said)
        self.assertIn("| Cores | 4 for this run |", self.page({"linux": measured()}))

    def test_only_what_was_measured_the_same_way_is_drawn_in_a_line(self):
        def lines():
            return (self.root / "result/over-time-linux-light.svg").read_text(encoding="utf-8")

        self.page({"linux": measured(taken="2030-01-01T00:00:00+00:00")}, method=0)
        said = self.page({"linux": measured(10.0, taken="2030-01-02T00:00:00+00:00")}, method=1)
        self.assertIn("1 earlier result was measured in another way", said)
        self.assertIn("one result so far that was measured this way", said)
        self.assertFalse((self.root / "result/over-time-linux-light.svg").exists())
        said = self.page({"linux": measured(11.0, taken="2030-01-03T00:00:00+00:00")}, method=1)
        self.assertIn("1 earlier result was measured in another way", said)
        self.assertIn("2 results", lines())
        self.assertNotIn("2030-01-01", lines())

    def test_a_page_is_shown_once_more_and_its_figures_stay(self):
        said = self.page({s: measured() for s in write.SYSTEMS})
        kept = (self.root / "result/result.json").read_bytes()
        (self.root / "README.md").write_text("old", encoding="utf-8")
        write.show(self.root, DEFINED, json.loads(kept))
        self.assertEqual((self.root / "README.md").read_text(encoding="utf-8"), said)
        self.assertEqual((self.root / "result/result.json").read_bytes(), kept)
        self.assertFalse((self.root / "archived").exists())


class Need(unittest.TestCase):
    def test_ours_comes_with_the_version_before_it_where_nothing_answers(self):
        last = {"plan": plan_with()["programs"]}
        plan = plan_with({"kingchenc/diskghost": None, "dundee/gdu": None})
        self.assertNotIn("diskghost", plan["programs"])
        need.carried(plan, last, DEFINED)
        self.assertEqual(plan["programs"], last["plan"])
        # One that did answer keeps its own.
        newer = plan_with({"kingchenc/diskghost": [release("v2.0.0", NAMES["kingchenc/diskghost"])]})
        need.carried(newer, last, DEFINED)
        self.assertEqual(newer["programs"]["diskghost"]["version"], "v2.0.0")
        self.assertNotIn("diskghost-before", newer["programs"])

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

    def test_a_system_that_is_missing_is_measured_alone(self):
        """No machine was free for it: nothing is new, and still it is not there."""
        full = {"systems": dict.fromkeys(("linux", "windows", "macos"), {})}
        self.assertEqual(need.not_there(full), [])
        self.assertEqual(need.not_there(None), [])
        self.assertEqual(need.not_there({"systems": {"linux": {}, "windows": {}}}), ["macos"])
        self.assertEqual(set(DEFINED["machines"]), set(need.SYSTEMS))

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
        self.assertEqual(len(first), 14)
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
        self.assertEqual((len(write.changes(root)[0]), write.changes(root)[1]), (1 + 20 + 15, []))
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

    def test_a_system_that_was_missing_is_put_into_the_same_result(self):
        root = self.dir / "later"
        root.mkdir()
        raws = {s: copy.deepcopy(self.raw) for s in write.SYSTEMS}
        mac = raws.pop("macos")
        mac["taken"] = "2030-01-03T01:02:03+00:00"
        write.write(root, DEFINED, self.plan, raws)
        file = root / "result/result.json"
        before = json.loads(file.read_text(encoding="utf-8"))
        plan = {**self.plan, "completes": True, "systems": ["macos"], "why": ["macOS was not measured"]}
        with self.assertRaises(SystemExit):
            write.write(root, DEFINED, plan, {})
        newer = copy.deepcopy(plan)
        newer["programs"]["dust"]["version"] = "v7.7.7"
        with self.assertRaises(SystemExit):
            write.write(root, DEFINED, newer, {"macos": mac})
        self.assertEqual(json.loads(file.read_text(encoding="utf-8")), before)
        write.write(root, DEFINED, plan, {"macos": mac})
        after = json.loads(file.read_text(encoding="utf-8"))
        self.assertEqual(list(after["systems"]), list(write.SYSTEMS))
        self.assertEqual(after["why"], [*self.plan["why"], "macOS was not measured"])
        self.assertEqual(after["systems"].pop("macos")["taken"], mac["taken"])
        self.assertEqual({**after, "why": before["why"]}, before, "the rest is as it was")
        self.assertFalse((root / "archived").exists())
        self.assertTrue((root / "result/time-macos-dark.svg").exists())
        self.assertNotIn("no machine of GitHub's was to be had", (root / "README.md").read_text(encoding="utf-8"))

    def test_a_machine_that_broke_off_is_said(self):
        root = self.dir / "part"
        root.mkdir()
        write.write(root, DEFINED, self.plan, {"linux": self.raw})
        said = (root / "README.md").read_text(encoding="utf-8")
        self.assertIn("Windows: no machine of GitHub's was to be had, or it broke off", said)
        with self.assertRaises(SystemExit):
            write.write(root, DEFINED, self.plan, {})
        self.assertTrue((root / "result/result.json").exists())


class Attempt(unittest.TestCase):
    def test_commits_stand_beside_the_one_before_them(self):
        asked = {"commits": [["old", "v1"], ["new", "abc"], ["newer", "def"]], "others": ["fclones"]}
        tried = attempt.with_commits(DEFINED, asked)
        self.assertEqual([t["id"] for t in tried["usage"]], [f"diskghost/commit-{i}" for i in range(3)])
        self.assertEqual([t["id"] for t in tried["duplicates"]], [f"diskghost/commit-{i}" for i in range(3)] + ["fclones"])
        times = {"diskghost/commit-0": 1.0, "diskghost/commit-1": 0.5, "diskghost/commit-2": 0.5, "fclones": 0.7}
        runs = [
            {"set": "many_small", "mode": "warm", "task": k, "seconds": [v] * 9, "memory": [9 << 20] * 9}
            for k, v in times.items()
        ]
        said = attempt.said({"system": "linux", "cold": "not tried", "runs": runs, "notes": []}, tried)
        lines = [line for line in said.splitlines() if line.startswith("| read before")]
        self.assertEqual(len(lines), 4)
        self.assertIn("| old | 1.00 s (1.00 s … 1.00 s) |", lines[0])
        self.assertIn("**▼ 50 %**", lines[1])
        self.assertIn("(500 ms … 500 ms), the same |", lines[2])
        self.assertTrue(lines[3].endswith("| fclones | 700 ms (700 ms … 700 ms) | 9.0 MB (9.0 MB … 9.0 MB) |"), lines[3])

    def test_its_own_folders_hold_what_they_say(self):
        for make in (attempt.middle, attempt.huge):
            with tempfile.TemporaryDirectory() as d:
                known = make(Path(d), True)
                files = [f.read_bytes() for f in Path(d).iterdir()]
                self.assertEqual((known["files"], known["bytes"]), (len(files), sum(map(len, files))))
                self.assertEqual(known["redundant"], len(files) - len(set(files)))

    def test_what_is_tried_gets_into_no_result(self):
        flow = (Path(__file__).parents[1] / ".github/workflows/try.yml").read_text(encoding="utf-8")
        self.assertNotIn("contents: write", flow)
        self.assertRegex(flow, r"(?m)^cache-mode: none$")


def two_rounds(test, says, tasks, keys):
    """Programs that are all this script, measured over the first folder, and what they wrote
    into the file `log` beside it. The script knows by its first word which it is."""
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as d:
        d = Path(d).resolve()
        (d / "says.py").write_text(textwrap.dedent(says), encoding="utf-8")

        def load(key, program, release, into):
            into.mkdir(exist_ok=True)
            windows = os.name == "nt"
            out = into / (f"{key}.cmd" if windows else key)
            head, rest = ("@", "%*") if windows else ("#!/bin/sh\nexec ", '"$@"')
            out.write_text(f'{head}"{sys.executable}" "{d / "says.py"}" {key} {rest}\n')
            out.chmod(0o755)
            return out, "ab"

        plan = {"programs": {k: v for k, v in plan_with()["programs"].items() if k in keys}}
        test.assertEqual(set(plan["programs"]), set(keys))
        with contextlib.redirect_stdout(io.StringIO()), mock.patch.object(measure, "SETS", measure.SETS[:1]):
            result = measure.measure({**DEFINED, "usage": tasks}, plan, d / "run", True, load)
        log = d / "log"
        return result, log.read_text(encoding="utf-8").split() if log.exists() else []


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


class Said(unittest.TestCase):
    def slower(self, new, old, memory=(100, 100)):
        def run(task, times, mb):
            how = {"set": "many_folders", "mode": "warm", "task": task}
            return {**how, "seconds": times, "memory": [mb << 20] * len(times)}

        runs = [run("diskghost", new, memory[0]), run("diskghost-before", old, memory[1])]
        one = {"runs": runs, "notes": [], "programs": {}}
        self.table, slower = write.before_part({"systems": {"linux": one}}, DEFINED)
        return slower

    def test_slower_counts_only_beyond_the_runs(self):
        self.assertEqual(self.slower([1.0, 1.0, 1.1, 1.3, 1.3], [1.0, 1.0, 1.05, 1.2, 1.2]), [])
        self.assertEqual(self.slower([1.04] * 5, [1.0] * 5), [])
        self.assertEqual(self.slower([0.5] * 5, [1.0] * 5), [])
        self.assertIn("50 % slower", self.slower([1.5] * 4 + [1.52], [1.0] * 4 + [1.02])[0])
        self.assertIn("20 % more memory", self.slower([1.0] * 5, [1.0] * 5, (120, 100))[0])
        # Too few runs of either are never certain, however alike they are.
        for new, old in ((1, 1), (4, 9), (9, 4)):
            self.assertEqual(self.slower([1.5] * new, [1.0] * old, (120, 100)), [])
            self.assertIn("▲ 50 % slower, not certain", self.table)
            self.assertIn("▲ 20 % more, not certain", self.table)
        # One run that hangs behind neither makes it slower nor hides that it is.
        self.assertEqual(self.slower([1.0] * 4 + [9.0], [1.0] * 5), [])
        # Hidden it is not: it stands in the table, and is not called certain.
        self.assertEqual(self.slower([1.5] * 4 + [9.0], [1.0] * 5), [])
        self.assertIn("▲ 50 % slower, not certain", self.table)
        # What the same two releases said in three runs: 8 % slower, 11 % faster.
        near = ([0.58, 0.57, 0.59, 0.58, 0.51], [0.53, 0.54, 0.53, 0.52, 0.60])
        self.assertEqual(self.slower(*near), [])
        self.assertIn("slower, not certain", self.table)
        self.assertEqual(self.slower(*reversed(near)), [])
        self.assertIn("faster, not certain", self.table)
        self.assertIn("**▲ 42 % slower**", (self.slower([1.42, 1.4, 1.42, 1.42, 1.45], [1.0, 1.0, 1.0, 1.01, 0.99]), self.table)[1])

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

    def test_only_a_version_that_knows_a_word_is_given_it(self):
        with tempfile.TemporaryDirectory() as d:
            says = Path(d) / "scan"
            task = {"args": [str(says), "{folder}"], "if_known": ["--no-mft"]}
            for text, want in (("  --mft  --no-mft", ["--no-mft"]), ("  --mft", [])):
                says.write_text(f"print({text!r})")
                self.assertEqual(measure.known_words(sys.executable, task, dict(os.environ), Path(d)), want)
            self.assertEqual(measure.known_words("no such program", {"args": ["scan"]}, {}, Path(d)), [])

    def test_two_versions_that_know_a_word_are_each_given_it_once(self):
        says = """
            import sys
            if "--help" in sys.argv: print("--no-mft")
            elif sys.argv.count("--no-mft") > 1: sys.exit("it cannot be used multiple times")
            elif "--version" not in sys.argv: print(7)
        """
        task = {"id": "diskghost", "program": "diskghost", "args": ["{folder}"], "if_known": ["--no-mft"], "reads": "first_number"}
        result, _ = two_rounds(self, says, [task], ("diskghost", "diskghost-before"))
        self.assertEqual({r["task"] for r in result["runs"]}, {"diskghost", "diskghost-before"}, result["notes"])

    def test_each_runs_behind_each_other_one_about_equally_often(self):
        for n in range(2, 24):
            for rounds in {*measure.TIMES.values(), 2, 21}:
                orders = measure.in_turn(n, rounds)
                self.assertEqual([sorted(o) for o in orders], [list(range(n))] * rounds)
                # From one round into the next too.
                ran = [at for order in orders for at in order]
                behind = collections.Counter(zip(ran, ran[1:]))
                self.assertFalse([p for p in behind if p[0] == p[1]], (n, rounds))
                # The least there can be; one more where not every order is looked at.
                least = -(-rounds // (n - 1)) + (n > 6)
                self.assertLessEqual(max(behind.values()), least, (n, rounds))
        self.assertEqual((measure.in_turn(0, 2), measure.in_turn(1, 2)), ([[], []], [[0], [0]]))

    def test_the_rounds_are_measured_in_that_order(self):
        says = """
            import sys
            from pathlib import Path
            if "--version" not in sys.argv:
                with open(Path(__file__).with_name("log"), "a") as log: print(sys.argv[1], file=log)
                print(7)
        """
        keys = ["diskghost", "dust", "dua", "gdu"]
        tasks = [{"id": k, "program": k, "args": ["{folder}"], "reads": "first_number"} for k in keys]
        _, ran = two_rounds(self, says, tasks, keys)
        # The first time is not measured.
        want = keys + [keys[at] for order in measure.in_turn(4, 2) for at in order]
        self.assertEqual(ran[: len(want)], want)
        self.assertNotEqual(want[4:8], want[8:12])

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
