"""Is a new run needed? Only where a program has a newer release than the last result, or
where that one has no figures of a system: then of that system alone.

need.py OUT : writes the plan of a run to OUT (which release of each program, its files
with their checksums) and says on standard output `needed=true` or `needed=false`, and
the machines for it, as a step of a workflow passes it on. Reads only what GitHub says of
the releases.
"""

import datetime
import json
import os
import re
import sys
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
RESULT = HERE.parent / "result" / "result.json"
SYSTEMS = {"linux": "Linux", "windows": "Windows", "macos": "macOS"}
# A release can be out before all its files are: so long one without them is not counted.
SETTLED = datetime.timedelta(hours=6)


def ask(path):
    request = urllib.request.Request(
        f"https://api.github.com/{path}",
        headers={"Accept": "application/vnd.github+json", "User-Agent": "benchmark"},
    )
    token = os.environ.get("GH_TOKEN")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(request, timeout=60) as answer:
        return json.load(answer)


def files_of(release, wanted):
    """The file of a release for each system: none where there is no such name."""
    found = {}
    for system, pattern in wanted.items():
        fits = [a for a in release["assets"] if pattern and re.fullmatch(pattern, a["name"])]
        if fits:
            a = fits[0]
            found[system] = {
                "name": a["name"],
                "url": a["browser_download_url"],
                "size": a["size"],
                "sha256": (a.get("digest") or "").removeprefix("sha256:") or None,
            }
    return found


def choose(releases, wanted, now):
    """The newest release, and the one before it; test versions and drafts are none."""
    out = [r for r in releases if not r["draft"] and not r["prerelease"]]
    out.sort(key=lambda r: r["published_at"], reverse=True)

    def settled(r):
        there = files_of(r, wanted)
        whole = all(system in there for system, pattern in wanted.items() if pattern)
        age = now - datetime.datetime.fromisoformat(r["published_at"].replace("Z", "+00:00"))
        return whole or age > SETTLED

    out = [r for r in out if settled(r)]
    return [
        {"version": r["tag_name"], "published": r["published_at"], "files": files_of(r, wanted)}
        for r in out[:2]
    ]


def plan_of(defined, ask=ask, now=None):
    now = now or datetime.datetime.now(datetime.timezone.utc)
    programs, unknown = {}, []
    for key, p in defined["programs"].items():
        try:
            chosen = choose(ask(f"repos/{p['repo']}/releases?per_page=20"), p["files"], now)
            if not chosen:
                raise ValueError("no release")
        except Exception as e:  # one that does not answer stops nothing
            unknown.append(f"{key}: {e}")
            continue
        programs[key] = chosen[0]
        if p.get("ours") and len(chosen) > 1:
            programs[f"{key}-before"] = chosen[1]
    return {"method": defined["method"], "programs": programs, "unknown": unknown}


def versions(plan):
    return {k: p["version"] for k, p in plan["programs"].items() if not k.endswith("-before")}


def reasons(plan, last):
    """Why a run is needed; empty where nothing is new."""
    if last is None:
        return ["the first run"]
    if last.get("method") != plan["method"]:
        return ["it is measured in another way now"]
    old = last["versions"]
    return [
        f"{key} {old.get(key, 'is new:')} → {version}" if key in old else f"{key} {version} is new"
        for key, version in versions(plan).items()
        if old.get(key) != version
    ]


def not_there(last):
    """The systems the last result has no figures of: GitHub had no machine, say."""
    return [s for s in SYSTEMS if last and s not in last.get("systems", SYSTEMS)]


def carried(plan, last, defined):
    """A program that did not answer now is taken as it was the last time, ours with the
    version before it: without that there is nothing to hold it against."""
    for key in defined["programs"]:
        if key in plan["programs"]:
            continue
        for one in (key, f"{key}-before"):
            if one in last.get("plan", {}):
                plan["programs"][one] = last["plan"][one]


def main():
    defined = json.loads((HERE / "programs.json").read_text(encoding="utf-8"))
    last = json.loads(RESULT.read_text(encoding="utf-8")) if RESULT.exists() else None
    plan = plan_of(defined)
    why = reasons(plan, last)
    if not why and os.environ.get("AGAIN") == "true":
        why = ["asked for by hand"]
    plan["completes"] = not why and bool(not_there(last))
    plan["systems"] = not_there(last) if plan["completes"] else list(SYSTEMS)
    if plan["completes"]:
        why = [f"{SYSTEMS[s]} was not measured" for s in plan["systems"]]
    if last:
        carried(plan, last, defined)
    plan["why"] = why
    Path(sys.argv[1]).write_text(json.dumps(plan, indent=1), encoding="utf-8")
    for line in plan["unknown"]:
        print(f"no answer: {line}", file=sys.stderr)
    print(f"{'; '.join(why) or 'nothing is new'}", file=sys.stderr)
    print(f"needed={'true' if why else 'false'}")
    print("systems=" + json.dumps([{"system": s, "on": defined["machines"][s]} for s in plan["systems"]]))


if __name__ == "__main__":
    main()
