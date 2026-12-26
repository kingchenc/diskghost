"use strict";

// Duplicates and what becomes of them: the list of what was found, the preview in
// which each file is switched on or off, carrying that out, what is held, and the
// ignore list. The backend keeps the groups; this page asks for the lines it draws
// and sends back numbers. The helpers it uses (el, t, ask, ...) are app.js's.

// ------------------------------- long lists -------------------------------
// Only the rows in view are drawn, and only those are asked for, a hundred at once.
// What was drawn stays until its newer version is there, so nothing flickers.
const PART = 100;
const ROW_H = 36;

function rowList(fetchPart, drawRow) {
  const inner = el("div", { class: "vlist-inner" });
  const box = el("div", { class: "vlist", tabindex: "-1" }, inner);
  let rows = 0, round = 0, queued = false;
  let parts = new Map(); // number -> { rows, round }

  const need = (n) => {
    const known = parts.get(n);
    if (known?.round === round) return;
    const asked = round;
    parts.set(n, { rows: known?.rows, round: asked });
    fetchPart(n * PART, PART).then((got) => {
      if (asked !== round) return;
      parts.set(n, { rows: got, round: asked });
      soon();
    }, (e) => { if (asked === round) status(errText(e), true); });
  };
  const paint = () => {
    queued = false;
    const viewH = box.clientHeight;
    if (!viewH || !box.isConnected) return;
    const first = rowAt(box.scrollTop, rows, ROW_H, viewH);
    const from = Math.max(0, Math.floor(first) - 4);
    const to = Math.min(rows, Math.ceil(first + viewH / ROW_H) + 4);
    if (parts.size > 300) parts = new Map([...parts].slice(-100));
    for (let n = Math.floor(from / PART); n * PART < to; n++) need(n);
    // What has the keyboard keeps it when its row is drawn anew.
    const focus = inner.contains(document.activeElement) ? document.activeElement.dataset.key : null;
    const frag = document.createDocumentFragment();
    for (let k = from; k < to; k++) {
      const row = parts.get(Math.floor(k / PART))?.rows?.[k % PART];
      const node = row ? drawRow(row, k) : el("div", { class: "drow" });
      node.style.top = `${box.scrollTop + (k - first) * ROW_H}px`;
      frag.append(node);
    }
    inner.replaceChildren(frag);
    if (focus) inner.querySelector(`[data-key="${focus}"]`)?.focus({ preventScroll: true });
  };
  const soon = () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(paint);
  };
  box.addEventListener("scroll", soon, { passive: true });
  new ResizeObserver(soon).observe(box);
  // A squeezed list still moves by rows under the wheel.
  box.addEventListener("wheel", (e) => {
    if (e.ctrlKey || listHeight(rows, ROW_H) === rows * ROW_H) return;
    e.preventDefault();
    const by = e.deltaMode ? e.deltaY * (e.deltaMode === 1 ? 1 : box.clientHeight / ROW_H) : e.deltaY / ROW_H;
    const row = rowAt(box.scrollTop, rows, ROW_H, box.clientHeight) + by;
    box.scrollTop = scrollFor(Math.max(0, row), rows, ROW_H, box.clientHeight);
  }, { passive: false });
  return {
    node: box,
    // Another list, or the same with other rows. `top`: from its beginning.
    reset(n, top) {
      rows = n;
      round++;
      if (top) parts.clear();
      inner.style.height = `${listHeight(rows, ROW_H)}px`;
      if (top) box.scrollTop = 0;
      soon();
    },
    // The same rows, some of them changed.
    again() { round++; soon(); },
  };
}

// The name of a file with its folder before it: the folder is cut, not the name.
function pathCell(path) {
  const name = baseName(path);
  const dir = String(path).slice(0, String(path).length - name.length);
  return el("span", { class: "dpath", title: path },
    el("span", { class: "dir", text: dir }), el("span", { class: "nm", text: name }));
}

// ----------------------------- what is shown ------------------------------
let ignoreRound = 0; // counts the changes of the ignore list
let dupUi = null; // the duplicates view on screen

const wanted = (j) => JSON.stringify([siftOf(settings, j.choose), ignoreRound]);

// Show what the settings, the ignore list and the view's own filters let through -
// of what was found, without a new search. One call at a time: the last one counts.
async function siftDupes(j, top = false) {
  j.siftTop ||= top;
  if (j.sifting) { j.siftAgain = true; return; }
  j.sifting = true;
  do {
    j.siftAgain = false;
    const key = wanted(j);
    try {
      j.shown = await invoke("sift_dupes", { job: j.id, sift: siftOf(settings, j.choose) });
      j.siftError = null;
    } catch (e) {
      j.siftError = errText(e);
    }
    j.sifted = key;
  } while (j.siftAgain);
  j.sifting = false;
  if (!byId(j.id)) return;
  renderJobs();
  if (dupUi?.job === j) {
    dupUi.refresh(j.siftTop);
    j.siftTop = false;
  }
}

// A setting or the ignore list changed: what is on screen follows at once, the
// others when they are looked at.
function dupesFollow() {
  const j = active();
  if (j?.shown && !work && j.sifted !== wanted(j)) siftDupes(j);
}

function foundIt(j, found) {
  j.found = found;
  j.notEntered = found.not_entered;
  j.choose = { sort: "saves", asPlanned: j.kind === "plan", across: found.across_drives };
  j.outcome = null;
  j.sifted = null;
}

function dupesSub(j) {
  if (!j.shown) return "";
  return `${groupsOf(j.shown.groups)} · ${human(j.shown.saves)} ${t("reclaimable")}`;
}

// The list of what was found, and the same as the preview of a clean-up, where
// each group and file has its switch.
function dupesView(j) {
  if (j.kind === "plan") j.preview = true;
  const preview = Boolean(j.preview);
  const wrap = el("div", { class: "dupview" });
  const head = el("div", { class: "viewhead" });
  const all = j.kind === "everywhere";
  if (preview && j.kind !== "plan") {
    head.append(el("button", { type: "button", class: "small", onclick: () => { j.preview = false; renderMain(); } }, `← ${t("back")}`));
  }
  const title = j.kind === "plan" ? `📋 ${t("planOf")} ${fmtDate(j.found.made)} — ${j.found.roots.join(", ")}`
    : preview ? `🧹 ${all ? t("cleanUp") : `${t("cleanUpIn")} ${j.root}`}` : `👯 ${all ? t("dupesEverywhere") : `${t("dupesIn")} ${j.root}`}`;
  head.append(el("div", { class: "crumbs" }, el("span", { class: "crumb cur", text: title })), el("span", { class: "grow" }));
  if (preview) head.append(el("button", { type: "button", class: "small", onclick: () => savePlan(j) }, `💾 ${t("savePlan")}`));
  else head.append(el("button", { type: "button", class: "small", onclick: () => rescan(j) }, `↻ ${t("rescan")}`));
  wrap.append(head);

  const notes = el("div", { class: "dupnotes" });
  const sums = el("div", { class: "kpis" });
  wrap.append(notes, sums);

  // What is chosen here works on what was found, at once.
  const choose = (patch) => { Object.assign(j.choose, patch); siftDupes(j, true); };
  const filter = el("input", { type: "text", value: j.choose.text || "", placeholder: t("filterFiles"), spellcheck: "false", oninput: (e) => choose({ text: e.target.value }) });
  const cats = Object.keys(catIcon);
  const bar = el("div", { class: "dupbar" },
    preview ? el("button", { type: "button", onclick: () => turn(j, "all", true) }, `☑ ${t("allOn")}`) : null,
    preview ? el("button", { type: "button", onclick: () => turn(j, "all", false) }, `☐ ${t("allOff")}`) : null,
    filter,
    selectInput(j.choose.cat || "", [["", t("allCategories")], ...cats.map((c) => [c, `${catIcon[c]} ${t(`cat_${c}`)}`])], (cat) => choose({ cat })),
    el("label", { class: "inlabel" }, `${t("from")} `,
      numberInput(settings.min_mb, 0, 1_000_000, (v) => { settings.min_mb = v ?? 0; saveSettings(); }), " MB"),
    el("label", { class: "inlabel" }, `${t("sort")} `,
      selectInput(j.choose.sort, [["saves", t("sortWasted")], ["size", t("sortSize")], ["files", t("sortCount")]], (sort) => choose({ sort }))),
    preview && j.shown?.volumes?.length > 1 ? acrossSwitch(j, choose) : null,
    el("span", { class: "grow" }),
    preview ? null : el("button", { type: "button", class: "primary", id: "btn-clean", onclick: () => { j.preview = true; renderMain(); } }, `🧹 ${t("cleanUp")}`));
  wrap.append(bar);
  const chips = el("div", { class: "chips" });
  wrap.append(chips);

  const tabs = [["groups", t(all ? "tabProven" : "tabGroups")], ["sets", t("tabFolderSets")]];
  if (all) {
    tabs.push(["likely", `${t("tabLikely")} (${num(j.found.likely.groups)})`], ["same_size", `${t("tabSameSize")} (${num(j.found.same_size.groups)})`]);
  }
  const tab = preview ? "groups" : tabs.find(([id]) => id === j.dupTab)?.[0] || "groups";
  const sets = tab === "sets", alike = tab === "likely" || tab === "same_size";
  if (!preview) {
    wrap.append(el("div", { class: "tabs" }, tabs.map(([id, label]) =>
      el("button", { type: "button", class: `tab${id === tab ? " on" : ""}`, onclick: () => { j.dupTab = id; renderMain(); } }, label))));
  }
  const body = el("div", { class: "card duplist" });
  wrap.append(body);
  const list = sets || alike ? null : rowList((from, n) => invoke("dupe_rows", { job: j.id, from, n }), (row) => dupeRow(j, row, preview));
  const empty = el("div", { class: "ok pad" });
  if (list) body.append(list.node, empty);

  const goes = el("span", { class: "sum" });
  const go = el("button", { type: "button", class: "primary", onclick: () => carryOut(j) });
  if (preview) {
    const how = selectInput(j.how || "hold", ["hold", "trash", "delete", "hardlink"].map((h) => [h, t(`how_${h}`)]), (v) => { j.how = v; countOn(); });
    wrap.append(el("div", { class: "card goes" }, goes, el("span", { class: "grow" }), how, go));
  }

  // What is switched on, wherever it is said.
  function countOn() {
    const on = j.shown.on;
    goes.textContent = on.files ? t("isOn")(filesOf(on.files), groupsOf(on.groups), human(on.saves)) : t("nothingOn");
    go.textContent = t(`go_${j.how || "hold"}`);
    go.className = (j.how || "hold") === "hold" ? "primary" : "danger";
    go.disabled = !on.files;
  }

  function refresh(top) {
    notes.replaceChildren(...dupeNotes(j, preview));
    const s = j.shown;
    wrap.classList.toggle("busy", !s);
    if (!s) return;
    sums.replaceChildren(
      kpi(t("reclaimableAll"), human(s.saves), `${groupsOf(s.groups)} · ${filesOf(s.files)}`),
      kpi(t("shownOf"), num(s.groups), t("ofGroups")(num(s.all))),
      preview ? kpi(t("switchedOn"), human(s.on.saves), `${filesOf(s.on.files)} · ${groupsOf(s.on.groups)}`, { id: "kpi-on" })
        : kpi(t("kScan"), fmtMs(j.elapsedMs || 0), j.found.skipped ? `${num(j.found.skipped)} ${t("kSkipped")}` : t("kNoSkip")));
    chips.replaceChildren();
    if (j.choose.folders) {
      chips.append(el("span", { class: "chip" }, `📁 ${t("folderFilter")}: ${j.choose.folders.dirs.map((d) => baseName(d)).join(" ⇄ ")}`,
        el("button", { type: "button", class: "x", title: t("close"), onclick: () => choose({ folders: null }) }, "✕")));
    }
    if (preview) countOn();
    empty.textContent = s.rows ? "" : s.all ? t("noneShown") : t("noDupes");
    if (list) list.reset(s.rows, top);
    else if (alike) requestAnimationFrame(() => alikeList(j, body, tab));
    else folderSetsTable(j, body, choose);
  }
  dupUi = {
    job: j, refresh,
    // Switches changed, the rows did not.
    turned(on) {
      j.shown.on = on;
      const v = $("kpi-on");
      if (v) {
        v.querySelector(".v").textContent = human(on.saves);
        v.querySelector(".s").textContent = `${filesOf(on.files)} · ${groupsOf(on.groups)}`;
      }
      if (preview) countOn();
      list?.again();
    },
  };
  refresh(false);
  if (j.sifted !== wanted(j)) siftDupes(j);
  return wrap;
}

// Copies on another drive than the file that stays may be a backup: they go only
// where that is switched on here.
function acrossSwitch(j, choose) {
  const box = el("input", { type: "checkbox", id: "across", onchange: (e) => choose({ across: e.target.checked }) });
  box.checked = Boolean(j.choose.across);
  return el("label", { class: "inlabel", title: t("acrossD") }, box, ` ${t("across")}`);
}

// What has to be said of the result, a line each.
function dupeNotes(j, preview) {
  const out = [];
  const say = (text, calm = true, ...more) => out.push(el("div", { class: `notice${calm ? " calm" : ""}` }, text, ...more));
  if (j.outcome) out.push(outcomeBox(j.outcome, () => { j.outcome = null; dupUi?.refresh(false); }));
  if (j.siftError) say(`⚠ ${j.siftError}`, false);
  if (j.found.broken_off) say(`⚠ ${t("brokenOff")}`, false);
  for (const why of j.found.unreadable || []) say(`⚠ ${why}. ${t("scanAgain")}`, false);
  const leftOut = notEnteredNote(j.notEntered);
  if (leftOut) out.push(leftOut);
  const s = j.shown;
  if (preview && j.choose.across && s?.volumes?.length > 1) say(`⚠ ${t("acrossSay")}`, false);
  if (s?.ignored) {
    say(`🙈 ${t("ignoredSay")(filesOf(s.ignored), s.ignored_like)} `, true,
      el("button", { type: "button", class: "link-btn", onclick: () => openSettings("ignore") }, t("ignoreShow")));
  }
  if (s?.excluded) {
    say(`⛔ ${t("excludedSay")(filesOf(s.excluded))} `, true,
      el("button", { type: "button", class: "link-btn", onclick: () => openSettings("excludes") }, t("excludedShow")));
  }
  out.push(el("div", { class: "muted", text: preview ? t("previewHint") : j.kind === "everywhere" ? `${t("everywhereHint")} ${t("onlyAlike")}` : t("dupHint") }));
  return out;
}

// Which folders have files in common; a click shows only those.
async function folderSetsTable(j, body, choose) {
  const most = 500;
  const shown = j.shown;
  let sets;
  try { sets = await invoke("dupe_sets", { job: j.id, most }); } catch (e) { return status(errText(e), true); }
  if (j.shown !== shown || !body.isConnected) return;
  const table = el("table", { class: "table" },
    el("thead", {}, el("tr", {}, el("th", { text: t("colFolders") }), el("th", { class: "num", text: t("groups") }),
      el("th", { class: "num", text: t("colFiles") }), el("th", { class: "num", text: t("reclaimable") }))),
    el("tbody", {}, sets.map((s) => el("tr", {
      class: "click",
      onclick: () => { j.dupTab = "groups"; j.choose.folders = { group: s.group, dirs: s.dirs }; renderMain(); choose({}); },
    },
    el("td", { class: "namecell" }, s.dirs.length === 1
      ? [el("div", { class: "nm", text: `${baseName(s.dirs[0])} — ${t("sameFolder")}` }), el("div", { class: "pth", text: s.dirs[0] })]
      : s.dirs.map((d) => el("div", { class: "pth", text: `📁 ${d}` }))),
    el("td", { class: "num", text: num(s.groups) }),
    el("td", { class: "num", text: num(s.files) }),
    el("td", { class: "num", text: human(s.saves) })))));
  body.replaceChildren(el("div", { class: "vlist" }, sets.length ? table : el("div", { class: "ok pad", text: t(shown.all ? "noneShown" : "noDupes") }),
    sets.length === most ? el("div", { class: "muted pad", text: t("firstOnes")(num(most)) }) : null));
}

function dupeRow(j, r, preview) {
  if (r.row === "group") {
    const box = preview && el("input", {
      type: "checkbox", title: t("groupSwitch"), "aria-label": t("groupSwitch"), disabled: !r.can, "data-key": `g${r.group}`,
      onchange: () => turn(j, { group: { group: r.group } }, !r.on),
    });
    if (box) {
      box.checked = r.can > 0 && r.on === r.can;
      box.indeterminate = r.on > 0 && r.on < r.can;
    }
    return el("div", { class: "drow dgroup" }, el("span", { class: "dsw" }, box),
      el("span", { class: "badge", text: `${num(r.files)}×` }),
      el("b", { text: human(r.size) }),
      el("span", { class: "muted", text: `✓ ${t("identical")}` }),
      el("span", { class: "grow" }),
      r.on ? el("span", { class: "going", text: t("goesFrees")(num(r.on), human(r.on_saves)) }) : null,
      el("span", { class: "waste", text: `${human(r.saves)} ${t("reclaimable")}` }));
  }
  const at = { group: r.group, file: r.file };
  const why = r.stays && !r.away ? t(`stays_${r.stays}`) : r.frees_nothing && !r.kept ? t("freesNothing") : "";
  const volumes = j.shown?.volumes || [];
  const drive = r.away || volumes.length > 1 ? driveTag(volumes[r.volume]) : null;
  const away = r.away ? " away" : "";
  if (!preview) {
    return el("div", { class: `drow dfile${r.kept ? " kept" : ""}${away}` }, el("span", { class: "dsw" }), pathCell(r.path), drive,
      why ? el("span", { class: "muted why", text: why }) : null);
  }
  const box = el("input", {
    type: "checkbox", title: t("fileSwitch"), "aria-label": `${t("fileSwitch")}: ${r.path}`, disabled: r.kept || r.locked,
    "data-key": `f${r.group}-${r.file}`, onchange: () => turn(j, { file: at }, !r.on),
  });
  box.checked = r.on;
  const keep = el("input", {
    type: "radio", disabled: r.away, title: t(r.away ? "stays_away" : "keepThis"), "aria-label": `${t("keepThis")}: ${r.path}`, "data-key": `k${r.group}-${r.file}`,
    onchange: () => letStay(j, { file: at }),
  });
  keep.checked = r.kept;
  return el("div", { class: `drow dfile${r.kept ? " kept" : r.on ? " on" : ""}${away}`, oncontextmenu: (e) => { e.preventDefault(); fileMenu(j, r); } },
    el("span", { class: "dsw" }, box),
    el("label", { class: "dkeep" }, keep, el("span", { text: r.kept ? t("stays") : "" })),
    pathCell(r.path), drive,
    why ? el("span", { class: "muted why", text: why }) : null,
    r.on ? el("span", { class: "going", text: t("goes") }) : null,
    el("button", { type: "button", class: "del more", title: t("moreActions"), "aria-label": t("moreActions"), "data-key": `m${r.group}-${r.file}`, onclick: () => fileMenu(j, r) }, "⋯"));
}

// ------------------------------- switching -------------------------------
async function told(j, name, args) {
  try {
    const on = await invoke(name, { job: j.id, ...args });
    if (dupUi?.job === j) dupUi.turned(on);
    return true;
  } catch (e) {
    status(errText(e), true);
    return false;
  }
}
const turn = (j, which, on) => told(j, "switch_dupes", { which, on });
const letStay = (j, which) => told(j, "keep_dupe", { which });

// A path or a pattern has to say where it begins: nobody knows the app's folder.
const ignoreErr = (e) => (errText(e) === "not whole" ? t("ignoreNotWhole") : errText(e));

// What can be done with a file and the folders above it.
function fileMenu(j, r) {
  const dlg = $("menu-dlg");
  const above = foldersAbove(r.path);
  let up = 0;
  const pick = selectInput("0", above.map((f) => [String(f.up), f.path]), (v) => { up = Number(v); });
  const folder = () => ({ folder: { group: r.group, file: r.file, up } });
  const act = (label, f) => el("button", { type: "button", onclick: async () => { dlg.close(); await f(); } }, label);
  const ignored = async (what) => {
    status(t("ignoredNow")(what));
    ignoreRound++;
    dupesFollow();
  };
  const ignore = async (args) => {
    try { await ignored(await invoke("ignore_dupe", { job: j.id, group: r.group, file: r.file, ...args })); } catch (e) { status(errText(e), true); }
  };
  const ending = (baseName(r.path).match(/.\.([^.]+)$/) || [])[1];
  const pattern = el("input", { type: "text", spellcheck: "false", value: ending ? `*.${ending}` : baseName(r.path), "aria-label": t("ignorePattern") });
  const section = (title, ...kids) => el("section", { class: "set-sec" }, el("h2", { text: title }), ...kids);
  dlg.replaceChildren(el("div", { class: "dlg-in" },
    el("div", { class: "dlg-head" }, el("h2", { text: baseName(r.path) }),
      el("button", { type: "button", class: "icon-btn", "aria-label": t("close"), onclick: () => dlg.close() }, "✕")),
    el("div", { class: "dlg-body" },
      section(t("menuFolder"), pick,
        el("div", { class: "menurow" },
          act(`☑ ${t("folderOn")}`, () => turn(j, folder(), true)),
          act(`☐ ${t("folderOff")}`, () => turn(j, folder(), false)),
          act(`📌 ${t("folderStays")}`, () => letStay(j, folder())),
          act(`🙈 ${t("ignoreFolder")}`, () => ignore({ up })))),
      section(t("menuFile"), el("div", { class: "path", text: r.path }),
        el("div", { class: "menurow" }, act(`🙈 ${t("ignoreFile")}`, () => ignore({ up: null })))),
      section(t("ignorePattern"), el("div", { class: "desc", text: t("ignorePatternD") }),
        el("div", { class: "addrow" }, pattern, act(`🙈 ${t("ignoreIt")}`, async () => {
          try { await ignored((await invoke("ignore_add", { what: pattern.value })).what); } catch (e) { status(ignoreErr(e), true); }
        }))))));
  dlg.showModal();
}

// ----------------------------- carrying it out -----------------------------
// Something that takes a while and moves or deletes files: shown in place of the
// view it was started from, with its progress, and to be stopped.
let work = null;

async function working(title, f) {
  if (work) { status(t("busy"), true); return null; }
  work = { id: nextId++, title, owner: activeId, files: 0, total: 0 };
  renderAll();
  try {
    return await f(work.id);
  } catch (e) {
    status(errText(e), true);
    return null;
  } finally {
    work = null;
    renderAll();
  }
}

function workView() {
  return el("div", { class: "center" }, el("div", { class: "card progress-card" },
    el("h2", { text: work.title }),
    el("div", { class: "big", id: "work-n" }),
    el("div", { class: "meter big", id: "work-m" }, el("span", { class: "used" })),
    el("div", {}, el("button", {
      type: "button", onclick: (e) => { e.target.disabled = true; e.target.textContent = t("cancelling"); invoke("cancel", { job: work?.id ?? 0 }).catch(() => {}); },
    }, t("stop")))));
}

function updateWorkView() {
  const n = $("work-n"), m = $("work-m");
  if (!work || !n || !m) return;
  n.textContent = work.total ? `${num(Math.min(work.files, work.total))} / ${num(work.total)} ${t("files")}` : "…";
  m.classList.toggle("indeterminate", !work.total);
  m.firstChild.style.width = work.total ? `${Math.min(100, (100 * work.files) / work.total)}%` : "";
}

// The words of a button that asks first, for the one that answers.
const plain = (label) => label.replace("…", "");

async function carryOut(j) {
  const how = j.how || "hold", { on: asked, drives } = j.shown;
  if (!asked.files) return;
  const calm = how === "hold";
  const yes = await ask(t(`ask_${how}`)(filesOf(asked.files), human(asked.saves)), [{ text: t(`ask_${how}D`), cls: calm ? "" : "error" }], plain(t(`go_${how}`)), !calm);
  if (!yes) return;
  await working(t(`run_${how}`), async (run) => {
    try {
      const r = await invoke("carry_out", { job: j.id, run, how, sift: siftOf(settings, j.choose), asked: { ...asked, drives } });
      j.shown = r.shown;
      j.outcome = { ...r, text: t(`done_${how}`)(filesOf(r.files), human(r.bytes)), held: calm && r.files > 0 };
    } catch (e) {
      throw errText(e) === "changed" ? t("onChanged") : e;
    } finally {
      // Whatever went is out of the scans in memory too.
      j.sifted = null;
      scansChanged((o) => j.found.roots.some((root) => isUnder(root, o.root) || isUnder(o.root, root)));
      loadHeld();
      loadDrives();
    }
  });
}

// Open scans whose files were moved or deleted read their folder again.
function scansChanged(which) {
  for (const o of jobs) {
    if (o.kind !== "scan" || !o.view || !which(o)) continue;
    o.cache.clear();
    o.stale = true;
  }
}

async function savePlan(j) {
  if (!j.shown?.on.files) return status(t("nothingOn"), true);
  try {
    const w = await invoke("save_plan", { job: j.id });
    if (w) status(t("planSaved")(w.file, filesOf(w.files)));
  } catch (e) {
    status(errText(e) === "there" ? t("planThere") : errText(e), true);
  }
}

async function openPlan() {
  try {
    const path = await invoke("pick_plan");
    if (path) enqueue("plan", path);
  } catch (e) {
    status(errText(e), true);
  }
}

// Why a file was left, in the page's language where it is known in it.
function reasonOf(l) {
  const [code, detail] = typeof l.reason === "string" ? [l.reason] : Object.entries(l.reason || {})[0] || [];
  const words = t("why")[code];
  if (!words) return l.why;
  return `${words}${detail ? `: ${detail}` : ""}${l.was ? ` — ${t("wasAt")} ${l.was}` : ""}`;
}

function leftList(left) {
  const box = el("div", { class: "vlist" });
  const frame = el("div", { class: "leftlist", style: { height: `${Math.min(6, left.length) * ROW_H + 2}px` } }, box);
  new ResizeObserver((_, o) => {
    if (!box.clientHeight) return;
    o.disconnect();
    virtualList(box, el("span"), left, ROW_H, (l) => el("div", { class: "drow dfile" }, pathCell(l.path), el("span", { class: "why", text: reasonOf(l) })));
  }).observe(box);
  return frame;
}

// What came of it: how much, what was left and why, and a journal that is damaged.
function outcomeBox(o, close) {
  return el("div", { class: "notice calm outcome" },
    el("div", { class: "viewhead" }, el("b", { text: o.text }),
      o.held ? el("button", { type: "button", class: "small", onclick: showHeld }, `🧺 ${t("heldOpen")}`) : null,
      el("span", { class: "grow" }),
      el("button", { type: "button", class: "del", title: t("close"), "aria-label": t("close"), onclick: close }, "✕")),
    o.cancelled ? el("div", { text: t("stopped") }) : null,
    (o.damaged || []).map((d) => el("div", { class: "bad", text: `⚠ ${t("damaged")(d)}` })),
    o.left.length ? el("div", { class: "bad", text: t("leftSay")(filesOf(o.left.length)) }) : null,
    o.left.length ? leftList(o.left) : null);
}

// ------------------------------- what is held -------------------------------
const HELD = "held"; // its place among the entries on the left
let held = [];
const heldUi = { open: null, files: null, filter: "", outcome: null };

async function loadHeld() {
  try { held = await invoke("held_list"); } catch (e) { held = []; status(errText(e), true); }
  if (heldUi.open && !held.some((h) => h.folder === heldUi.open)) heldUi.open = heldUi.files = null;
  renderHeldButton();
  if (activeId === HELD && !work) renderMain();
}

function renderHeldButton() {
  const files = held.reduce((a, h) => a + h.files, 0), bytes = held.reduce((a, h) => a + h.bytes, 0);
  const bad = held.some((h) => h.damaged || h.unknown?.length);
  $("btn-held").className = `job held${activeId === HELD ? " active" : ""}`;
  $("btn-held").replaceChildren(el("span", { class: "jicon", text: "🧺" }), el("span", { class: "jname", text: t("held") }),
    el("span", { text: bad ? "⚠" : "" }),
    el("span", { class: "jsub", text: files ? `${human(bytes)} · ${filesOf(files)}` : held.length ? t("heldAway") : t("heldNone") }));
}

function showHeld() {
  activeId = HELD;
  renderAll();
  loadHeld();
}

function heldView() {
  const wrap = el("div", { class: "dupview scroll" });
  wrap.append(el("div", { class: "viewhead" }, el("div", { class: "crumbs" }, el("span", { class: "crumb cur", text: `🧺 ${t("held")}` }))),
    el("div", { class: "muted", text: t("heldHint") }));
  if (heldUi.outcome) wrap.append(outcomeBox(heldUi.outcome, () => { heldUi.outcome = null; renderMain(); }));
  if (!held.length) wrap.append(el("div", { class: "card" }, el("div", { class: "ok pad", text: t("heldNone") })));
  for (const h of held) wrap.append(heldCard(h));
  return wrap;
}

function heldCard(h) {
  const d = driveOf(h.folder);
  const open = heldUi.open === h.folder;
  const here = h.state === "here";
  const card = el("div", { class: "card heldcard" },
    el("div", { class: "viewhead" },
      el("b", { class: "heldsize", text: here ? human(h.bytes) : "—" }),
      el("span", { text: here ? filesOf(h.files) : t(`held_${h.state}`) }),
      d ? el("span", { class: "muted", text: `💽 ${d.path}${d.label ? ` ${d.label}` : ""}` }) : null,
      el("span", { class: "muted", text: `${t("heldSince")} ${fmtDate(h.made)}` }),
      el("span", { class: "grow" }),
      here && h.files ? [
        el("button", { type: "button", class: "small", onclick: () => toggleHeld(h) }, `${open ? "▾" : "▸"} ${t("heldFiles")}`),
        el("button", { type: "button", class: "small primary", onclick: () => bringBack(h, null) }, `↩ ${t("backAll")}`),
        el("button", { type: "button", class: "small danger", onclick: () => emptyHeld(h) }, `🗑 ${t("emptyIt")}`),
      ] : null),
    el("div", { class: "path", text: h.folder }),
    h.damaged ? el("div", { class: "notice", text: `⚠ ${t("damaged")(h.folder)}` }) : null,
    h.unknown?.length ? el("div", { class: "notice" }, el("div", { text: t("unknownSay")(filesOf(h.unknown.length)) }), leftList(h.unknown)) : null);
  if (!open || !heldUi.files) return card;
  const box = el("div", { class: "vlist" });
  const frame = el("div", { class: "heldlist", style: { height: `${Math.min(12, heldUi.files.length) * ROW_H + 2}px` } }, box);
  const draw = () => {
    const f = heldUi.filter.toLowerCase();
    const files = f ? heldUi.files.filter((x) => x.path.toLowerCase().includes(f)) : heldUi.files;
    virtualList(box, el("span"), files, ROW_H, (x) => el("div", { class: "drow dfile" }, pathCell(x.path),
      el("span", { class: "num", text: human(x.bytes) }),
      el("button", { type: "button", class: "small", onclick: () => bringBack(h, x) }, `↩ ${t("backOne")}`)));
  };
  new ResizeObserver((_, o) => { if (box.clientHeight) { o.disconnect(); draw(); } }).observe(box);
  card.append(el("input", { type: "text", value: heldUi.filter, placeholder: t("filterFiles"), spellcheck: "false", oninput: (e) => { heldUi.filter = e.target.value; draw(); } }), frame);
  return card;
}

async function toggleHeld(h, stay = false) {
  if (heldUi.open === h.folder && !stay) {
    heldUi.open = heldUi.files = null;
  } else {
    if (!stay) heldUi.filter = "";
    try {
      heldUi.files = await invoke("held_files", { folder: h.folder });
      heldUi.open = h.folder;
    } catch (e) {
      status(errText(e), true);
    }
  }
  if (activeId === HELD && !work) renderMain();
}

async function afterHeld(h) {
  // What is back is shown again where it was found; a scan has to be read anew.
  for (const j of jobs) if (j.kind !== "scan") j.sifted = null;
  await loadHeld();
  if (heldUi.open === h.folder) await toggleHeld(h, true);
  loadDrives();
}

async function bringBack(h, file) {
  await working(t("run_back"), async (run) => {
    const r = await invoke("undo_held", { run, folder: h.folder, file });
    heldUi.outcome = { ...r, text: t("done_back")(filesOf(r.returned)) };
  });
  for (const j of jobs) if (j.kind === "scan" && j.view && (file ? isUnder(file.path, j.root) : driveKey(j.root) === driveKey(h.folder))) j.outdated = true;
  await afterHeld(h);
}

async function emptyHeld(h) {
  if (!(await ask(t("ask_empty")(filesOf(h.files), human(h.bytes)), [{ text: t("ask_emptyD"), cls: "error" }], plain(t("emptyIt")), true))) return;
  await working(t("run_empty"), async (run) => {
    const r = await invoke("empty_held_folder", { run, folder: h.folder });
    heldUi.outcome = { ...r, text: t("done_empty")(filesOf(r.deleted), human(r.bytes)) };
  });
  await afterHeld(h);
}

// ------------------------------ the ignore list ------------------------------
// The section of the settings: seen, added to and taken off.
function ignoreSection() {
  const list = el("div", { class: "ignorelist" });
  const head = el("h2", { text: t("ignoreList") });
  const said = el("span", { class: "fd" });
  const input = el("input", { type: "text", spellcheck: "false", placeholder: t("ignorePlaceholder"), "aria-label": t("ignoreList") });
  const show = (entries) => {
    head.textContent = `${t("ignoreList")} — ${num(entries.length)}`;
    list.replaceChildren(...entries.map((e) => el("div", { class: "drow dfile" },
      el("span", { text: e.pattern ? "✱" : "📁", title: t(e.pattern ? "ignoreIsPattern" : "ignoreIsPath") }),
      e.pattern ? el("span", { class: "dpath", title: e.what }, el("span", { class: "nm", text: e.what })) : pathCell(e.what),
      e.there ? null : el("span", { class: "muted why", text: t("ignoreNotThere") }),
      el("button", { type: "button", class: "del", title: t("ignoreOff"), "aria-label": `${t("ignoreOff")}: ${e.what}`, onclick: () => change("ignore_remove", e.what) }, "✕"))));
    if (!entries.length) list.append(el("div", { class: "muted", text: t("ignoreEmpty") }));
  };
  const failed = (e) => { said.textContent = ignoreErr(e); said.style.color = "var(--danger)"; };
  const change = async (name, what) => {
    said.textContent = "";
    try {
      const done = await invoke(name, { what });
      show(Array.isArray(done) ? done : done.entries);
      if (name === "ignore_add") input.value = "";
      ignoreRound++;
      dupesFollow();
    } catch (e) {
      failed(e);
    }
  };
  const add = () => { if (input.value.trim()) change("ignore_add", input.value); };
  input.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); add(); } });
  invoke("ignore_list").then(show, failed);
  return el("section", { class: "set-sec", id: "set-ignore" }, head, el("div", { class: "desc", text: t("ignoreListD") }), list,
    el("div", { class: "addrow" }, input, el("button", { type: "button", onclick: add }, t("setAdd"))), said);
}
