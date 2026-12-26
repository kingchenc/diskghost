"use strict";

// Drives that are remembered: the list of them on the left, those that are not there
// in grey, and the search by name over all of them. What a search for duplicates over
// all drives found is cleanup.js's to show; what is only likely is listed here.

let remembered = []; // what the backend says of each, the ones that are there first
const EVERYWHERE = "find"; // the search's place among the entries on the left
const ALL_DRIVES = "*"; // stands for a folder where a job goes over all of them

const drivesThere = () => remembered.filter((d) => d.state === "online").length;
const driveTitle = (d) => (d.label ? `${d.label} (${d.at.replace(/\\$/, "")})` : d.at || t("unknownDrive"));
const lastSeen = (d) => (d.state === "two_alike" ? t("twoAlike") : t("lastSeen")(fmtDate(d.last_seen)));
const stateOf = (d) => (d.state === "online" ? t("isThere") : lastSeen(d));
// Of a search over all drives: which of them it could not look at, and what helps.
const unreadNotes = (drives) => drives.filter((d) => d.unreadable).map((d) =>
  `⚠ ${driveTitle(d)}: ${d.unreadable.why}${d.unreadable.damaged ? `. ${t("scanAgain")}` : ""}`);

async function loadRemembered() {
  try { showRemembered(await invoke("drives_remembered")); } catch (e) { status(errText(e), true); }
}

function showRemembered(all) {
  remembered = all;
  renderRemembered();
  if (activeId === EVERYWHERE) finder?.drives();
}

function renderRemembered() {
  $("remembered-sec").hidden = !remembered.length;
  $("remembered").replaceChildren(...remembered.map((d) => {
    const away = !d.unreadable && d.state !== "online";
    const row = el("div", { class: `job memo${away ? " away" : ""}` },
      el("span", { class: "jicon", text: d.unreadable ? "⚠" : away ? "🔌" : "💽" }),
      el("span", { class: "jname", text: driveTitle(d) }),
      el("button", { type: "button", class: "jclose", title: t("forgetDrive"), "aria-label": `${t("forgetDrive")}: ${driveTitle(d)}`, onclick: () => forgetDrive(d) }, "✕"),
      el("span", { class: "jsub", text: d.unreadable ? t(d.unreadable.damaged ? "memoBroken" : "memoNotNow") : away ? lastSeen(d) : `${filesOf(d.files)} · ${t("isThere")}` }));
    tip(row, () => [el("b", { text: driveTitle(d) }),
      ...(d.unreadable ? [el("div", { text: `⚠ ${d.unreadable.damaged ? t("memoDamaged") : d.unreadable.why}` })] : []),
      // Of an unknown one that is all there is to say.
      ...(d.at ? [tipRow(t("state"), stateOf(d)), tipRow(t("colFiles"), num(d.files)), tipRow(t("colSize"), `${human(d.size)} ${d.fs}`)] : []),
      ...d.folders.slice(0, 6).map((f) => tipRow(f.path, `${t("readOn")} ${fmtDate(f.read)}`))]);
    return row;
  }));
  $("btn-find").classList.toggle("active", activeId === EVERYWHERE);
}

async function forgetDrive(d) {
  if (!(await ask(t("askForget")(driveTitle(d)), [{ text: t("askForgetD") }], t("forgetIt"), false))) return;
  try { showRemembered(await invoke("drive_forget", { id: d.id })); } catch (e) { status(errText(e), true); }
}

// The name of the drive a file is on, where that is worth saying: it is not there, or
// the files lie on several.
function driveTag(v) {
  if (!v) return null;
  const known = remembered.find((d) => d.id === v.drive);
  const name = v.label || known?.label || v.at.replace(/\\$/, "");
  return el("span", { class: `dtag${v.away ? " away" : ""}`, title: v.away && known ? stateOf(known) : v.at },
    v.away ? `🔌 ${name} · ${t("notThere")}` : `💽 ${name}`);
}

// ---------------------------- find on all drives ----------------------------
const wantedName = { name: "", only: "", min_mb: 0 };
let finder = null; // the search on screen

function showFinder() {
  activeId = EVERYWHERE;
  renderAll();
  $("find-name")?.focus();
}

function finderView() {
  const wrap = el("div", { class: "dupview" });
  const notes = el("div", { class: "dupnotes" });
  const sum = el("div", { class: "muted", id: "find-sum" });
  const box = el("div", { class: "vlist" });
  let run = null, asked = 0, timer = null;

  // Only the newest question counts; one that is still being answered is stopped.
  async function search() {
    const mine = ++asked;
    if (run !== null) invoke("cancel", { job: run }).catch(() => {});
    run = null;
    const name = wantedName.name.trim();
    if (!name) { sum.textContent = ""; box.replaceChildren(); return; }
    run = nextId++;
    sum.textContent = t("searching");
    try {
      const wanted = { name, only: wantedName.only || null, min_size: wantedName.min_mb * 1024 * 1024, top: 1000 };
      const found = await invoke("find_on_all", { run, wanted });
      if (mine !== asked) return;
      show(found);
    } catch (e) {
      if (mine === asked) { sum.textContent = errText(e); box.replaceChildren(); }
    }
    if (mine === asked) run = null;
  }
  function show(found) {
    const more = found.not_listed ? ` · ${t("firstOnes")(num(found.hits.length))}` : "";
    sum.textContent = `${filesOf(found.files)}, ${human(found.file_bytes)} · ${num(found.dirs)} ${t("folders")}${more}`;
    notes.replaceChildren(...unreadNotes(found.drives).map((text) => el("div", { class: "notice", text })));
    const on = new Map(found.drives.map((d) => [d.id, { drive: d.id, at: d.at, label: d.label, away: d.state !== "online" }]));
    if (!found.hits.length) return box.replaceChildren(el("div", { class: "ok pad", text: t("nothingFound") }));
    virtualList(box, el("span"), found.hits, ROW_H, (h) => el("div", { class: `drow dfile${h.offline ? " away" : ""}` },
      el("span", { text: h.kind === "dir" ? "📁" : "📄" }), pathCell(h.path), driveTag(on.get(h.drive)),
      el("span", { class: "num", text: human(h.size) })));
    box.scrollTop = 0;
  }
  const soon = () => { clearTimeout(timer); timer = setTimeout(search, 250); };
  const drivesLine = el("div", { class: "muted" });
  const drives = () => { drivesLine.textContent = t("findHint")(num(remembered.length), num(remembered.length - drivesThere())); };
  drives();

  const name = el("input", { type: "text", id: "find-name", value: wantedName.name, placeholder: t("findName"), "aria-label": t("findName"), spellcheck: "false", oninput: (e) => { wantedName.name = e.target.value; soon(); } });
  wrap.append(
    el("div", { class: "viewhead" }, el("div", { class: "crumbs" }, el("span", { class: "crumb cur", text: `🔎 ${t("findEverywhere")}` }))),
    drivesLine,
    el("div", { class: "dupbar" }, name,
      selectInput(wantedName.only, [["", t("filesAndFolders")], ["file", t("onlyFiles")], ["dir", t("onlyFolders")]], (v) => { wantedName.only = v; search(); }),
      el("label", { class: "inlabel" }, `${t("from")} `, numberInput(wantedName.min_mb, 0, 1_000_000, (v) => { wantedName.min_mb = v ?? 0; search(); }), " MB")),
    notes, sum,
    el("div", { class: "card duplist" }, box));
  finder = { drives, stop: () => { clearTimeout(timer); asked++; if (run !== null) invoke("cancel", { job: run }).catch(() => {}); } };
  // The list draws what is in view, so it needs its place first.
  requestAnimationFrame(search);
  return wrap;
}

// ------------------------- copies that are not proven -------------------------
// `kind`: "likely", or "same_size" where nothing was compared.
function alikeList(j, body, kind) {
  const all = j.found[kind];
  const rows = [];
  all.listed.forEach((g) => { rows.push({ group: g }); g.files.forEach((f) => rows.push({ file: f })); });
  const text = (j.choose.text || "").toLowerCase();
  const fits = (g) => g.size >= settings.min_mb * 1024 * 1024 && (!text || g.files.some((f) => f.path.toLowerCase().includes(text)));
  const shown = [];
  let on = false;
  for (const r of rows) {
    if (r.group) on = fits(r.group);
    if (on) shown.push(r);
  }
  const box = el("div", { class: "vlist" });
  const head = el("div", { class: "muted pad", text: t(`alike_${kind}`) + (all.groups > all.listed.length ? ` ${t("firstOnes")(num(all.listed.length))}` : "") });
  body.replaceChildren(box);
  if (!shown.length) return box.replaceChildren(head, el("div", { class: "ok pad", text: t(all.groups ? "noneShown" : "noneAlike") }));
  const drive = (n) => { const d = j.found.drives[n]; return d && { drive: d.id, at: d.at, label: d.label, away: d.state !== "online" }; };
  virtualList(box, head, shown, ROW_H, (r) => r.group
    ? el("div", { class: "drow dgroup" }, el("span", { class: "badge", text: `${num(r.group.files.length)}×` }), el("b", { text: human(r.group.size) }),
      el("span", { class: "muted", text: `≈ ${t(`is_${kind}`)}` }))
    : el("div", { class: `drow dfile${r.file.offline ? " away" : ""}` }, pathCell(r.file.path), driveTag(drive(r.file.drive))));
}
