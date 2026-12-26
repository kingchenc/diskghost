"""Try a change before it is released: commits of Diskghost against each other.

attempt.py TRY OUT : TRY is a JSON file like this, OUT gets the figures

    {"commits": [["0.15.0", "v0.15.0"], ["read whole", "3f2c1ab"]],
     "tasks": ["diskghost"], "others": ["fclones"], "sets": ["many_small"]}

Each commit is built here, and all of them run by turns in one measurement, just as the
releases do: the same folders, rounds and rules. Each is held against the one named before
it. `tasks` (which of our commands), `others` and `sets` may be left out: then it is our
ordinary commands, no other program, and every folder.

`sets` can also name two folders that only stand here: `middle`, files of 64 KB to 1 MB of
which each has the length of another one and every second pair is equal, and `huge`, two
equal files of 768 MB.

A push to a branch `try-...` that holds such a `try.json` does it on all three systems. The
figures lie at that run alone: no result of this branch knows of them.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import measure
import need
import write

HERE = Path(__file__).resolve().parent


def nothing_yet():
    return dict.fromkeys(("files", "bytes", "groups", "redundant", "redundant_bytes"), 0)


def middle(root, small):
    known, n = nothing_yet(), measure.Numbers(5)
    for pair in range(20 if small else 700):
        size = 65_536 + n.below(983_040)
        first = measure.block(pair)[:size]
        for copy in range(2):
            other = copy and pair % 2
            content = first[: size // 2] + b"other" + first[size // 2 + 5 :] if other else first
            measure.write(root / f"{pair:04}-{copy}.bin", content, known)
        if not pair % 2:
            measure.copies(known, size, 2)
    return known


def huge(root, small):
    known = nothing_yet()
    blocks = [measure.block(i) for i in range(32)]
    for name in ("1.bin", "2.bin"):
        with open(root / name, "wb") as f:
            for i in range(24 * (1 if small else 32)):
                f.write(blocks[i % 32])
        known["files"] += 1
        known["bytes"] += (root / name).stat().st_size
    measure.copies(known, known["bytes"] // 2, 2)
    return known


ONLY_HERE = {
    "middle": ("Duplicates: middle-sized files", "duplicates", middle),
    "huge": ("Duplicates: two huge files", "duplicates", huge),
}


def build(commits, base):
    """Each commit's program, by its key."""
    out = {}
    env = {**os.environ, "CARGO_TARGET_DIR": str(base / "target")}
    for i, (name, commit) in enumerate(commits):
        tree = base / f"tree-{i}"
        call = lambda *c, at=HERE: subprocess.run(c, cwd=at, env=env, check=True)
        call("git", "worktree", "add", "--quiet", "--detach", str(tree), commit)
        call("cargo", "build", "--release", "--locked", "-p", "diskghost", at=tree)
        program = "diskghost.exe" if measure.WINDOWS else "diskghost"
        out[f"commit-{i}"] = base / f"{i}-{program}"
        shutil.copy2(base / "target/release" / program, out[f"commit-{i}"])
        print(f"built {name} ({commit})", flush=True)
    return out


def with_commits(defined, asked):
    """What is measured: our commands once for each commit, and the others asked for."""
    ours = {f"commit-{i}": name for i, (name, _) in enumerate(asked["commits"])}
    programs = {k: {**defined["programs"]["diskghost"], "name": n} for k, n in ours.items()}
    programs |= {k: defined["programs"][k] for k in asked.get("others", [])}
    out = {"programs": programs}
    for kind in ("usage", "duplicates"):
        out[kind] = []
        for t in defined[kind]:
            if t["program"] == "diskghost" and t["id"] in asked.get("tasks", ["diskghost"]):
                out[kind] += [
                    {**t, "id": f"{t['id']}/{k}", "program": k, "of": t["id"]} for k in ours
                ]
            elif t["program"] in programs:
                out[kind].append(t)
    return out


def said(result, defined):
    """The figures as tables: each commit beside the one before it."""
    out = [f"### {write.SYSTEMS[result['system']]}: time and memory"]
    if result["cold"] != "ok":
        out.append(f"For the first time: {write.words(result['cold'])}")
    for name, (says, kind) in write.SETS.items():
        rows = []
        for mode, how in write.MODES.items():
            before = {}
            for t in defined[kind]:
                run = write.find(result, name, mode, t["id"])
                if not run:
                    continue
                ours = t.get("of")
                cells = [how, t.get("name", "") if ours else "", defined["programs"][t["program"]]["name"]]
                for what, say in (("seconds", write.seconds), ("memory", write.megabytes)):
                    v = run[what]
                    cell = f"{say(write.middle(run, what))} ({say(min(v))} … {say(max(v))})" if v else "–"
                    got = ours and ours in before and write.compared(run, before[ours], what)
                    if got:
                        by = abs(got["now"] / got["before"] - 1) * 100
                        mark = {"same": "the same", "more": f"▲ {by:.0f} %", "less": f"▼ {by:.0f} %"}[got["is"]]
                        sure = got["is"] != "same" and not got["maybe"]
                        cell += f", **{mark}**" if sure else f", {mark}" + ", not certain" * (got["is"] != "same")
                    cells.append(cell)
                rows.append(cells)
                if ours:
                    before[ours] = run
        if rows:
            out += [f"#### {says}", write.table(["", "Command", "", "Time", "Memory"], rows, right=(3, 4))]
    wrong = [f"- {n['set']}, {n['task']}: {write.words(n.get('failed') or n.get('wrong'))}" for n in result["notes"]]
    return "\n\n".join(out + (["\n".join(wrong)] if wrong else [])) + "\n"


def main():
    asked = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    defined = json.loads((HERE / "programs.json").read_text(encoding="utf-8"))
    base = Path(tempfile.mkdtemp(prefix="try-", dir=os.environ.get("RUNNER_TEMP"))).resolve()
    built = build(asked["commits"], base)
    tried = with_commits(defined, asked)
    others = {k: p for k, p in tried["programs"].items() if k not in built}
    plan = {"programs": {}}
    for i, (_, commit) in enumerate(asked["commits"]):
        file = {"name": f"built from {commit}", "sha256": None}
        plan["programs"][f"commit-{i}"] = {"version": commit, "files": {measure.SYSTEM: file}}
    if others:
        plan["programs"] |= need.plan_of({**defined, "programs": others})["programs"]

    def load(key, program, release, into):
        return (built[key], "") if key in built else measure.load(key, program, release, into)

    if "sets" in asked:
        more = [(k, kind, make) for k, (_, kind, make) in ONLY_HERE.items()]
        measure.SETS = [s for s in [*measure.SETS, *more] if s[0] in asked["sets"]]
        write.SETS |= {k: (says, kind) for k, (says, kind, _) in ONLY_HERE.items()}
    result = measure.measure(tried, plan, base / "measured", False, load)
    Path(sys.argv[2]).write_text(json.dumps(result), encoding="utf-8")
    text = said(result, tried)
    print(text)
    if "GITHUB_STEP_SUMMARY" in os.environ:
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as f:
            f.write(text)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
