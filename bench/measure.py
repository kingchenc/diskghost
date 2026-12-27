"""Measure all programs on this machine, by turns, over folders made up for it.

measure.py PLAN OUT [--small] : PLAN is what need.py wrote, OUT gets the result as JSON.
--small makes tiny folders and few rounds: to try the script, never for a measurement.

Runs programs of others, so it is given no secret. One that fails - its file is gone,
it does not start, it wants other options, it hangs - is noted with why, and the others
go on.
"""

import argparse
import collections
import ctypes
import datetime
import hashlib
import itertools
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import urllib.request
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
SYSTEM = {"Linux": "linux", "Windows": "windows", "Darwin": "macos"}[platform.system()]
WINDOWS = SYSTEM == "windows"
# Seconds: for one run, for all runs of one program over one folder, and for everything.
# The last is well inside the time the job has: what was measured is always written.
TIME_LIMIT = 180
SHARE = 300
WHOLE = 3600
# How often each program is measured over a folder: read before, and for the first time.
TIMES = {"warm": 9, "cold": 5}
# Where reading for the first time could not go on: write.py knows it by these words.
BROKE_OFF = "not to the end"
MB = 1 << 20


class Failed(Exception):
    """Why a program is not measured, in words for the result."""


# ------------------------------ the folders ------------------------------
# Made up, and the same on every system: what a program says is held against what was
# written. Content comes from numbers, so no two runs differ.


class Numbers:
    """The same numbers everywhere: no version of Python changes them."""

    def __init__(self, seed):
        self.state = seed

    def below(self, n):
        self.state = (self.state * 6364136223846793005 + 1442695040888963407) % (1 << 64)
        return (self.state >> 33) % n


def block(n):
    """A megabyte that looks random, by its number."""
    return hashlib.shake_128(b"block %d" % n).digest(MB)


def write(path, content, known):
    with open(path, "wb") as f:
        f.write(content)
    known["files"] += 1
    known["bytes"] += len(content)


def many_folders(root, small):
    """As a source tree: many folders in each other, small files."""
    known = {"files": 0, "bytes": 0}
    numbers, noise = Numbers(1), block(0)
    folders = [root]
    for i in range(60 if small else 12_000):
        above = folders[numbers.below(len(folders))]
        while len(above.relative_to(root).parts) > 7:
            above = folders[numbers.below(len(folders))]
        folder = above / f"folder {i:05}"
        folder.mkdir()
        folders.append(folder)
        for k in range(10):
            size = numbers.below(400) if k < 3 else numbers.below(8_000)
            at = numbers.below(MB - size)
            write(folder / f"file {k}.{'txt rs json png'.split()[k % 4]}", noise[at : at + size], known)
    return known


def large_folders(root, small):
    """As a store of pictures or logs: few folders, many files in each."""
    known = {"files": 0, "bytes": 0}
    noise = block(1)
    numbers = Numbers(2)
    for i in range(3 if small else 40):
        folder = root / f"store {i:02}"
        folder.mkdir()
        for k in range(50 if small else 2_000):
            size = 100 + numbers.below(300)
            at = numbers.below(MB - size)
            write(folder / f"picture {k:05}.jpg", noise[at : at + size], known)
    return known


def copies(known, size, count):
    known["groups"] += 1
    known["redundant"] += count - 1
    known["redundant_bytes"] += size * (count - 1)


def many_small(root, small):
    """Small files, a third of them there twice or more."""
    known = {"files": 0, "bytes": 0, "groups": 0, "redundant": 0, "redundant_bytes": 0}
    noise, numbers = block(2), Numbers(3)
    folders = [root / f"part {i:02}" for i in range(4 if small else 80)]
    for f in folders:
        f.mkdir()
    for i in range(60 if small else 16_000):
        # Many have a length in common, so the length alone decides little.
        size = 1_000 + 500 * numbers.below(90)
        at = numbers.below(MB - size)
        content = b"%012d" % i + noise[at : at + size - 12]
        times = 1 + (i % 6 == 0) + (i % 30 == 0)
        for k in range(times):
            folder = folders[numbers.below(len(folders))]
            write(folder / f"note {i:05} {k}.txt", content, known)
        if times > 1:
            copies(known, size, times)
    return known


def few_large(root, small):
    """Large files: some equal, some of one length that differ in the middle alone."""
    known = {"files": 0, "bytes": 0, "groups": 0, "redundant": 0, "redundant_bytes": 0}
    unit = 1 if small else 8
    blocks = [block(100 + i) for i in range(12)]

    def put(name, first, length, middle):
        with open(root / name, "wb") as f:
            for i in range(length):
                b = blocks[(first * 5 + i * 7) % len(blocks)]
                f.write(middle + b[len(middle) :] if i == length // 2 else b)
        known["files"] += 1
        known["bytes"] += length * MB

    for i in range(3 if small else 12):
        length = unit * (3 + i % 4)
        for k in range(2):
            put(f"film {i:02} {k}.mp4", i, length, b"film %d" % i)
        copies(known, length * MB, 2)
        # Equal but for a few bytes in its middle.
        put(f"film {i:02} other.mp4", i, length, b"cut %d" % i)
    return known


SETS = [
    ("many_folders", "usage", many_folders),
    ("large_folders", "usage", large_folders),
    ("many_small", "duplicates", many_small),
    ("few_large", "duplicates", few_large),
]


def own_sizes(root):
    """What the system says of the folders and files themselves."""
    folders = lengths = blocks = 0
    for at, _, files in os.walk(root):
        s = os.stat(at)
        folders += s.st_size
        if not WINDOWS:
            for name in files:
                s = os.lstat(os.path.join(at, name))
                lengths += s.st_size
                blocks += s.st_blocks * 512
    own = {"folder_bytes": folders, "root_bytes": os.stat(root).st_size}
    return {**own, "allocated": blocks or None}


# ------------------------------ where they lie ------------------------------


class Place:
    """A folder of its own, and how what the system remembers of it is dropped."""

    def __init__(self, base, small):
        self.base, self.root, self.cold, self.fs = base, base / "folders", None, None
        self.disk = None
        try:
            if small:
                self.cold = "not tried"
            elif WINDOWS:
                self.own_disk()
            else:
                self.forget()
        except Exception as e:
            self.cold = f"not possible here: {e}"
        self.root.mkdir(parents=True, exist_ok=True)

    def own_disk(self):
        """Windows has no command that drops what it remembers, but a disk that is
        taken off is forgotten: a virtual one, which `--mft` reads as a whole too."""
        self.disk = self.base / "bench.vhdx"
        self.letter = next(c for c in "VWXYZ" if not os.path.exists(f"{c}:\\"))
        self.diskpart(
            f'create vdisk file="{self.disk}" maximum=16000 type=expandable',
            "attach vdisk",
            "create partition primary",
            "format fs=ntfs quick label=bench",
            f"assign letter={self.letter}",
        )
        self.root = Path(f"{self.letter}:\\folders")
        self.root.mkdir()

    def diskpart(self, *lines):
        script = self.base / "diskpart.txt"
        script.write_text("\n".join(lines) + "\n", encoding="ascii")
        done = subprocess.run(["diskpart", "/s", str(script)], capture_output=True, text=True)
        if done.returncode:
            raise RuntimeError(f"diskpart: {done.stdout.strip()[-200:]}")

    def forget(self):
        if WINDOWS:
            select = f'select vdisk file="{self.disk}"'
            self.diskpart(select, "detach vdisk")
            self.diskpart(select, "attach vdisk")
            for _ in range(200):
                if os.path.exists(self.root):
                    return
                time.sleep(0.05)
            raise RuntimeError("the disk did not come back")
        subprocess.run(["sync"], check=True)
        if SYSTEM == "linux":
            subprocess.run(
                ["sudo", "-n", "sh", "-c", "echo 3 > /proc/sys/vm/drop_caches"], check=True
            )
        else:
            subprocess.run(["sudo", "-n", "purge"], check=True)

    def close(self):
        if self.disk:
            try:
                self.diskpart(f'select vdisk file="{self.disk}"', "detach vdisk")
            except Exception as e:
                print(f"the disk stays: {e}")


# ------------------------------ the programs ------------------------------


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": "benchmark"})
    for left in (2, 1, 0):
        try:
            with urllib.request.urlopen(request, timeout=120) as answer:
                return answer.read()
        except Exception as e:
            if not left:
                raise Failed(f"its file cannot be loaded: {e}") from e
            time.sleep(5)


def unpack(content, name, into, program):
    """The one program in what was loaded. Only that file is taken out."""
    into.mkdir(parents=True)
    out = into / (f"{program}.exe" if WINDOWS else program)
    is_it = re.compile(rf"(^|/){program}[^/]*$")
    skip = re.compile(r"\.(1|md|txt|bash|fish|elv|ps1|zsh)$|LICENSE|README|/complete/|/doc/")
    held = into / "loaded"
    held.write_bytes(content)
    if name.endswith((".tgz", ".tar.gz")):
        with tarfile.open(held) as t:
            fits = [m for m in t if m.isfile() and is_it.search(m.name) and not skip.search(m.name)]
            data = [t.extractfile(m).read() for m in fits]
    elif name.endswith(".zip"):
        with zipfile.ZipFile(held) as z:
            fits = [n for n in z.namelist() if is_it.search(n) and not skip.search(n)]
            data = [z.read(n) for n in fits]
    else:
        data = [content]
    held.unlink()
    if not data:
        raise Failed(f"no program in {name}")
    out.write_bytes(max(data, key=len))
    out.chmod(0o755)
    return out


def load(key, program, release, into):
    file = release["files"].get(SYSTEM)
    if not file:
        raise Failed("this release has no file for this system by the name it had before")
    content = fetch(file["url"])
    sha = hashlib.sha256(content).hexdigest()
    if file["sha256"] and sha != file["sha256"]:
        raise Failed("its file does not fit the checksum GitHub has of it")
    return unpack(content, file["name"], into / key, program), sha


def bare_environment(home):
    """What a program needs to run, and nothing of the workflow."""
    keep = "PATH SYSTEMROOT WINDIR COMSPEC PATHEXT SYSTEMDRIVE NUMBER_OF_PROCESSORS LANG".split()
    env = {k: v for k, v in os.environ.items() if k.upper() in keep}
    home.mkdir(parents=True, exist_ok=True)
    for name in "HOME USERPROFILE APPDATA LOCALAPPDATA TEMP TMP TMPDIR DISKGHOST_DATA".split():
        env[name] = str(home)
    return env


class Memory(ctypes.Structure):
    _fields_ = [("cb", ctypes.c_uint32), ("faults", ctypes.c_uint32)] + [
        (n, ctypes.c_size_t)
        for n in "peak_resident resident a b c d committed peak_committed".split()
    ]


def stop(p):
    """End what was started, and what that started."""
    tree = ["taskkill", "/F", "/T", "/PID", str(p.pid)]
    subprocess.run(tree if WINDOWS else ["pkill", "-KILL", "-P", str(p.pid)], capture_output=True)
    p.kill()


def run(command, env, out, limit=None):
    """One run: seconds, most memory at once in bytes, what it said."""
    limit = TIME_LIMIT if limit is None else limit
    said, wrong = out / "said", out / "wrong"
    measured = out / "memory"
    whole = [str(c) for c in command]
    # The system counts the memory of what started a program too, and Python is large.
    if SYSTEM == "linux" and shutil.which("time"):
        whole = [shutil.which("time"), "-f", "%M", "-o", str(measured), *whole]
    elif SYSTEM == "macos":
        whole = ["/usr/bin/time", "-l", "-o", str(measured), *whole]
    with open(said, "wb") as o, open(wrong, "wb") as e:
        began = time.perf_counter()
        try:
            p = subprocess.Popen(
                whole, stdin=subprocess.DEVNULL, stdout=o, stderr=e, env=env, cwd=out
            )
        except OSError as why:
            raise Failed(f"it does not start: {why}") from why
        # Not by `wait(timeout=...)`: that only looks every 50 milliseconds.
        late = threading.Timer(limit, stop, (p,))
        late.start()
        code = p.wait()
        seconds = time.perf_counter() - began
        late.cancel()
    if seconds >= limit:
        raise Failed(f"it was not done after {limit:.0f} seconds")
    if code:
        words = wrong.read_text(encoding="utf-8", errors="replace").strip()
        words = words or said.read_text(encoding="utf-8", errors="replace").strip()
        first = next((w.strip() for w in words.splitlines() if w.strip()), "it said nothing")
        raise Failed(f"it ended with code {code}: {first[:200]}")
    memory = None
    if WINDOWS:
        m = Memory()
        m.cb = ctypes.sizeof(m)
        if ctypes.windll.kernel32.K32GetProcessMemoryInfo(
            ctypes.c_void_p(int(p._handle)), ctypes.byref(m), m.cb
        ):
            memory = m.peak_resident
    elif measured.exists():
        text = measured.read_text(errors="replace")
        if SYSTEM == "macos":
            found = re.search(r"(\d+)\s+maximum resident set size", text)
            memory = int(found[1]) if found else None
        else:
            lines = [n for n in text.split() if n.isdigit()]
            memory = int(lines[-1]) * 1024 if lines else None
    return seconds, memory, said.read_text(encoding="utf-8", errors="replace")


# ------------------------------ what they say ------------------------------


def lengths_fit(value, known):
    """The lengths of all files; some count the folders themselves in, or those below."""
    files, folders = known["bytes"], known["folder_bytes"]
    return value in (files, files + folders, files + folders - known["root_bytes"])


def says_bytes(value, known):
    if lengths_fit(value, known):
        return None
    return f"says {value:,} bytes, there are {known['bytes']:,}"


def says_files(said, known):
    j = json.loads(said)
    if j["total_files"] != known["files"]:
        return f"says {j['total_files']:,} files, there are {known['files']:,}"
    if known["allocated"] and j["total_size"] != known["allocated"]:
        return f"says {j['total_size']:,} bytes on the disk, there are {known['allocated']:,}"
    if not known["allocated"] and j["total_size"] < known["bytes"] * 0.9:
        return f"says {j['total_size']:,} bytes, there are {known['bytes']:,}"
    return None


def first_number(said, known):
    clean = re.sub(r"\x1b\[[0-9;]*m", "", said).replace(",", "")
    found = re.search(r"\d+", clean)
    if not found:
        raise ValueError("no number in what it says")
    return says_bytes(int(found[0]), known)


def dua(said, known):
    """What lies in the folder a line each, and in one line all of it."""
    clean = re.sub(r"\x1b\[[0-9;]*m", "", said)
    return says_bytes(max(int(n) for n in re.findall(r"^\s*(\d+) b\b", clean, re.M)), known)


def diskghost_mft(said, known):
    j = json.loads(said)
    if j["engine"] != "mft":
        raise Failed(f"the fast scan was not possible here: {j.get('mft_fallback')}")
    return says_files(said, known)


def says_copies(groups, redundant, size, known):
    said, true = (groups, redundant, size), tuple(
        known[k] for k in ("groups", "redundant", "redundant_bytes")
    )
    if said == true:
        return None
    return (
        f"finds {groups:,} groups with {redundant:,} copies ({size:,} bytes), "
        f"there are {true[0]:,} with {true[1]:,} ({true[2]:,} bytes)"
    )


def diskghost_dupes(said, known):
    g = json.loads(said)["groups"]
    more = [(len(x["files"]) - 1, x["size"]) for x in g]
    return says_copies(len(g), sum(n for n, _ in more), sum(n * s for n, s in more), known)


def czkawka(said, known):
    # By length, then each group of that length: a list of its files.
    groups = [g for same in json.loads(said).values() for g in same]
    more = [(len(g) - 1, g[0]["size"]) for g in groups]
    return says_copies(len(groups), sum(n for n, _ in more), sum(n * s for n, s in more), known)


def fclones(said, known):
    s = json.loads(said)["header"]["stats"]
    size = s["redundant_file_size"]
    return says_copies(s["group_count"], s["redundant_file_count"], int(size), known)


READS = {
    "diskghost_scan": says_files,
    "diskghost_mft": diskghost_mft,
    "diskghost_du": lambda said, known: says_bytes(json.loads(said)["paths"][0]["length"], known),
    "dust": lambda said, known: says_bytes(
        int(re.search(r"\d+", json.loads(said)["size"])[0]), known
    ),
    "pdu": lambda said, known: says_bytes(json.loads(said)["tree"]["size"], known),
    "first_number": first_number,
    "dua": dua,
    "diskghost_dupes": diskghost_dupes,
    "czkawka": czkawka,
    "fclones": fclones,
}


# ------------------------------ the machine ------------------------------


def said_by(*command):
    try:
        done = subprocess.run(command, capture_output=True, text=True, timeout=60, errors="replace")
        return done.stdout.strip() if done.returncode == 0 else ""
    except Exception:
        return ""


def linux_drive(device):
    """The disk a device of the kernel's list is, or is a part of. Not by its name in
    /dev: some images call it /dev/root there, which nothing has."""
    device = device.resolve(strict=True)
    disk = device.parent if (device / "partition").exists() else device
    name = disk / "device" / "model"
    name = name.read_text().strip() if name.exists() else ""
    spins = (disk / "queue" / "rotational").read_text().strip() == "1"
    return f"{name or 'virtual disk'}, {'hard disk (as the system says)' if spins else 'SSD'}"


def machine(folder):
    """What the machine is; what cannot be read is "unknown" and stops nothing."""
    m = {
        "processor": None,
        "cores": os.cpu_count(),
        "memory": None,
        "system": None,
        "image": " ".join(filter(None, (os.environ.get("ImageOS"), os.environ.get("ImageVersion")))),
        "drive": None,
        "file_system": None,
        "drive_size": None,
        "architecture": platform.machine(),
    }

    def look(name, how):
        try:
            m[name] = how() or None
        except Exception:
            m[name] = None

    look("drive_size", lambda: shutil.disk_usage(folder).total)
    if SYSTEM == "linux":
        info = said_by("lscpu")
        look("processor", lambda: re.search(r"Model name:\s*(.+)", info)[1])
        look("memory", lambda: os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES"))
        name = said_by("sh", "-c", '. /etc/os-release && echo "$PRETTY_NAME"')
        look("system", lambda: f"{name}, Linux {platform.release()}")
        look("file_system", lambda: said_by("findmnt", "-no", "FSTYPE", "--target", str(folder)))

        def drive():
            return linux_drive(Path("/sys/dev/block") / said_by(
                "findmnt", "-no", "MAJ:MIN", "--target", str(folder)
            ))

        look("drive", drive)
    elif SYSTEM == "macos":
        look("processor", lambda: said_by("sysctl", "-n", "machdep.cpu.brand_string"))
        look("memory", lambda: int(said_by("sysctl", "-n", "hw.memsize")))
        look("system", lambda: f"macOS {said_by('sw_vers', '-productVersion')}")
        at = said_by("df", str(folder)).splitlines()[-1].split()[0]
        info = said_by("diskutil", "info", at)
        look("file_system", lambda: re.search(r"File System Personality:\s*(.+)", info)[1])

        def drive():
            kind = "SSD" if re.search(r"Solid State:\s*Yes", info) else "kind unknown"
            name = re.search(r"Device / Media Name:[ \t]*(\S.*)", info)
            how = re.search(r"Protocol:[ \t]*(\S.*)", info)
            return ", ".join(filter(None, (name and name[1], how and how[1], kind)))

        look("drive", drive)
    else:

        def shell(line):
            return said_by("powershell", "-NoProfile", "-NonInteractive", "-Command", line)

        look("processor", lambda: shell("(Get-CimInstance Win32_Processor)[0].Name"))
        look("memory", lambda: int(shell("(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory")))
        look("system", lambda: shell("$o = Get-CimInstance Win32_OperatingSystem; \"$($o.Caption) $($o.Version)\""))
        letter = str(folder)[0]
        look("file_system", lambda: shell(f"(Get-Volume -DriveLetter {letter}).FileSystem"))
        under = os.environ.get("RUNNER_TEMP", str(folder))[0]

        def drive():
            name = shell(f"(Get-Partition -DriveLetter {under} | Get-Disk).FriendlyName")
            own = "a virtual disk of its own (VHDX) on " if letter != under else ""
            return f"{own}{name}" if name else None

        look("drive", drive)
    return m


# ------------------------------ all of it ------------------------------


class Clock:
    """How long a program may still run: none uses up the time of the others."""

    def __init__(self):
        self.end = time.monotonic() + WHOLE
        self.used = {}

    def over(self):
        return time.monotonic() >= self.end

    def run(self, of, command, env, out):
        used = self.used.get(of, 0)
        if self.over():
            raise Failed(f"no time was left for it: all of it may take {WHOLE // 60} minutes")
        if used >= SHARE:
            raise Failed(f"it is too slow: its runs over this folder took more than {SHARE} seconds")
        limit = min(TIME_LIMIT, SHARE - used, self.end - time.monotonic())
        began = time.monotonic()
        try:
            return run(command, env, out, limit)
        except Failed as e:
            if limit < TIME_LIMIT and time.monotonic() - began >= limit:
                self.used[of] = SHARE
                return self.run(of, command, env, out)
            raise e
        finally:
            self.used[of] = max(self.used.get(of, 0), used + time.monotonic() - began)


def known_words(program, task, env, out):
    """What a program is asked for besides, where this version of it has a word for that.
    From 0.16.0 on Diskghost, run as administrator, reads the file table by itself, and here
    all is run so. What is measured as its ordinary scan is what everybody has."""
    if not task.get("if_known"):
        return []
    help_ = subprocess.run([program, task["args"][0], "--help"], env=env, cwd=out, capture_output=True, timeout=30)
    return [w for w in task["if_known"] if w.encode() in help_.stdout]


def in_turn(n, rounds):
    """The order of `n` programs in each round, as their places. What ran just before a
    program can change what it needs, by a tenth and more: were it the same one each time,
    that would look like the program's own. So each stands behind each other one about
    equally often, the first of a round behind the last of the round before."""
    if n <= 6:
        choice = [list(p) for p in itertools.permutations(range(n))]
    else:
        # All would be too many. Among these, 0, 1, -1, 2, -2 ... from each start, forwards
        # and backwards, is nearly always one that is as fair.
        steps = [(k + 1) // 2 * (1 if k % 2 else -1) for k in range(n)]
        choice = [[(start + s) % n for s in steps] for start in range(n)]
        choice += [order[::-1] for order in choice]
    behind, last, out = collections.Counter(), [], []

    def pairs(order):
        return list(zip(last + order, order if last else order[1:]))

    for _ in range(rounds):

        def unfair(order):
            so_far = [behind[pair] for pair in pairs(order)]
            return last == order[:1], max(so_far, default=0), sum(so_far)

        order = min(choice, key=unfair)
        behind.update(pairs(order))
        last = order[-1:]
        out.append(order)
    return out


def measure(defined, plan, base, small, load=load):
    clock = Clock()
    began = datetime.datetime.now(datetime.timezone.utc)
    result = {
        "system": SYSTEM,
        "taken": began.isoformat(timespec="seconds"),
        "small": small,
        "programs": {},
        "sets": {},
        "runs": [],
        "notes": [],
    }
    base.mkdir(parents=True, exist_ok=True)
    ready = {}
    for key, release in plan["programs"].items():
        p = defined["programs"][key.removesuffix("-before")]
        entry = result["programs"][key] = {"version": release["version"]}
        file = release["files"].get(SYSTEM)
        entry["file"] = file and file["name"]
        if p["files"].get(SYSTEM) is None:
            entry["state"] = "no build"
            continue
        try:
            ready[key], entry["sha256"] = load(key, p["name"].lower(), release, base / "programs")
            entry["checked"] = bool(file["sha256"])
            entry["state"] = "ok"
        except Exception as e:
            entry["state"], entry["why"] = "failed", str(e)[:300]
        print(key, entry)

    place = Place(base, small)
    out = base / "out"
    out.mkdir()
    env = bare_environment(base / "home")
    try:
        for name, kind, make in SETS:
            began = time.perf_counter()
            root = place.root / name
            root.mkdir()
            known = make(root, small)
            known.update(own_sizes(root), kind=kind)
            result["sets"][name] = known
            print(f"{name}: {known} in {time.perf_counter() - began:.1f} s", flush=True)
        result["machine"] = machine(place.root)
        if place.cold is None:
            # What was just written is still on its way to the drive: that ends here.
            place.forget()

        for name, kind, _ in SETS:
            known, tasks = result["sets"][name], []
            for task in defined[kind]:
                if SYSTEM not in task.get("only", [SYSTEM]):
                    continue
                for key in (task["program"], f"{task['program']}-before"):
                    if key in ready:
                        before = key.endswith("-before")
                        # Each version is given its own words, and not those of the other too.
                        args = task["args"] + known_words(ready[key], task, env, out)
                        own = {**task, "args": args}
                        tasks.append((task["id"] + "-before" * before, own, ready[key]))

            def once(key, task, program):
                (out / "found").unlink(missing_ok=True)
                fill = {"folder": place.root / name, "out": out / "found"}
                command = [program, *(a.format(**fill) for a in task["args"])]
                seconds, memory, said = clock.run((name, key), command, env, out)
                if "{out}" in task["args"]:
                    try:
                        said = (out / "found").read_text(encoding="utf-8", errors="replace")
                    except OSError:
                        raise Failed("it wrote no result") from None
                return seconds, memory, said

            # A first round that is not measured: whether each runs, and what it says.
            running = []
            for key, task, program in tasks:
                try:
                    said = once(key, task, program)[2]
                    try:
                        wrong = READS[task["reads"]](said, known)
                    except Failed:
                        raise
                    except Exception as e:
                        raise Failed(f"what it says has another form: {e}"[:300]) from e
                    if wrong:
                        result["notes"].append({"set": name, "task": key, "wrong": wrong})
                    running.append((key, task, program))
                    print(name, key, wrong or "right", flush=True)
                except Failed as e:
                    result["notes"].append({"set": name, "task": key, "failed": str(e)[:300]})
                    print(name, key, "failed:", e, flush=True)

            rounds = [("warm", 2 if small else TIMES["warm"])]
            if place.cold is None:
                rounds.append(("cold", TIMES["cold"]))
            for mode, times in rounds:
                seen = {key: {"seconds": [], "memory": []} for key, *_ in running}
                for order in in_turn(len(running), times):
                    for key, task, program in [running[at] for at in order]:
                        if key not in seen or (clock.over() and seen[key]["seconds"]):
                            continue
                        if mode == "cold" and place.cold is None:
                            try:
                                place.forget()
                            except Exception as e:
                                place.cold = f"{BROKE_OFF}: {e}"[:300]
                        if mode == "cold" and place.cold is not None:
                            break
                        try:
                            if mode == "cold":
                                # Its own file is in memory again: not that is measured.
                                run([program, "--version"], env, out, 30)
                            seconds, memory, _ = once(key, task, program)
                        except Exception as e:
                            why = f"in a {mode} run: {e}"[:300]
                            result["notes"].append({"set": name, "task": key, "failed": why})
                            del seen[key]
                            continue
                        seen[key]["seconds"].append(round(seconds, 5))
                        seen[key]["memory"].append(memory)
                # One that failed is not tried in another way.
                running = [r for r in running if r[0] in seen]
                for key, got in seen.items():
                    if not got["seconds"]:
                        continue
                    result["runs"].append({"set": name, "mode": mode, "task": key, **got})
                    print(f"  {mode:4} {key:20} {statistics.median(got['seconds']):.3f} s", flush=True)
        result["cold"] = place.cold or "ok"
    finally:
        place.close()
    return result


def main():
    parse = argparse.ArgumentParser()
    parse.add_argument("plan")
    parse.add_argument("out")
    parse.add_argument("--small", action="store_true")
    asked = parse.parse_args()
    defined = json.loads((HERE / "programs.json").read_text(encoding="utf-8"))
    plan = json.loads(Path(asked.plan).read_text(encoding="utf-8"))
    base = Path(tempfile.mkdtemp(prefix="bench-", dir=os.environ.get("RUNNER_TEMP")))
    try:
        result = measure(defined, plan, base.resolve(), asked.small)
        Path(asked.out).write_text(json.dumps(result), encoding="utf-8")
    finally:
        shutil.rmtree(base, ignore_errors=True)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
