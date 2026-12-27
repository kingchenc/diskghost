"""Write the result down: tables, charts and the README, the last result archived.

write.py                        : the page and the charts of the result that is there, once
                                  more: after a change of this script, its figures untouched
write.py PLAN FOLDER            : from the measurements in FOLDER (one JSON a system)
write.py PLAN FOLDER --commit B : and as one commit on the branch B, by GitHub's API, so
                                  that GitHub signs it and no half of it is ever there

Runs no program of others. What the machines that did have said is data here: numbers
are looked at, words are cut and written as words.
"""

import base64
import datetime
import json
import math
import re
import shutil
import statistics
import subprocess
import sys
from pathlib import Path

import charts
from measure import BROKE_OFF, TIMES

HERE = Path(__file__).resolve().parent
SYSTEMS = {"linux": "Linux", "windows": "Windows", "macos": "macOS"}
SETS = {
    "many_folders": ("Many folders", "usage"),
    "large_folders": ("Few folders, many files", "usage"),
    "many_small": ("Duplicates: many small files", "duplicates"),
    "few_large": ("Duplicates: few large files", "duplicates"),
}
MODES = {"warm": "read before", "cold": "read for the first time"}
UNKNOWN = "unknown"
# With fewer runs of each nothing is certain: two of the same speed lie wholly apart by
# chance once in ten times with three runs each, with five once in a hundred and more.
ENOUGH = 5


# ------------------------------ numbers and words ------------------------------


def seconds(v):
    if v == 0:
        return "0"
    if v < 1:
        return f"{v * 1000:.0f} ms" if v >= 0.01 else f"{v * 1000:.1f} ms"
    return f"{v:.2f} s" if v < 100 else f"{v:.0f} s"


def megabytes(v):
    mb = v / (1 << 20)
    return f"{mb:.1f} MB" if mb < 10 else f"{mb:,.0f} MB"


def words(text, most=300):
    """What a machine or a program said, as nothing but words in a line of a table."""
    text = " ".join(str(text if text not in (None, "") else UNKNOWN).split())[:most]
    text = "".join(c for c in text if c.isprintable())
    text = re.sub(r"[\\`*{}\[\]<>|~&@]|(?<!\w)[_#]|[_#](?!\w)", lambda c: f"&#{ord(c[0])};", text)
    return text.replace("://", "&#58;//")


def number(v):
    good = isinstance(v, (int, float)) and not isinstance(v, bool)
    return v if good and math.isfinite(v) and 0 <= v < 1e15 else None


def checked(raw, defined):
    """What one machine measured, with nothing in it that is not known here."""
    known = {t["id"] for kind in ("usage", "duplicates") for t in defined[kind]}
    known |= {f"{k}-before" for k in known}
    runs = []
    for r in raw["runs"]:
        if r["task"] not in known or r["set"] not in SETS or r["mode"] not in MODES:
            continue
        times = [v for v in map(number, r["seconds"]) if v is not None]
        memory = [v for v in map(number, r["memory"]) if v]
        if times:
            runs.append({**{k: r[k] for k in ("set", "mode", "task")}, "seconds": times, "memory": memory})
    notes = [
        {k: str(n[k])[:300] for k in ("set", "task", "failed", "wrong") if k in n}
        for n in raw["notes"]
        if n["task"] in known and n["set"] in SETS
    ]
    programs = {
        k: {f: v.get(f) for f in ("version", "file", "state", "why", "sha256", "checked")}
        for k, v in raw["programs"].items()
        if k.removesuffix("-before") in defined["programs"]
    }
    sets = {
        k: {n: number(v.get(n)) for n in ("files", "bytes", "groups", "redundant", "redundant_bytes")}
        for k, v in raw["sets"].items()
        if k in SETS
    }
    return {
        "taken": datetime.datetime.fromisoformat(raw["taken"]).isoformat(timespec="seconds"),
        "small": bool(raw.get("small")),
        "cold": str(raw.get("cold"))[:300],
        "machine": {
            **{k: number(raw["machine"].get(k)) for k in ("cores", "memory", "drive_size")},
            **{
                k: raw["machine"].get(k) and str(raw["machine"][k])[:200]
                for k in ("processor", "architecture", "system", "image", "drive", "file_system")
            },
        },
        "programs": programs,
        "sets": sets,
        "runs": runs,
        "notes": notes,
    }


# ------------------------------ what comes of them ------------------------------


def middle(run, what="seconds"):
    return statistics.median(run[what]) if run and run[what] else None


def wide(values, stray=False):
    """How far the runs lie apart; `stray`: without the fastest and the slowest one."""
    v = sorted(values)
    v = v[1:-1] if stray and len(v) >= 5 else v
    return v[-1] - v[0]


def find(one, name, mode, task):
    fits = (r for r in one["runs"] if (r["set"], r["mode"], r["task"]) == (name, mode, task))
    return next(fits, None)


def read_first(one):
    """Whether anything was read for the first time: all of it, or until it broke off."""
    return one["cold"] == "ok" or any(r["mode"] == "cold" for r in one["runs"])


def tasks_of(defined, name, system=None):
    """The tasks for a folder, all or those of one system: (id, name, ours)."""
    for t in defined[SETS[name][1]]:
        if system is None or system in t.get("only", [system]):
            p = defined["programs"][t["program"]]
            yield t["id"], t.get("name", p["name"]), bool(p.get("ours"))


def ranked(one, defined, name, mode, what="seconds"):
    """(name, middle value, ours), the smallest first; who counts wrong is marked."""
    wrong = {n["task"] for n in one["notes"] if n["set"] == name and "wrong" in n}
    rows = []
    for key, says, ours in tasks_of(defined, name):
        value = middle(find(one, name, mode, key), what)
        if value is not None:
            rows.append((says + (" ⚠" if key in wrong else ""), value, ours))
    return sorted(rows, key=lambda r: r[1])


def compared(new, old, what):
    """Two that ran by turns: what each needs, and whether that is another amount.

    Another one for sure only where there are runs enough of both, and the middle values
    lie further apart than all runs of either: machines that others use too make differences of a tenth out of nothing. One
    stray run would hide a real one that way, so where they do without the fastest and
    the slowest it is `maybe`: shown, and never at the top."""
    if not new[what] or not old[what]:
        return None
    a, b = middle(old, what), middle(new, what)
    least = {"seconds": 0.002, "memory": 2 << 20}[what]
    beyond = lambda stray: abs(b - a) > max(
        wide(new[what], stray), wide(old[what], stray), 0.05 * a, least
    )
    few = min(len(new[what]), len(old[what])) < ENOUGH
    return {
        "before": a,
        "now": b,
        "is": "same" if not beyond(True) else "more" if b > a else "less",
        "maybe": few or not beyond(False),
    }


def against_before(result, defined):
    """Our release held against the one before it, both measured by turns in this run."""
    out = []
    for system, one in result["systems"].items():
        for name in SETS:
            for mode in MODES:
                for key, says, ours in tasks_of(defined, name):
                    new, old = (find(one, name, mode, k) for k in (key, f"{key}-before"))
                    if not ours or not new or not old:
                        continue
                    row = {"system": system, "set": name, "mode": mode, "task": says}
                    for what in ("seconds", "memory"):
                        # What they need is the same however the folder is read.
                        if what == "memory" and mode != "warm":
                            continue
                        got = compared(new, old, what)
                        if got:
                            row[what] = got
                    out.append(row)
    return out


def not_compared(result, defined):
    """Where our release was not held against the one before it, in words."""
    out = []
    for system, says in SYSTEMS.items():
        one = result["systems"].get(system)
        if one is None:
            out.append(f"{says}: all of it")
            continue
        # Where nothing at all was read for the first time, that is said once, below.
        modes = [m for m in MODES if m == "warm" or read_first(one)]
        left, any_there = [], False
        for name, (folder, _) in SETS.items():
            for key, task, ours in tasks_of(defined, name, system):
                if not ours:
                    continue
                both = (key, f"{key}-before")
                gone = [m for m in modes if not all(find(one, name, m, k) for k in both)]
                any_there |= len(gone) < len(modes)
                if len(gone) == len(modes):
                    left.append(f"{folder.lower()} ({task})")
                elif gone:
                    left.append(f"{folder.lower()} ({task}, {MODES[gone[0]]})")
        if not any_there:
            out.append(f"{says}: all of it")
        elif left:
            out.append(f"{says}: {'; '.join(left)}")
    return out


def failures(result, defined):
    """[(program, version, system, where, why)] of all that did not run."""
    out = []
    for system, one in result["systems"].items():
        for key, p in one["programs"].items():
            if p["state"] == "failed":
                out.append((key, p["version"], system, "all", p["why"]))
        for n in one["notes"]:
            if "failed" in n:
                task = n["task"].removesuffix("-before")
                program = next(
                    t["program"] for t in defined["usage"] + defined["duplicates"] if t["id"] == task
                ) + ("-before" if n["task"].endswith("-before") else "")
                version = one["programs"].get(program, {}).get("version")
                out.append((n["task"], version, system, SETS[n["set"]][0], n["failed"]))
    return out


# ------------------------------ the page ------------------------------


def table(head, rows, right=()):
    line = lambda cells: "| " + " | ".join(cells) + " |"
    marks = ["---:" if i in right else "---" for i in range(len(head))]
    return "\n".join([line(head), line(marks), *(line(r) for r in rows)])


def picture(file, says):
    return (
        f'<picture><source media="(prefers-color-scheme: dark)" srcset="result/{file}-dark.svg">'
        f'<img alt="{words(says)}" src="result/{file}-light.svg" width="860"></picture>'
    )


def called(key, defined):
    base = key.removesuffix("-before")
    tasks = [t for t in defined["usage"] + defined["duplicates"] if t["id"] == base]
    own = tasks[0].get("name") if tasks and base not in defined["programs"] else None
    name = own or defined["programs"].get(base, {}).get("name", base)
    return f"{name} (the version before)" if key.endswith("-before") else name


def nth(n):
    return f"{n}{ {1: 'st', 2: 'nd', 3: 'rd'}.get(n, 'th') }"


def in_words(n):
    return {5: "five", 9: "nine"}.get(n, str(n))


def glance(result, defined):
    """Where our ordinary command stands among the programs, each once."""
    systems = list(result["systems"])
    rows = []
    for name, (says, kind) in SETS.items():
        main = defined[kind][0]
        main = main.get("name")
        for mode, how in MODES.items():
            cells = []
            for system in systems:
                ranks = [
                    r for r in ranked(result["systems"][system], defined, name, mode)
                    if not r[2] or r[0].removesuffix(" ⚠") == main
                ]
                at = next((i for i, r in enumerate(ranks) if r[2]), None)
                if at is None:
                    cells.append("–")
                elif at == 0:
                    second = f"<br>next: {ranks[1][0]} {seconds(ranks[1][1])}" if len(ranks) > 1 else ""
                    cells.append(f"**{nth(1)}** of {len(ranks)}, {seconds(ranks[0][1])}{second}")
                else:
                    cells.append(
                        f"{nth(at + 1)} of {len(ranks)}, {seconds(ranks[at][1])}"
                        f"<br>fastest: {ranks[0][0]} {seconds(ranks[0][1])}"
                    )
            rows.append([says, how, *cells])
    return table(["Folder", "", *(SYSTEMS[s] for s in systems)], rows)


def specs(one):
    m = one["machine"]
    size = lambda v: f"{number(v) / 1e9:,.0f} GB" if number(v) else UNKNOWN
    memory = f"{number(m.get('memory')) / (1 << 30):.1f} GB" if number(m.get("memory")) else UNKNOWN
    cores = f"{m['cores']} for this run" if m.get("cores") else UNKNOWN
    rows = [
        ["Processor", f"{words(m.get('processor'))} ({words(m.get('architecture'))})"],
        ["Cores", cores],
        ["Memory", memory],
        ["System", words(m.get("system"))],
        ["GitHub's image", words(m.get("image"))],
        ["Drive", f"{words(m.get('drive'))}, {size(m.get('drive_size'))}, {words(m.get('file_system'))}"],
        ["Measured", when(one["taken"])],
    ]
    return table(["Machine", ""], rows)


def when(iso):
    t = datetime.datetime.fromisoformat(iso).astimezone(datetime.timezone.utc)
    return t.strftime("%Y-%m-%d %H:%M UTC")


def figures(one, defined):
    out = []
    for name, (says, _) in SETS.items():
        rows = []
        order = {r[0].removesuffix(" ⚠"): i for i, r in enumerate(ranked(one, defined, name, "warm"))}
        for key, who, ours in sorted(tasks_of(defined, name), key=lambda t: order.get(t[1], 99)):
            warm, cold = find(one, name, "warm", key), find(one, name, "cold", key)
            if not warm and not cold:
                continue
            say = lambda r: (
                f"{seconds(middle(r))} ({seconds(min(r['seconds']))} … {seconds(max(r['seconds']))})" if r else "–"
            )
            most = middle(warm or cold, "memory")
            who = f"**{who}**" if ours else who
            rows.append([who, say(warm), say(cold), megabytes(most) if most else UNKNOWN])
        head = [says, "Read before", "Read for the first time", "Memory"]
        out.append(table(head, rows, right=(1, 2, 3)) if rows else f"{says}: not measured here.")
    return "\n\n".join(out)


def fewer_runs(one, defined):
    """Where a program has fewer runs than the page says each has, in words."""
    out = []
    for name, (says, _) in SETS.items():
        for mode, how in MODES.items():
            most = 2 if one["small"] and mode == "warm" else TIMES[mode]
            same = {}
            for key, who, ours in tasks_of(defined, name):
                for task, of in ((key, who), (f"{key}-before", f"{who} (the version before)")):
                    run = find(one, name, mode, task)
                    if run and len(run["seconds"]) < most:
                        same.setdefault(len(run["seconds"]), []).append(of)
            out += [
                f"{says.lower()}, {how}: {n} instead of {most} ({', '.join(who)})" for n, who in same.items()
            ]
    return out


def not_read_first(one, defined, system):
    """What is missing where reading for the first time did not come to its end, in words."""
    if one["cold"] == "ok":
        return []
    if not read_first(one):
        return [f"- Nothing was read for the first time: {words(one['cold'])}."]
    left = []
    for name, (says, _) in SETS.items():
        ran = [t for t in tasks_of(defined, name, system) if find(one, name, "warm", t[0])]
        gone = [who for key, who, _ in ran if not find(one, name, "cold", key)]
        if gone:
            left.append(says.lower() + (f" ({', '.join(gone)})" if len(gone) < len(ran) else ""))
    why = words(one["cold"].removeprefix(f"{BROKE_OFF}: "))
    missing = f" Without it: {'; '.join(left)}." if left else ""
    return [f"- Reading for the first time broke off: {why}.{missing}"]


def versions_line(one, defined):
    said = []
    for key, p in one["programs"].items():
        if p["state"] == "ok":
            sure = "" if p["checked"] else " (GitHub has no checksum of its file)"
            said.append(f"{called(key, defined)} {words(p['version'])}{sure}")
    return ", ".join(said)


def before_part(result, defined):
    rows, slower = against_before(result, defined), []
    if not rows:
        return "", []
    marks = {"same": "the same", "more": "▲", "less": "▼"}
    lines = []
    for r in rows:
        cells = []
        for what, say, worse in (("seconds", seconds, "slower"), ("memory", megabytes, "more")):
            v = r.get(what)
            if not v:
                cells.append("–")
                continue
            text = f"{say(v['before'])} → {say(v['now'])}"
            if v["is"] == "same":
                cells.append(f"{text}, the same")
                continue
            by = abs(v["now"] / v["before"] - 1) * 100
            better = {"seconds": "faster", "memory": "less"}[what]
            is_worse = v["is"] == "more"
            said = f"{marks[v['is']]} {by:.0f} % {worse if is_worse else better}"
            cells.append(f"{text}, {said}, not certain" if v["maybe"] else f"{text}, **{said}**")
            if is_worse and not v["maybe"]:
                where = f"{SYSTEMS[r['system']]}, {SETS[r['set']][0].lower()}, {MODES[r['mode']]}"
                amount = f"{by:.0f} % {'slower' if what == 'seconds' else 'more memory'}"
                slower.append(f"{r['task']} on {where}: {amount} ({text})")
        lines.append([SYSTEMS[r["system"]], SETS[r["set"]][0], MODES[r["mode"]], r["task"], *cells])
    return table(["System", "Folder", "", "Command", "Time", "Memory"], lines), slower


def history(folder, result):
    """All results that were measured as this one was, the oldest first, and how many
    there are that were not: their figures are no fair neighbours in a chart."""
    old, other = [], 0
    for f in sorted((folder / "archived").glob("*/result.json")):
        try:
            one = json.loads(f.read_text(encoding="utf-8"))
            if one["method"] == result["method"]:
                old.append(one)
            else:
                other += 1
        except (ValueError, KeyError):
            print(f"{f} cannot be read and is left out")
    return sorted([*old, result], key=lambda r: r["taken"]), other


def draw(folder, result, defined, past):
    """All charts; the names of those for the page."""
    files = {"over": []}
    for theme in charts.THEMES:
        for system, one in result["systems"].items():
            for what, say, title, about in (
                ("time", seconds, "Time", "Shorter is better. Each part has a scale of its own."),
                ("memory", megabytes, "Memory at its highest", "Less is better. Folders that were read before."),
            ):
                of = "memory" if what == "memory" else "seconds"
                panels = [
                    (f"{says}{f', {how}' if what == 'time' else ''}", ranked(one, defined, name, mode, of))
                    for name, (says, _) in SETS.items()
                    for mode, how in MODES.items()
                    if what == "time" or mode == "warm"
                ]
                svg = charts.bars(theme, f"{title} on {SYSTEMS[system]}", about, panels, say)
                (folder / f"{what}-{system}-{theme}.svg").write_text(svg, encoding="utf-8", newline="\n")
            if len(past) < 2:
                continue
            panels = []
            for name, (says, _) in SETS.items():
                series = [
                    (who, [middle(find(r["systems"][system], name, "warm", key)) if system in r["systems"] else None for r in past], ours)
                    for key, who, ours in tasks_of(defined, name)
                ]
                panels.append((says, series))
            about = f"{len(past)} results, folders that were read before. The machine can be another one each time."
            dates = [r["taken"][:10] for r in past]
            svg = charts.over_time(theme, f"Over time on {SYSTEMS[system]}", about, dates, panels, seconds)
            (folder / f"over-time-{system}-{theme}.svg").write_text(svg, encoding="utf-8", newline="\n")
            if system not in files["over"]:
                files["over"].append(system)
    return files


def commands(defined):
    rows = []
    for kind in ("usage", "duplicates"):
        for t in defined[kind]:
            p = defined["programs"][t["program"]]
            more = [f"[{w}]" for w in t.get("if_known", [])]
            args = " ".join(t["args"] + more).replace("{folder}", "FOLDER").replace("{out}", "RESULT")
            rows.append([t.get("name", p["name"]), f"`{p['name'].lower()} {args}`"])
    return table(["Program", "Command"], rows)


def page(root, result, defined, drawn, past, other):
    before, slower = before_part(result, defined)
    missing = not_compared(result, defined)
    systems = result["systems"]
    gone = [SYSTEMS[s] for s in SYSTEMS if s not in systems]
    out = [
        "# Diskghost, measured",
        "How fast is [Diskghost](https://github.com/kingchenc/diskghost), and how much memory does it need - "
        "beside other programs for the same work? All of them run on the same machine, by turns, over the "
        "same folders. The numbers stand here as they came out, also where another program is faster.",
        f"**{when(result['taken'])}** · measured on GitHub's machines · because: {words('; '.join(result['why']))}",
    ]
    if any(one["small"] for one in systems.values()):
        out.append("> [!CAUTION]\n> **A try with tiny folders. None of these numbers says anything.**")
    old = next((o["programs"].get("diskghost-before", {}).get("version") for o in systems.values()), None)
    now = result["versions"].get("diskghost")
    if slower:
        out.append(
            f"> [!WARNING]\n> **Diskghost {words(now)} is worse than {words(old)} in {len(slower)} of "
            "the measurements:**\n" + "\n".join(f"> - {s}" for s in slower[:8])
            + (f"\n> - and {len(slower) - 8} more, all of them in the table below" if len(slower) > 8 else "")
        )
    elif before:
        out.append(
            f"> Where both were measured, Diskghost {words(now)} is not slower than {words(old)}, and does not "
            "need more memory, beyond what the runs themselves lie apart."
        )
    if not before:
        out.append(
            "> [!NOTE]\n> **Not compared with the version before**: in no folder both were measured. Whether "
            f"Diskghost {words(now)} got slower is not known from this result."
        )
    elif missing:
        out.append("> Not compared with the version before: " + ". ".join(missing) + ".")
    broken = failures(result, defined)
    if broken or gone:
        # The same failure over other folders and systems is one line.
        same = {}
        for k, v, s, where, why in broken:
            of = same.setdefault((k, v, why), ([], []))
            for known, one in zip(of, (SYSTEMS[s], where.lower())):
                if one not in known:
                    known.append(one)
        lines = [
            f"> - {called(k, defined)} {words(v)} on {', '.join(on)} ({'; '.join(where)}): {words(why)}"
            for (k, v, why), (on, where) in same.items()
        ]
        lines += [f"> - {s}: no machine of GitHub's was to be had, or it broke off, twice." for s in gone]
        out.append("> [!NOTE]\n> **Needs update** - these did not run, the others went on:\n" + "\n".join(lines))

    out += [
        "## At a glance",
        "Time of Diskghost's ordinary command, `diskghost scan` or `diskghost dupes`, and its place among "
        "the programs. *Read before*: the system still has the folder in memory. *Read for the first time*: "
        "it has to come from the drive.",
        glance(result, defined),
    ]
    for system, one in systems.items():
        out += [f"## {SYSTEMS[system]}", specs(one)]
        out.append(picture(f"time-{system}", f"Time on {SYSTEMS[system]}; the figures are in the tables below"))
        out.append(picture(f"memory-{system}", f"Memory on {SYSTEMS[system]}; the figures are in the tables below"))
        said = []
        for key, p in one["programs"].items():
            remark = defined["programs"][key.removesuffix("-before")].get("remarks", {}).get(system)
            if p["state"] == "no build" and not key.endswith("-before"):
                said.append(f"- {called(key, defined)}: its releases have no program for {SYSTEMS[system]}.")
            elif p["state"] == "ok" and remark:
                said.append(f"- {called(key, defined)}: {remark}.")
        for n in one["notes"]:
            if "wrong" in n:
                said.append(f"- ⚠ {called(n['task'], defined)}, {SETS[n['set']][0].lower()}: {words(n['wrong'])}.")
        said += not_read_first(one, defined, system)
        fewer = fewer_runs(one, defined)
        if fewer:
            said.append(f"- Fewer runs than the others have: {'; '.join(fewer)}.")
        if said:
            out.append("\n".join(said))
        out.append(
            "<details>\n<summary><b>All figures</b></summary>\n\nThe middle one of all runs, in brackets the "
            f"fastest and the slowest.\n\n{figures(one, defined)}\n\nVersions: {versions_line(one, defined)}.\n\n</details>"
        )
    if before:
        out += [
            f"## Diskghost {words(now)} against {words(old)}",
            "Both ran by turns in the same measurement. **Bold** is what is certain: the middle values lie "
            "further apart than the fastest and the slowest run of either version, and more than 5 %, in at least "
            f"{in_words(ENOUGH)} runs of each. *Not "
            "certain*: there are fewer runs, or they lie apart only where the fastest and the slowest run of each "
            "are left out, so a stray run, or chance, can be the reason. Only what is certain stands at the top of this page.",
            f"<details{' open' if slower else ''}>\n<summary><b>Each measurement</b></summary>\n\n{before}\n\n</details>",
        ]
    out.append("## Over time")
    if other:
        out.append(
            f"{other} earlier {'result was' if other == 1 else 'results were'} measured in another way, and "
            "cannot be drawn beside these."
        )
    if drawn["over"]:
        out += [picture(f"over-time-{s}", f"Time over {len(past)} results on {SYSTEMS[s]}") for s in drawn["over"]]
    else:
        out.append("There is one result so far that was measured this way. From the second on, this shows how each program changes.")
    some = next(iter(systems.values()))["sets"]
    f = lambda name, what: f"{some[name][what]:,.0f}" if some.get(name, {}).get(what) is not None else "?"
    out += [
        "## How it is measured",
        "- **When**: once a day it is asked whether any of the programs has a new release, and right after a "
        "release of Diskghost. Only then everything is measured, and all of it anew. A system that GitHub had no "
        "machine for is measured alone, once there is one, and put to the others of that result.\n"
        "- **Where**: on GitHub's own machines for Linux, Windows and macOS. They are small, shared and not the "
        "same each time: compare programs within one result, not numbers of two results.\n"
        "- **What**: folders made up by numbers, the same on every system and in every run. "
        f"*Many folders*: {f('many_folders', 'files')} small files in folders nested up to nine deep. "
        f"*Few folders, many files*: {f('large_folders', 'files')} files in 40 folders. "
        f"*Many small files*: {f('many_small', 'files')} files, {f('many_small', 'redundant')} of them copies. "
        f"*Few large files*: {f('few_large', 'files')} files of 24 to 48 MB, {f('few_large', 'redundant')} of them "
        "copies, and as many that differ in a few bytes in the middle alone.\n"
        f"- **How**: each program runs once unmeasured, then {in_words(TIMES['warm'])} times over folders that were read before, "
        f"and {in_words(TIMES['cold'])} times after the system has forgotten them, fewer where the time runs out, "
        "which is said there. The programs take turns, each round in another order, so that no "
        "program always runs behind the same one. The middle value counts. Time is from the start of the program to its end, memory what it had in use "
        "at its highest.\n"
        "- **The same question to all**: how long are the files in this folder together, and which files are "
        "equal by content. What a program answers is held against what was written; one that is wrong is marked ⚠.\n"
        "- **Not the same work**: `diskghost scan` also finds the largest folders and files, dua and "
        "`diskghost du` only add up. By default Diskghost and "
        "czkawka compare contents by BLAKE3, fclones by a faster hash that is not made against forgery. None of "
        "them is shown here with all it can do.\n"
        "- **The programs** are the files of their own releases, held against the checksum GitHub has of them.",
        f"<details>\n<summary><b>The commands</b></summary>\n\n{commands(defined)}\n\n</details>",
        "## The other programs",
        "\n".join(
            f"- [{p['name']}](https://github.com/{p['repo']}) ({p['licence']})"
            for p in defined["programs"].values()
            if not p.get("ours")
        ),
        "Good programs, all of them. That times are drawn as bars, apart for folders read before and for the "
        "first time, was seen at gdu and pdu; the charts here are drawn by [a script of this branch](bench/charts.py).",
        "## Earlier results",
        archive_list(root),
    ]
    return "\n\n".join(out) + "\n"


def archive_list(root):
    found = sorted((p.name for p in (root / "archived").glob("*") if p.is_dir()), reverse=True)
    if not found:
        return "None yet. A result is never overwritten: the next one puts this one into `archived`."
    return "\n".join(f"- [{n.replace('_', ' ')}](archived/{n}/README.md)" for n in found)


# ------------------------------ writing ------------------------------


def archive(root):
    """The last result into a folder with its date and time, whole and unchanged."""
    last = root / "result"
    if not (last / "result.json").exists():
        shutil.rmtree(last, ignore_errors=True)
        return None
    taken = json.loads((last / "result.json").read_text(encoding="utf-8"))["taken"]
    t = datetime.datetime.fromisoformat(taken).astimezone(datetime.timezone.utc)
    name = into = t.strftime("%Y-%m-%d_%H-%M-%S")
    n = 1
    while (root / "archived" / into).exists():
        n += 1
        into = f"{name}_{n}"
    into = root / "archived" / into
    into.parent.mkdir(exist_ok=True)
    shutil.move(last, into)
    if (root / "README.md").exists():
        # Its page with it: the charts lie beside it there.
        said = (root / "README.md").read_text(encoding="utf-8")
        said = said.replace('"result/', '"').replace("(bench/", "(../../bench/")
        said = re.sub(r"\(archived/([^)]+)\)", r"(../\1)", said)
        (into / "README.md").write_text(said, encoding="utf-8", newline="\n")
    return into


def write(root, defined, plan, raws):
    systems = {s: checked(raws[s], defined) for s in SYSTEMS if s in raws}
    if not systems:
        raise SystemExit("no machine has measured anything: nothing is written")
    if plan.get("completes"):
        return complete(root, defined, plan, systems)
    result = {
        "taken": min(one["taken"] for one in systems.values()),
        "why": plan["why"],
        "method": plan["method"],
        "versions": {k: p["version"] for k, p in plan["programs"].items() if not k.endswith("-before")},
        "plan": plan["programs"],
        "systems": systems,
    }
    archive(root)
    folder = root / "result"
    folder.mkdir()
    (folder / "result.json").write_text(json.dumps(result, indent=1) + "\n", encoding="utf-8", newline="\n")
    show(root, defined, result)
    return result


def complete(root, defined, plan, systems):
    """The last result gets the systems it had no figures of. What it has stays, so it is
    the same result still, and none for the archive."""
    file = root / "result/result.json"
    result = json.loads(file.read_text(encoding="utf-8"))
    versions = {k: p["version"] for k, p in plan["programs"].items() if not k.endswith("-before")}
    if (result["method"], result["versions"]) != (plan["method"], versions):
        raise SystemExit("another result is there by now: nothing is written")
    all_ = {**systems, **result["systems"]}
    result["systems"] = {s: all_[s] for s in SYSTEMS if s in all_}
    result["why"] += plan["why"]
    shutil.rmtree(root / "result")
    file.parent.mkdir()
    file.write_text(json.dumps(result, indent=1) + "\n", encoding="utf-8", newline="\n")
    show(root, defined, result)
    return result


def show(root, defined, result):
    """The charts and the page of a result that is there."""
    past, other = history(root, result)
    drawn = draw(root / "result", result, defined, past)
    said = page(root, result, defined, drawn, past, other)
    (root / "README.md").write_text(said, encoding="utf-8", newline="\n")
    # What Diskghost's own README says of it, to be taken over once for each version.
    import readme

    (root / "result/part-for-readme.md").write_text(readme.part(result, defined), encoding="utf-8", newline="\n")


def git(root, *args):
    return subprocess.run(["git", *args], cwd=root, check=True, capture_output=True).stdout


def changes(root):
    """What is new or other, and what is gone. Only what a result is made of: nothing
    else in here is written by a workflow."""
    git(root, "add", "--", *(n for n in ("README.md", "result", "archived") if (root / n).exists()))
    names = git(root, "diff", "--cached", "--no-renames", "--name-status", "-z").decode("utf-8").split("\0")
    add, take = [], []
    for state, name in zip(names[::2], names[1::2]):
        if state == "D":
            take.append({"path": name})
        else:
            content = base64.b64encode((root / name).read_bytes()).decode("ascii")
            add.append({"path": name, "contents": content})
    return add, take


def commit(root, branch, repo, message):
    """All that changed as one commit made by GitHub, on top of what was read."""
    add, take = changes(root)
    query = "mutation($input: CreateCommitOnBranchInput!) { createCommitOnBranch(input: $input) { commit { oid signature { isValid } } } }"
    head, _, body = message.partition("\n")
    asked = {
        "query": query,
        "variables": {
            "input": {
                "branch": {"repositoryNameWithOwner": repo, "branchName": branch},
                "message": {"headline": head, "body": body.strip()},
                "expectedHeadOid": git(root, "rev-parse", "HEAD").decode().strip(),
                "fileChanges": {"additions": add, "deletions": take},
            }
        },
    }
    done = subprocess.run(
        ["gh", "api", "graphql", "--input", "-"],
        input=json.dumps(asked).encode(), capture_output=True, cwd=root,
    )
    print(done.stdout.decode(), done.stderr.decode())
    if done.returncode or b'"errors"' in done.stdout:
        raise SystemExit("the commit was not made")


def main():
    import os

    root = HERE.parent
    defined = json.loads((HERE / "programs.json").read_text(encoding="utf-8"))
    if len(sys.argv) == 1:
        return show(root, defined, json.loads((root / "result/result.json").read_text(encoding="utf-8")))
    plan = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    raws = {}
    for system in SYSTEMS:
        for f in Path(sys.argv[2]).rglob(f"{system}.json"):
            try:
                raws[system] = json.loads(f.read_text(encoding="utf-8"))
                checked(raws[system], defined)
            except Exception as e:
                raws.pop(system, None)
                print(f"what {system} measured cannot be read: {e}")
    result = write(root, defined, plan, raws)
    slower = before_part(result, defined)[1]
    for s in slower:
        print(f"::warning title=Slower than the last release::{s}")
    if "--commit" in sys.argv:
        branch = sys.argv[sys.argv.index("--commit") + 1]
        head = "Measured: " + "; ".join(plan["why"])
        message = (head[:117] + "..." if len(head) > 120 else head) + "\n" + "\n".join(slower)
        commit(root, branch, os.environ["GITHUB_REPOSITORY"], message)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
