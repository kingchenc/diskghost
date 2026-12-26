"""The part "How fast is it?" of Diskghost's own README, from the result that lies here.

readme.py            : writes result/part-for-readme.md, as write.py does with every result
readme.py README.md  : puts it into that file, between its two marks, or where it belongs

So nobody types a figure. It is text and tables alone; the charts stay in this branch.
"""

import html
import json
import statistics
import sys
from pathlib import Path

import write

BEGIN, END = "<!-- benchmark: made by bench/readme.py of the branch benchmark -->", "<!-- benchmark: end -->"
BRANCH = "https://github.com/kingchenc/diskghost/tree/benchmark"
SYSTEMS = [("windows", "🪟", "Windows"), ("linux", "🐧", "Linux"), ("macos", "🍎", "macOS")]
SCAN = [("many_folders", "warm"), ("many_folders", "cold"), ("large_folders", "warm"), ("large_folders", "cold")]
DUPES = [("many_small", "warm"), ("many_small", "cold"), ("few_large", "warm"), ("few_large", "cold")]
NAMES = {
    "diskghost": "Diskghost",
    "diskghost-du": "Diskghost <code>du</code>",
    "diskghost-mft": "Diskghost <code>--mft</code>",
}
FOLDER = {
    "many_folders": "many folders",
    "large_folders": "many files",
    "many_small": "small duplicates",
    "few_large": "large duplicates",
}
HEADS = {
    "many_folders": "Many folders",
    "large_folders": "Many files",
    "many_small": "Many small",
    "few_large": "Few large",
}
MODE = {"warm": "read before", "cold": "first read"}
# As they stand in the approved text; one that comes later stands behind them.
OTHERS = ["dua", "gdu", "pdu", "dust", "czkawka", "fclones"]
# Never more than this behind the fastest: where the runs lie far apart, that is no draw.
DRAW = 1.05


def ours(task):
    return task.startswith("diskghost")


def columns(one):
    """What each task needed, by folder and mode; the release before is no part of it."""
    out = {c: {} for c in SCAN + DUPES}
    for r in one["runs"]:
        if (r["set"], r["mode"]) in out and not r["task"].endswith("-before") and r["seconds"]:
            out[r["set"], r["mode"]][r["task"]] = r
    return out


def first(column, what):
    """Each one's middle value, and who is first: the best, and whoever's middle value lies
    within the best one's own middle half."""
    mid = {t: write.middle(r, what) for t, r in column.items() if r[what]}
    if not mid:
        return {}, set()
    best = min(mid, key=mid.get)
    runs = column[best][what]
    upper = statistics.quantiles(runs, n=4)[2] if len(runs) > 1 else mid[best]
    return mid, {t for t, v in mid.items() if v <= max(min(upper, mid[best] * DRAW), mid[best])}


def shown(value, what):
    """A figure with its unit, held together: on a phone the columns are narrow."""
    if what == "memory":
        return f"{value / 2**20:.0f}&nbsp;MB"
    return f"{value:.2f}&nbsp;s" if value >= 0.9995 else f"{value * 1000:.0f}&nbsp;ms"


def table(by, cols, what, heads):
    placed = {c: first(by[c], what) for c in cols}
    tasks = list(dict.fromkeys(t for c in cols for t in placed[c][0]))

    def rank(t):
        """Ours on top, and then by their places in all columns together."""
        places = [sorted(m.values()).index(m[t]) if t in m else 9 for m, _ in placed.values()]
        return not ours(t), sum(places)

    out = ["<table><thead><tr><th></th>" + "".join(f"<th>{h}</th>" for h in heads) + "</tr></thead><tbody>"]
    for t in sorted(tasks, key=rank):
        name = f"<b>{NAMES[t]}</b>" if ours(t) else html.escape(t)
        cells = [f"<td>{name}</td>"]
        for mid, won in placed.values():
            if t not in mid:
                cells.append('<td align="right">–</td>')
                continue
            said = shown(mid[t], what)
            said = f"<b>{said}</b>" if t in won or ours(t) else said
            cells.append(f'<td align="right">{"🥇 " * (t in won)}{said}</td>')
        out.append(f"<tr>{''.join(cells)}</tr>")
    return "\n".join(out) + "</tbody></table>"


def one_system(one, defined, icon, name, is_open):
    """A system's row at a glance, and its tables."""
    by = columns(one)
    wins, asked, lead, where = 0, 0, 0, None
    for c in SCAN + DUPES:
        mid, won = first(by[c], "seconds")
        mine, others = ([v for t, v in mid.items() if ours(t) == us] for us in (True, False))
        if not mine or not others:
            continue
        asked += 1
        wins += any(ours(t) for t in won)
        if min(others) / min(mine) > lead:
            lead, where = min(others) / min(mine), c
    ahead = "–"
    if lead >= 1.05:
        ahead = f"<b>{lead:.1f}×</b> as fast as the next: {FOLDER[where[0]]}, {MODE[where[1]]}"
    row = f"<tr><td>{icon} <b>{name}</b></td><td><b>{wins} of {asked}</b></td><td>{ahead}</td></tr>"

    timed = lambda cols: [f"{HEADS[c[0]]}<br><small>{MODE[c[1]]}</small>" for c in cols]
    warm = lambda cols: [c for c in cols if c[1] == "warm"]
    missing = [
        f"{html.escape(p['name'])} has no download for {name}."
        for key, p in defined["programs"].items()
        if one["programs"].get(key, {}).get("state") == "no build"
    ]
    m = one["machine"]
    memory = f"{write.number(m.get('memory')) / 2**30:.0f} GB" if write.number(m.get("memory")) else write.UNKNOWN
    machine = [m.get("processor"), f"{m.get('cores') or write.UNKNOWN} cores", memory, m.get("system")]
    versions = [
        f"{key} {p['version'].lstrip('v')}"
        for key, p in one["programs"].items()
        if p["state"] == "ok" and not key.endswith("-before")
    ]
    note = lambda *lines: "<p><sub>" + "<br>".join(lines) + "</sub></p>"
    say = lambda all_: html.escape(", ".join(write.words(x) for x in all_), quote=False) + "."
    parts = [
        "<details open>" if is_open else "<details>",
        f"<summary>{icon} <b>{name}</b> · fastest in {wins} of {asked}</summary>",
        "<h4>⏱️ Scan a folder</h4>",
        table(by, SCAN, "seconds", timed(SCAN)),
        "<h4>⏱️ Find duplicates</h4>",
        table(by, DUPES, "seconds", timed(DUPES)),
        *([note(*missing)] if missing else []),
        "<h4>🧠 Most memory at once</h4>",
        table(by, warm(SCAN), "memory", [HEADS[c[0]] for c in warm(SCAN)]),
        table(by, warm(DUPES), "memory", [f"{HEADS[c[0]]}<br><small>duplicates</small>" for c in warm(DUPES)]),
        note(say(machine), say(versions)),
        "</details>",
    ]
    return row, "\n".join(parts)


def part(result, defined):
    there = [s for s in SYSTEMS if s[0] in result["systems"]]
    made = [
        one_system(result["systems"][key], defined, icon, name, nth == 0)
        for nth, (key, icon, name) in enumerate(there)
    ]
    placed = lambda key: OTHERS.index(key) if key in OTHERS else len(OTHERS)
    others = sorted((k for k, p in defined["programs"].items() if not p.get("ours")), key=placed)
    others = [html.escape(defined["programs"][k]["name"]) for k in others]
    return "\n".join([
        BEGIN,
        "## 🏁 How fast is it?",
        "",
        f"<p>Measured on GitHub's machines beside {', '.join(others[:-1])} and {others[-1]}, all on the same folders.</p>",
        "<table>",
        "<thead><tr><th></th><th>Fastest</th><th>Biggest lead</th></tr></thead>",
        "<tbody>",
        *(row for row, _ in made),
        "</tbody>",
        "</table>",
        *(tables for _, tables in made),
        "<p><sub>🥇 is the best, and whoever is within its spread. <i>First read</i>: the folder comes from the drive. <i>Read before</i>: the system still has it in memory. <code>--mft</code> needs administrator rights.</sub></p>",
        f'<p><a href="{BRANCH}">All results, charts and older runs →</a></p>',
        END,
        "",
    ])


def put_into(readme, new):
    """The README with this part: in place of the one it has, or between the links at its
    top and "Install", where the row of links names it too."""
    if BEGIN in readme:
        head, rest = readme.split(BEGIN, 1)
        return head + new.strip() + rest.split(END, 1)[1]
    mark, link = "\n---\n\n## Install", '<a href="#install">Install</a>'
    if readme.count(mark) != 1 or link not in readme:
        raise SystemExit("this README has another form: where the part belongs is not known")
    readme = readme.replace(mark, f"\n---\n\n{new}\n## Install")
    return readme.replace(link, f'<a href="#-how-fast-is-it">How fast</a> · {link}', 1)


def main():
    root = write.HERE.parent
    result = json.loads((root / "result/result.json").read_text(encoding="utf-8"))
    defined = json.loads((write.HERE / "programs.json").read_text(encoding="utf-8"))
    new = part(result, defined)
    if len(sys.argv) == 1:
        (root / "result/part-for-readme.md").write_text(new, encoding="utf-8", newline="\n")
        return
    file = Path(sys.argv[1])
    file.write_text(put_into(file.read_text(encoding="utf-8"), new), encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
