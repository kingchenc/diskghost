"use strict";

// Pure helpers shared by the UI (as globals) and its unit tests (as a Node
// module). Nothing in here touches the DOM or Tauri.
(function (root, factory) {
  const lib = factory();
  if (typeof module !== "undefined" && module.exports) module.exports = lib;
  else Object.assign(root, lib);
})(typeof globalThis !== "undefined" ? globalThis : this, function () {
  // Bytes as a short human string: 1536 -> "1.5 KB".
  function human(bytes) {
    const u = ["B", "KB", "MB", "GB", "TB", "PB"];
    let s = bytes, i = 0;
    while (s >= 1024 && i < u.length - 1) { s /= 1024; i++; }
    return i === 0 ? `${bytes} B` : `${s.toFixed(1)} ${u[i]}`;
  }

  // Whether a folder entry was not read at all (beyond the depth limit). An
  // entry without `complete` was read in full.
  function unmeasured(item) {
    return item.complete === false && !item.size;
  }

  // Whether the depth limit cut the view short. A folder that was left out by
  // intent is not complete either, but says so itself.
  function cutByDepth(view) {
    return view.complete === false && !(view.not_entered || []).some((n) => n.path === view.root);
  }

  // The folders a scan left out by intent: how many, and the first ones named.
  function notEnteredText(all, shown = 4) {
    const left = (all || []).filter((n) => n.reason !== "shown_elsewhere");
    const paths = left.map((n) => n.path);
    const more = paths.length > shown ? ", …" : "";
    return { count: paths.length, paths: paths.slice(0, shown).join(", ") + more };
  }

  // A folder's size as far as it is known: "≥ 1.5 KB" when part of it was not
  // read, `notMeasured` when none of it was.
  function sizeText(item, notMeasured) {
    if (item.complete !== false) return human(item.size);
    return unmeasured(item) ? notMeasured : `≥ ${human(item.size)}`;
  }

  // A folder's file count, formatted by `fmt`, the same way ("—" when not
  // read at all).
  function countText(item, fmt) {
    const n = fmt(item.file_count);
    if (item.complete !== false) return n;
    return unmeasured(item) ? "—" : `≥ ${n}`;
  }

  // A signed byte difference: +1.5 KB / -1.5 KB / 0 B.
  function humanDelta(delta) {
    if (!delta) return "0 B";
    return (delta > 0 ? "+" : "-") + human(Math.abs(delta));
  }

  function fmtMs(ms) {
    if (ms < 1000) return `${Math.round(ms)} ms`;
    const s = ms / 1000;
    if (s < 60) return `${s.toFixed(1)} s`;
    const m = Math.floor(s / 60);
    return `${m}m ${Math.round(s - m * 60)}s`;
  }

  // Whether a path is one of Windows. Where it begins with a "/" it is not, and a
  // "\\" in it is part of a name.
  function isWindows(path) {
    const p = String(path);
    return !p.startsWith("/") && (p.includes("\\") || /^[A-Za-z]:/.test(p));
  }

  function baseName(p) {
    const parts = String(p).split(String(p).startsWith("/") ? "/" : /[\\/]/).filter(Boolean);
    return parts[parts.length - 1] || p;
  }

  // Unix seconds -> "YYYY-MM-DD HH:MM" in the viewer's local time.
  function fmtDate(secs) {
    const d = new Date(secs * 1000);
    const p = (n) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
  }

  // Breadcrumb segments for a path: [{label, target}], where `target` is the
  // full path to scan when that segment is clicked. A drive root becomes
  // "C:\" (not "C:", which Windows resolves to the drive's working directory),
  // a POSIX root "/", and a UNC share "\\server\share" stays one segment.
  function crumbs(path) {
    const p = String(path);
    const win = isWindows(p);
    const sep = win ? "\\" : "/";
    let parts = p.split(p.startsWith("/") ? /\/+/ : /[\\/]+/).filter((s, i) => s !== "" || i === 0);
    const out = [];
    let acc = "";
    if (win && p.startsWith("\\\\") && parts.length >= 3) {
      acc = `\\\\${parts[1]}\\${parts[2]}`;
      out.push({ label: acc, target: acc });
      parts = parts.slice(3);
    } else if (parts.length && parts[0] === "") {
      acc = "/";
      out.push({ label: "/", target: "/" });
      parts = parts.slice(1);
    } else if (parts.length && win && /^[A-Za-z]:$/.test(parts[0])) {
      acc = `${parts[0]}\\`;
      out.push({ label: parts[0], target: acc });
      parts = parts.slice(1);
    }
    for (const part of parts) {
      acc = acc === "" || acc.endsWith(sep) ? acc + part : acc + sep + part;
      out.push({ label: part, target: acc });
    }
    return out;
  }

  // Classic squarified treemap layout. Returns [{item,x,y,w,h}].
  function squarify(items, x, y, w, h) {
    const total = items.reduce((a, i) => a + i.size, 0) || 1;
    const scale = (w * h) / total;
    const boxes = items.map((it) => ({ item: it, area: it.size * scale }));
    const out = [];
    let cx = x, cy = y, cw = w, ch = h;

    const worst = (row, len) => {
      const s = row.reduce((a, r) => a + r.area, 0);
      const mx = Math.max(...row.map((r) => r.area));
      const mn = Math.min(...row.map((r) => r.area));
      return Math.max((len * len * mx) / (s * s), (s * s) / (len * len * mn));
    };
    const layout = (row, horizontal) => {
      const s = row.reduce((a, r) => a + r.area, 0);
      if (horizontal) {
        const rh = s / cw;
        let px = cx;
        for (const r of row) { const rw = r.area / rh; out.push({ item: r.item, x: px, y: cy, w: rw, h: rh }); px += rw; }
        cy += rh; ch -= rh;
      } else {
        const rw = s / ch;
        let py = cy;
        for (const r of row) { const rh = r.area / rw; out.push({ item: r.item, x: cx, y: py, w: rw, h: rh }); py += rh; }
        cx += rw; cw -= rw;
      }
    };

    let i = 0;
    while (i < boxes.length && cw > 0.5 && ch > 0.5) {
      const horizontal = cw >= ch;
      const len = horizontal ? cw : ch;
      const row = [boxes[i]];
      let j = i + 1;
      while (j < boxes.length && worst(row.concat(boxes[j]), len) <= worst(row, len)) {
        row.push(boxes[j]); j++;
      }
      layout(row, horizontal);
      i = j;
    }
    return out;
  }

  // How to colour a folder by its change: a CSS class and a 0..1 strength
  // relative to the biggest change on screen.
  function deltaTint(delta, maxAbs) {
    if (!delta) return { cls: "", strength: 0 };
    const strength = maxAbs > 0 ? Math.min(1, Math.abs(delta) / maxAbs) : 1;
    return { cls: delta > 0 ? "grow" : "shrink", strength };
  }

  // Index a diff report's folder changes by path so rows/tiles can look
  // theirs up: {path -> {delta}} for grown/shrunk, {path -> {added:true}}
  // for new folders. Also returns the biggest |delta| for tint scaling.
  function changesByPath(diff) {
    const map = new Map();
    let maxAbs = 0;
    for (const g of diff.grown || []) { map.set(String(g.path), { delta: g.delta }); maxAbs = Math.max(maxAbs, Math.abs(g.delta)); }
    for (const s of diff.shrunk || []) { map.set(String(s.path), { delta: s.delta }); maxAbs = Math.max(maxAbs, Math.abs(s.delta)); }
    for (const a of diff.added || []) { map.set(String(a.path), { added: true, delta: a.size }); maxAbs = Math.max(maxAbs, a.size); }
    return { map, maxAbs };
  }

  // `part` as a share of `whole`: "42%", "0.4%", "<0.1%"; "" if whole is 0.
  function pct(part, whole) {
    if (!whole) return "";
    const p = (100 * part) / whole;
    if (p > 0 && p < 0.1) return "<0.1%";
    return p < 10 ? `${p.toFixed(1)}%` : `${Math.round(p)}%`;
  }

  // Exclude templates by ecosystem. A pattern matches a whole path, any path
  // component or a file name (see the core's `Options::exclude`), so
  // `node_modules` drops every such folder and `*.pyc` every such file.
  const EXCLUDE_PRESETS = [
    { id: "vcs", patterns: [".git", ".svn", ".hg"] },
    { id: "node", patterns: ["node_modules", ".next", ".nuxt", ".svelte-kit", ".parcel-cache", ".turbo", "bower_components"] },
    { id: "python", patterns: ["__pycache__", ".venv", "venv", ".tox", ".pytest_cache", ".mypy_cache", ".ruff_cache", "*.pyc"] },
    { id: "rust", patterns: ["target"] },
    { id: "jvm", patterns: [".gradle", "build", "out"] },
    { id: "dotnet", patterns: ["bin", "obj", "packages"] },
    { id: "vendor", patterns: ["vendor"] },
    { id: "cpp", patterns: ["CMakeFiles", "cmake-build-*", "*.o", "*.obj", "*.pch", "*.ipch"] },
    { id: "dart", patterns: [".dart_tool", ".pub-cache"] },
    { id: "ide", patterns: [".idea", ".vs", ".vscode", "*.swp"] },
    { id: "caches", patterns: [".cache", "Cache", "cache", "Code Cache", "GPUCache"] },
    { id: "temp", patterns: ["Temp", "tmp", "*.tmp", "*.temp", "*.dmp"] },
    { id: "logs", patterns: ["*.log"] },
    { id: "winsys", patterns: ["$Recycle.Bin", "System Volume Information", "pagefile.sys", "hiberfil.sys", "swapfile.sys"] },
    { id: "macos", patterns: [".DS_Store", ".Trash", ".Spotlight-V100", ".fseventsd"] },
  ];

  // Bumped when a default changes in a way saved settings should pick up.
  const SETTINGS_VERSION = 3;

  const DEFAULT_SETTINGS = {
    version: SETTINGS_VERSION,
    top: 50, // folders / files listed per view
    min_mb: 1, // smaller duplicates are not shown
    keep_copy: "original", // which copy stays, where no other one is chosen
    max_depth: null,
    follow_symlinks: false,
    trash: true, // delete -> Recycle Bin
    parallel: 4, // scans running at once; the rest wait in the queue
    // "auto" (fast, or by the file table where rights are there and it pays) |
    // "fast" (many threads) | "gentle" (HDD / background) | "mft" (file table)
    engine: "auto",
    remember: true, // keep the files of scanned drives for searches over all of them
    hide_held: false, // leave holding folders out of scans
    keep_snapshots: 10, // snapshots kept per scanned folder
    presets: [], // enabled exclude template ids
    preset_off: [], // "id:pattern" switched off inside an enabled template
    custom: [], // [{ pattern, on }]
    window_size: "auto",
    language: "auto",
  };

  // Saved settings over the defaults: unknown keys are dropped, wrong types
  // fall back, numbers are clamped — a hand-edited file can't break the UI.
  function mergeSettings(saved) {
    const s = { ...DEFAULT_SETTINGS, presets: [], preset_off: [], custom: [] };
    if (!saved || typeof saved !== "object") return s;
    const int = (v, lo, hi, dflt) => (Number.isInteger(v) ? Math.min(hi, Math.max(lo, v)) : dflt);
    s.top = int(saved.top, 1, 1000, s.top);
    s.min_mb = int(saved.min_mb, 0, 1_000_000, s.min_mb);
    s.max_depth = saved.max_depth == null ? null : int(saved.max_depth, 1, 100, null);
    // Before version 2 at most 2 scans ran at once; that default is gone.
    if (saved.version >= 2) s.parallel = int(saved.parallel, 1, 8, s.parallel);
    s.keep_snapshots = int(saved.keep_snapshots, 1, 100, s.keep_snapshots);
    if (["original", "shortest", "oldest", "newest"].includes(saved.keep_copy)) s.keep_copy = saved.keep_copy;
    if (["auto", "fast", "gentle", "mft"].includes(saved.engine)) s.engine = saved.engine;
    // Before version 3 "fast" was the default, and nobody had to choose it.
    if (s.engine === "fast" && !(saved.version >= 3)) s.engine = "auto";
    if (typeof saved.follow_symlinks === "boolean") s.follow_symlinks = saved.follow_symlinks;
    if (typeof saved.trash === "boolean") s.trash = saved.trash;
    if (typeof saved.remember === "boolean") s.remember = saved.remember;
    if (typeof saved.hide_held === "boolean") s.hide_held = saved.hide_held;
    const ids = new Set(EXCLUDE_PRESETS.map((p) => p.id));
    if (Array.isArray(saved.presets)) s.presets = saved.presets.filter((id) => ids.has(id));
    if (Array.isArray(saved.preset_off)) s.preset_off = saved.preset_off.filter((k) => typeof k === "string");
    if (Array.isArray(saved.custom)) {
      s.custom = saved.custom
        .filter((c) => c && typeof c.pattern === "string" && c.pattern.trim())
        .map((c) => ({ pattern: c.pattern.trim(), on: c.on !== false }));
    }
    if (["auto", "maximized", "1080p", "1440p", "4k"].includes(saved.window_size)) s.window_size = saved.window_size;
    if (["auto", "en", "de"].includes(saved.language)) s.language = saved.language;
    return s;
  }

  // Every exclude pattern the settings switch on, once each, in a stable order.
  function activeExcludes(s) {
    const out = [];
    const off = new Set(s.preset_off || []);
    for (const p of EXCLUDE_PRESETS) {
      if (!(s.presets || []).includes(p.id)) continue;
      for (const pat of p.patterns) if (!off.has(`${p.id}:${pat}`)) out.push(pat);
    }
    for (const c of s.custom || []) if (c.on) out.push(c.pattern);
    return [...new Set(out)];
  }

  // File extension -> category, for the "what is it made of" chart.
  const CATEGORY_EXTS = {
    video: "mp4 mkv avi mov wmv flv webm m4v mpg mpeg m2ts mts vob 3gp ts",
    image: "jpg jpeg png gif bmp tif tiff webp heic heif avif raw cr2 cr3 nef arw dng psd xcf svg ico",
    audio: "mp3 wav flac aac ogg oga m4a wma opus aiff aif mid midi",
    archive: "zip rar 7z tar gz tgz bz2 xz zst lz4 cab",
    diskimage: "iso img vhd vhdx vmdk vdi qcow2 dmg wim esd",
    document: "pdf doc docx xls xlsx ppt pptx odt ods odp rtf txt md csv epub",
    code: "js mjs cjs ts tsx jsx py rs go java kt c cc cpp h hpp cs php rb swift dart lua json xml yaml yml toml html htm css scss sql sh ps1 bat cmd vue map",
    program: "exe dll sys msi msix so dylib lib a jar apk appx pdb node",
    gamedata: "pak uasset ubulk utoc ucas vpk bsa ba2 unity3d assets resource bundle forge",
    database: "db sqlite sqlite3 mdb accdb mdf ldf ndf",
  };
  const EXT_CATEGORY = new Map();
  for (const [cat, list] of Object.entries(CATEGORY_EXTS)) {
    for (const ext of list.split(" ")) EXT_CATEGORY.set(ext, cat);
  }
  function categoryOf(ext) {
    return EXT_CATEGORY.get(String(ext).toLowerCase()) || "other";
  }

  // Fold per-extension stats into categories, largest first. Each category
  // keeps its extensions (largest first) for the hover detail.
  function categorize(extensions) {
    const cats = new Map();
    for (const e of extensions || []) {
      const id = categoryOf(e.ext);
      const c = cats.get(id) || { id, size: 0, count: 0, exts: [] };
      c.size += e.size;
      c.count += e.count;
      c.exts.push(e);
      cats.set(id, c);
    }
    const out = [...cats.values()];
    for (const c of out) c.exts.sort((a, b) => b.size - a.size);
    return out.sort((a, b) => b.size - a.size);
  }

  // "< 4 KB", "4 KB – 64 KB", "≥ 4 GB" for the size-distribution buckets.
  function bucketLabel(buckets, i) {
    const short = (b) => human(b).replace(".0 ", " ");
    const lo = i > 0 ? buckets[i - 1].upper : null;
    const hi = buckets[i].upper;
    if (lo == null) return `< ${short(hi)}`;
    if (hi == null) return `≥ ${short(lo)}`;
    return `${short(lo)} – ${short(hi)}`;
  }

  // What a category stands for, as the backend sifts by it.
  function endingsOf(cat) {
    if (!cat) return null;
    if (cat === "other") return { of: [...EXT_CATEGORY.keys()], others: true };
    return { of: CATEGORY_EXTS[cat].split(" "), others: false };
  }

  // What of a duplicate search is shown: the settings and what was chosen in its
  // view. All of it works on what was found, none of it needs a new search.
  function siftOf(s, choose = {}) {
    return {
      min_size: s.min_mb * 1024 * 1024,
      exclude: activeExcludes(s),
      max_depth: s.max_depth,
      text: choose.text || "",
      endings: endingsOf(choose.cat),
      folders_of: choose.folders?.group ?? null,
      // A plan that was opened has its own rule.
      keep: choose.asPlanned ? null : s.keep_copy,
      // Copies on another drive may be a backup: off until it is switched on.
      across_drives: Boolean(choose.across),
      sort: choose.sort || "saves",
    };
  }

  // The folders above a file, the nearest first; `up` is what the backend counts.
  function foldersAbove(path) {
    return crumbs(path).slice(0, -1).reverse().map((c, up) => ({ path: c.target, up }));
  }

  // Lists of any length: browsers draw nothing below some 33 million pixels, so a
  // longer one is squeezed, and only its scroll bar moves in larger steps.
  const MOST_PIXELS = 30_000_000;
  function listHeight(rows, rowH) {
    return Math.min(rows * rowH, MOST_PIXELS);
  }
  // The row at the upper edge, with its fraction, and where that is scrolled to.
  function rowAt(scrollTop, rows, rowH, viewH) {
    const height = listHeight(rows, rowH);
    if (height === rows * rowH) return scrollTop / rowH;
    const last = rows - viewH / rowH;
    return Math.max(0, Math.min(1, scrollTop / (height - viewH))) * last;
  }
  function scrollFor(row, rows, rowH, viewH) {
    const height = listHeight(rows, rowH);
    if (height === rows * rowH) return row * rowH;
    return (row / (rows - viewH / rowH)) * (height - viewH);
  }

  // The drive a path lives on ("c:", "\\server\share", "/"), for scheduling.
  function driveKey(path) {
    const p = String(path);
    const m = p.match(/^([A-Za-z]:)/);
    if (m) return m[1].toLowerCase();
    if (p.startsWith("\\\\")) return crumbs(p)[0].target.toLowerCase();
    return "/";
  }

  // Which queued jobs may start now so that no more than `maxParallel` run at
  // once. Jobs on a drive nothing is reading yet go first (oldest first among
  // them): different disks scan in parallel for free, the same disk shares
  // its bandwidth.
  function jobsToStart(jobs, maxParallel) {
    const running = jobs.filter((j) => j.state === "running");
    let free = Math.max(0, maxParallel - running.length);
    const busy = new Set(running.map((j) => driveKey(j.root)));
    const queued = jobs.filter((j) => j.state === "queued");
    const out = [];
    for (const idleFirst of [true, false]) {
      for (const j of queued) {
        if (!free || out.includes(j)) continue;
        if (idleFirst && busy.has(driveKey(j.root))) continue;
        out.push(j);
        busy.add(driveKey(j.root));
        free--;
      }
    }
    return out;
  }

  // The tiles of one map level: real folders plus, so the areas add up to the
  // folder's total, the files sitting directly in it and the folders that
  // didn't make the list. Pseudo tiles carry `rest` and no path.
  function mapItems(total, children, rootFilesSize) {
    const items = children.filter((c) => c.size > 0).map((c) => ({ ...c }));
    const listed = items.reduce((a, c) => a + c.size, 0);
    if (rootFilesSize > 0) items.push({ path: null, size: rootFilesSize, rest: "files" });
    const other = total - listed - (rootFilesSize || 0);
    if (other > 0) items.push({ path: null, size: other, rest: "other" });
    return items.sort((a, b) => b.size - a.size);
  }

  // The folder above `path`, or null at a root ("C:\", "/", a UNC share).
  function parentPath(path) {
    const parts = crumbs(path);
    return parts.length > 1 ? parts[parts.length - 2].target : null;
  }

  // Whether `path` is `root` or lies below it. Windows paths compare
  // case-insensitively and with either separator.
  function isUnder(path, root) {
    const win = isWindows(path) || isWindows(root);
    const norm = (s) => {
      let x = String(s);
      if (win) x = x.replace(/\//g, "\\").toLowerCase();
      return x.replace(win ? /\\+$/ : /\/+$/, "");
    };
    const p = norm(path), r = norm(root);
    return p === r || p.startsWith(r + (win ? "\\" : "/"));
  }

  return {
    human, humanDelta, unmeasured, cutByDepth, notEnteredText, sizeText, countText, fmtMs, baseName, fmtDate, crumbs, squarify, deltaTint, changesByPath,
    pct, EXCLUDE_PRESETS, DEFAULT_SETTINGS, mergeSettings, activeExcludes, categoryOf,
    categorize, bucketLabel, jobsToStart, driveKey, mapItems, parentPath, isUnder, SETTINGS_VERSION,
    endingsOf, siftOf, foldersAbove, listHeight, rowAt, scrollFor,
  };
});
