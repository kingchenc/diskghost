"use strict";

// Pure helpers (human, humanDelta, unmeasured, sizeText, countText, fmtMs,
// baseName, fmtDate, crumbs, squarify,
// deltaTint, changesByPath, pct, EXCLUDE_PRESETS, mergeSettings,
// activeExcludes, categorize, bucketLabel, jobsToStart, mapItems, parentPath,
// isUnder) come from lib.js as globals; duplicates, the preview of a clean-up, what
// is held and the ignore list are cleanup.js's.

const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

let settings = mergeSettings(null);
let elevated = false; // running as administrator (the MFT engine needs it)
let drives = [];

// Every scan / duplicate search the user started, oldest first. A job is
// queued until a slot is free (settings.parallel), then running, then done,
// cancelled or error. A finished scan keeps its current view, so the user can
// switch between several scans without losing their place.
const jobs = [];
let activeId = null;
let nextId = 1;

// ---------------------------------- i18n ----------------------------------
const I18N = {
  en: {
    pathLabel: "Folder path", placeholder: "Paste a folder path, drop folders anywhere, or use Browse…",
    browse: "Browse…", scan: "Scan", dupes: "Find duplicates", settings: "Settings", refresh: "Refresh", onGithub: "Diskghost on GitHub",
    drives: "Drives", scanAll: "Scan all drives", scans: "Scans", clearDone: "Clear finished",
    dropHint: "Drop folders anywhere — each one is queued as its own scan.",
    dropHere: "Drop folders to scan them",
    excludesNone: "No excludes", excludesOn: "excludes active",
    free: "free", of: "of", used: "used",
    kindFixed: "Local disk", kindRemovable: "Removable", kindNetwork: "Network drive", kindOther: "Volume",
    noAnswer: "does not answer",
    otherName: "another name of a file counted already (hard link)",
    otherNames: (n) => `${n} further names, counted once`,
    nameOnly: "a further name of a file (hard link), adds nothing here",
    eachName: "One of the two scans is from before version 0.14 and counts a file with several names once for each. Both are compared that way, so the sizes here can be larger than those of the scan.",
    stQueued: "Queued", stRunning: "Scanning", stSearching: "Searching duplicates", stDone: "Done",
    stCancelled: "Cancelled — partial", stError: "Error", stLoading: "Loading",
    queuedPos: "Waiting in queue — position", queuedWhy: "Scans running at the same time:",
    removeFromQueue: "Remove from queue", cancel: "Cancel", close: "Close", retry: "Try again",
    files: "files", file1: "file", bytes: "found", elapsed: "elapsed", rate: "files / s",
    estimated: "of the drive's used space", noEstimate: "Size unknown until the walk ends",
    queueInfo: (r, q, p) => `${r} running · ${q} queued · up to ${p} at once`,
    welcomeTitle: "Where did my disk space go?",
    welcomeText: "Drop one or more folders onto the window, pick a drive below, or use Browse. Every scan gets its own tab on the left — they run side by side or wait in the queue.",
    up: "Up", back: "Back", rescan: "Rescan", dupesHere: "Find duplicates here",
    backHint: "Previous folder (mouse back button, Alt+←)", upHint: "Parent folder (right-click the map, Backspace, Alt+↑)",
    cancelling: "Cancelling…",
    cancelledNotice: "This scan was cancelled — every number covers only the part that was walked.",
    depthNotice: "Max depth: deeper folders were not read. ≥ marks a lower bound, “not measured” a folder that was not read at all — and only a complete scan can be compared.",
    notMeasured: "not measured",
    notEntered: (n, paths) => `Not measured, on a network or only mounted when used (${n}): ${paths}. To measure one, scan it on its own.`,
    kSize: "Size", kSizeOfUsed: "of the used space on", kSizeOfDisk: "of the disk",
    kFiles: "Files", kAvg: "avg", kPerFile: "per file",
    kFolders: "Folders", kDirect: "files directly in this folder",
    kBiggestFolder: "Biggest folder", kBiggestFile: "Biggest file",
    kFree: "Free on this drive", kUsedPct: "used",
    kScan: "Scan", kSkipped: "unreadable, skipped", kNoSkip: "nothing skipped",
    kSince: "Since",
    map: "Map", mapSub: "Area = size. Click to open a folder, right-click to go up, hover for details.",
    filesHere: "files directly in this folder", otherFolders: "smaller folders", filesSmaller: "files & smaller folders",
    shareOfView: "of this folder", folderFiles: "Files",
    types: "What it is made of", typesSub: "by file type, size on disk",
    disk: "Drive", diskThis: "This folder", diskOther: "Everything else", diskFree: "Free",
    tabFolders: "Folders", tabFiles: "Biggest files", tabTypes: "Extensions", tabSizes: "Size ranges", tabChanges: "Changes",
    colName: "Name", colShare: "Share", colSize: "Size", colPct: "%", colFiles: "Files", colDelta: "Change",
    colType: "Type", colExt: "Extension", colCategory: "Category", colCount: "Files",
    filterFiles: "Filter by name or path…", allCategories: "All categories",
    sizesCount: "Number of files per size range", sizesBytes: "Space taken per size range",
    sizesHint: "Many tiny files waste space on block slack and slow down copies; a few huge ones are the quickest wins.",
    since: "Compare with", showChanges: "Show changes", comparing: "Comparing…",
    firstScan: "First scan of this folder — come back after the next scan to see what grew.",
    changes: "Changes since", unchanged: "Nothing changed.", newBadge: "new",
    grew: "Grew", shrank: "Shrank", newFolders: "New folders", removedFolders: "Removed folders",
    newFiles: "New files", removedFiles: "Removed files", changedFiles: "Changed files", biggest: "biggest",
    sinceLast: "Since last scan", firstScanShort: "first scan — compared from the next one on", clickDetails: "click for details",
    newShort: "new", goneShort: "gone", changedShort: "changed",
    oldSnapshotNoFiles: "That snapshot comes from an older version and only knows folders — file changes show up from the next comparison on.",
    snapshots: "Saved snapshots", onDisk: "on disk", thisScan: "this scan", filesAndFolders: "files & folders",
    foldersOnly: "folders only", compare: "Compare", deleteSnapshot: "Delete this snapshot?",
    snapshotsHint: (n) => `Every complete scan is saved automatically (all folders and files, compressed); the newest ${n} per folder are kept — see Settings.`,
    noDupes: "No duplicates found 🎉", noneShown: "Nothing is left to show with these filters.",
    dupHint: "Every group is the same content byte for byte (BLAKE3 over the whole file), whatever the names. Programs and games can have such copies on purpose: look before you clean up. Settings, filters and the ignore list work on this result at once, without a new search.",
    identical: "identical",
    tabGroups: "Groups", tabFolderSets: "Folder pairs", colFolders: "Folders sharing identical files",
    folderFilter: "Only", sameFolder: "copies within this folder", groups: "groups", group1: "group", reclaimable: "reclaimable",
    filter: "Filter", sort: "Sort", from: "from",
    sortWasted: "saving", sortSize: "size", sortCount: "count",
    showing: "showing", dupesIn: "Duplicates in",
    del: "Delete", deleting: "Removing…", removedMsg: "removed", errors: "error(s)",
    confirmTrash: "Move to the Recycle Bin?", confirmDelete: "Delete permanently?",
    confirmDeleteWarn: "This cannot be undone.", ok: "OK",
    // duplicates, the preview of a clean-up, what is held, the ignore list
    cleanUp: "Clean up…", cleanUpIn: "Clean up:", planOf: "Plan of", openPlan: "Open a plan…", savePlan: "Save as a plan…",
    planSaved: (file, f) => `Saved: ${file} (to go: ${f})`,
    planThere: "There is a file of that name already. A plan is only written into a new one: choose another name.",
    onChanged: "What is switched on has changed since, or a drive has come, gone or got another letter. Nothing was done: look at it again.",
    allOn: "Switch all on", allOff: "Switch all off", reclaimableAll: "Reclaimable", shownOf: "Shown", ofGroups: (n) => `of ${n} groups found`,
    switchedOn: "Switched on", nothingOn: "Nothing is switched on.",
    isOn: (f, g, size) => `On: ${f} in ${g}, ${size}`,
    previewHint: "Nothing goes that is not switched on. In every group one file stays; click the circle of another one to let that stay instead. ⋯ or a right-click: whole folders, and the ignore list.",
    groupSwitch: "Switch the copies of this group on or off", fileSwitch: "On: this file goes", keepThis: "Let this file stay",
    stays: "stays", goes: "goes", goesFrees: (n, size) => `to go: ${n}, ${size}`, moreActions: "More: folders, ignore",
    stays_same_file: "the same file under another name (hard link)", stays_keep_in: "in a folder whose files stay",
    stays_other_drive: "on another drive: may be a backup", stays_off: "was left out", freesNothing: "frees nothing: it has another name elsewhere",
    brokenOff: "The search was stopped. What it had found is here, the largest savings first.",
    ignoredSay: (f, like) => `Left out by your ignore list: ${f}, like ${like}.`, ignoreShow: "Show the list",
    excludedSay: (f) => `Left out by your exclusions: ${f}.`, excludedShow: "Show them", firstOnes: (n) => `The first ${n} are shown.`,
    menuFolder: "The folder, with everything below it", menuFile: "This file", folderOn: "Switch on", folderOff: "Switch off",
    folderStays: "Let its files stay", ignoreFolder: "Ignore this folder", ignoreFile: "Ignore this file",
    ignorePattern: "Ignore a pattern", ignorePatternD: "For names wherever they are (*.iso, node_modules), or for whole paths (D:\\Photos\\*.raw).", ignoreIt: "Ignore",
    ignoredNow: (what) => `Ignored from now on: ${what}`,
    how_hold: "Set aside (can be undone)", how_trash: "Recycle Bin", how_delete: "Delete for good", how_hardlink: "Replace by hard links",
    go_hold: "Set aside…", go_trash: "To the Recycle Bin…", go_delete: "Delete…", go_hardlink: "Hard-link…",
    ask_hold: (f, size) => `Set ${f} aside (${size})?`,
    ask_holdD: "They move into a holding folder on their own drive. Nothing is deleted, and no space is free yet: that comes when you empty it. Until then you can bring back every file, or all of them.",
    ask_trash: (f, size) => `Move ${f} to the Recycle Bin (${size})?`, ask_trashD: "The space is freed when the Recycle Bin is emptied.",
    ask_delete: (f, size) => `Delete ${f} for good (${size})?`, ask_deleteD: "This cannot be undone. Each file is read whole and compared with the one that stays before it goes.",
    ask_hardlink: (f, size) => `Replace ${f} by hard links (${size})?`,
    ask_hardlinkD: "This cannot be undone. Every name stays, but all of them are one file then: change it at one place, and it is changed at all of them.",
    run_hold: "Setting files aside", run_trash: "Moving files to the Recycle Bin", run_delete: "Deleting files", run_hardlink: "Making hard links",
    done_hold: (f, size) => `Set aside: ${f}, ${size}.`, done_trash: (f, size) => `In the Recycle Bin: ${f}, ${size}.`,
    done_delete: (f, size) => `Deleted: ${f}, ${size} freed.`, done_hardlink: (f, size) => `Replaced by hard links: ${f}, ${size} freed.`,
    stop: "Stop", stopped: "Stopped: the rest is as it was.", busy: "Something is still under way.",
    leftSay: (f) => `Left as before: ${f}`, wasAt: "it was at",
    damaged: (dir) => `The journal in ${dir} is damaged or lost. Files in there that it does not know are named, and stay.`,
    held: "Set aside", heldNone: "Nothing is set aside.", heldAway: "not there now", heldOpen: "Show what is set aside",
    heldHint: "Files of your clean-ups wait here, each on its own drive. Bring them back, or delete them for good to free their space.",
    heldSince: "since", heldFiles: "Files", backAll: "Bring all back", backOne: "Bring back", emptyIt: "Delete for good…",
    held_drive_away: "its drive is not there", held_gone: "its folder is gone", held_unreadable: "cannot be read, or is somebody else's",
    unknownSay: (f) => `In there and not known to the journal: ${f}. No command moves or deletes them.`,
    run_back: "Bringing files back", done_back: (f) => `Back in the old place: ${f}.`,
    ask_empty: (f, size) => `Delete ${f} for good (${size})?`,
    ask_emptyD: "This cannot be undone. Each file is read whole and deleted only where it is equal to the one that stayed.",
    run_empty: "Deleting for good", done_empty: (f, size) => `Deleted: ${f}, ${size} freed.`,
    outdatedBack: "Files were brought back since this scan: rescan to see them.", heldLeftOut: (size) => `Left out: files of your clean-ups that are set aside, ${size}.`,
    ignoreList: "Ignore list", ignoreListD: "Files, folders and patterns that duplicates and clean-ups leave out. It is your own list, empty at first, and the command line has the same one. Taken off it, a folder is there again at once.",
    ignorePlaceholder: "A folder or file with its path, or a pattern: *.iso, node_modules", ignoreEmpty: "Nothing is ignored.",
    ignoreNotWhole: "Say where it begins: a whole path from the drive or / on, or *\\ in front for anywhere. A name alone (*.iso, node_modules) counts everywhere.",
    ignoreNotThere: "nothing is there now", ignoreOff: "Take off the list", ignoreIsPattern: "Pattern", ignoreIsPath: "File or folder",
    why: {},
    enterPath: "Enter a folder path first.",
    // categories
    cat_video: "Video", cat_image: "Images", cat_audio: "Audio", cat_archive: "Archives",
    cat_diskimage: "Disk images & VMs", cat_document: "Documents", cat_code: "Code & text data",
    cat_program: "Programs & libraries", cat_gamedata: "Game data", cat_database: "Databases", cat_other: "Other",
    noExt: "(no extension)",
    // settings
    setTitle: "Settings", setDone: "Done", setReset: "Reset to defaults",
    setExcl: "Exclusions", setExclDesc: "Templates for well-known build output, caches and system files. Excluded folders are skipped entirely — no time spent walking them. Click a pattern to switch just that one off. Changes apply to new scans, use Rescan for an open one; found duplicates follow at once.",
    setCustom: "Your own patterns", setCustomDesc: "A folder or file name (node_modules), a wildcard (*.iso) or a whole path pattern.",
    setAdd: "Add", setBadGlob: "Not a valid pattern:", setDup: "Already in the list.",
    setScan: "Scanning", setTop: "Items per list", setTopD: "Folders and files listed per view.",
    setDepth: "Max depth", setDepthD: "Empty = unlimited.", setFollow: "Follow symlinks / junctions", setFollowD: "Off avoids loops and double counting. For scans; a duplicate search never follows them.",
    setParallel: "Parallel scans", setParallelD: "Scans running at the same time; more wait in the queue. 1 is best for a single HDD.",
    setDupes: "Duplicates", setMinMb: "Show files from (MB)", setMinMbD: "Works at once on what was found.",
    setCopy: "Which copy stays", setCopyD: "Only a proposal: in the preview you can let any other one stay. The likely original is not in your Downloads folder and not named as a copy of another one, like “a (1).jpg” beside “a.jpg”; of what is left it is the one with the shortest path.",
    copyOriginal: "The likely original", copyShortest: "The shortest path", copyOldest: "The oldest", copyNewest: "The newest",
    setHeld: "Leave out what is set aside", setHeldD: "Scans do not count the files of your clean-ups that wait in a holding folder, and say so.",
    onlyAlike: "Only what is proven to be equal can be cleaned up.",
    remembered: "Remembered drives", isThere: "is there", notThere: "not there", lastSeen: (when) => `last seen ${when}`, readOn: "read", state: "State",
    twoAlike: "two drives with its number are there: taken for neither",
    memoBroken: "damaged: scan it again", memoDamaged: "damaged: what is remembered of it cannot be read. Scan it again, or forget it.", memoNotNow: "cannot be read now", unknownDrive: "Unknown drive",
    forgetDrive: "Forget this drive", askForget: (name) => `Forget ${name}?`, askForgetD: "What is remembered of its files is deleted. The drive itself is not touched; the next scan remembers it again.", forgetIt: "Forget",
    findEverywhere: "Find on all drives", findName: "A part of the name, or a pattern like *.iso", dupesEverywhere: "Duplicates on all drives",
    findHint: (n, away) => `Searches the remembered files of ${n} drives, ${away} of them not there. Known from the last scan of each: newer files are not in it.`,
    searching: "Searching…", nothingFound: "Nothing found.", scanAgain: "Scan it again.", folders: "folders", filesAndFolders: "Files and folders", onlyFiles: "Only files", onlyFolders: "Only folders",
    tabProven: "Proven", tabLikely: "Likely", tabSameSize: "Same size",
    is_likely: "size and both ends are equal", is_same_size: "same size, not compared", noneAlike: "None.",
    alike_likely: "Size and both ends are equal; the rest of a file on a drive that is not there was never read. With the drive there a new search compares it whole.",
    alike_same_size: "Only the size is known to be equal: files on a drive that is not there were never read. With the drive there a new search compares them.",
    everywhereHint: "Every group is the same content byte for byte, over all remembered drives. A file on a drive that is not there stays, and nothing goes because of it.",
    stays_away: "its drive is not there",
    across: "Copies on other drives too", acrossD: "A copy on another drive may be your backup: it stays until you switch this on.",
    acrossSay: "Copies on other drives can go too now. Is one of them your backup? Then leave it off.",
    setRemember: "Remember the files of scanned drives", setRememberD: "So you find files and duplicates also on a drive that is not plugged in. Names, sizes and times, about 20 bytes a file; it stays on this PC.",
    setDelete: "Deleting", setTrash: "Send deleted items to the Recycle Bin", setTrashD: "Off deletes permanently.",
    engineMft: "Ultra — NTFS MFT (administrator)",
    engineMftD: "Reads the drive's file table (MFT) in one go instead of opening every folder, also for the duplicate search. Pays off most on the system drive C:, where Windows slows folder listing down (measured: 5× faster). On a SATA SSD with millions of files the table is larger than the folders and Fast can be quicker. Needs administrator rights and a local NTFS drive, otherwise Fast is used automatically. OneDrive folders are always read through Windows; links are not followed.",
    mftHelperTitle: "One confirmation per session",
    mftHelperText: "Reading the file table needs administrator rights. On the first Ultra scan Windows asks once; a hidden helper then reads the drives. This window itself never runs as administrator, so dragging folders in keeps working.",
    dropBlocked: "Diskghost was started as administrator, and Windows does not let Explorer drop folders into such a window. Paste a path above, use Browse… or click a drive.",
    placeholderAdmin: "Paste a folder path or use Browse…",
    welcomeTextAdmin: "Paste a folder path above, pick a drive below or use Browse. (Started as administrator: Windows blocks dragging folders in — not needed for Ultra, which asks for the rights itself.) Every scan gets its own entry on the left.",
    adminBadge: "Admin", mftFallback: "MFT not used",
    phaseWalk: "Listing files", phaseWalkD: "Finding files of the same size…",
    phaseCompare: "Comparing contents (BLAKE3)", phaseCompareD: "The first search reads everything and takes longer. Later ones read only what is new or changed, and every setting then works on the result at once. Stopped, it keeps what it has found, the largest savings first.",
    setEngine: "Scan engine", engineAuto: "Automatic (default)", engineFast: "Fast — SSD / NVMe", engineGentle: "Gentle — HDD / in the background",
    engineAutoD: "Like Fast. If Diskghost runs as administrator, whole drives and large parts of one are read by the file table, as with Ultra. It never asks for these rights by itself.",
    engineFastD: "Lists many folders at once (2 threads per CPU core), and only a few on a hard disk, whose head would jump around.",
    engineGentleD: "3 threads on every drive. Good for network drives, and keeps the PC responsive while it scans — slower on SSDs.",
    setKeep: "Snapshots kept per folder", setKeepD: "Older ones are deleted automatically. About 8 bytes per file each.",
    setLook: "Window & language", setWin: "Window size at start", setLang: "Language",
    winAuto: "Auto (1440p if it fits, else maximized)", winMax: "Maximized", win1080: "1920 × 1080", win1440: "2560 × 1440", win4k: "3840 × 2160 (4K)",
    langAuto: "System", langEn: "English", langDe: "Deutsch",
    // presets
    pre_vcs: "Version control", pre_node: "JavaScript / Node.js", pre_python: "Python", pre_rust: "Rust / Maven (target)",
    pre_jvm: "Java / Kotlin / Gradle", pre_dotnet: ".NET / C#", pre_vendor: "Go / PHP vendor", pre_cpp: "C / C++ build output",
    pre_dart: "Dart / Flutter", pre_ide: "IDE & editor folders", pre_caches: "Caches", pre_temp: "Temporary files",
    pre_logs: "Log files", pre_winsys: "Windows system files", pre_macos: "macOS system files",
  },
  de: {
    pathLabel: "Ordnerpfad", placeholder: "Ordnerpfad einfügen, Ordner irgendwo hinziehen oder Durchsuchen…",
    browse: "Durchsuchen…", scan: "Scannen", dupes: "Duplikate finden", settings: "Einstellungen", refresh: "Aktualisieren", onGithub: "Diskghost auf GitHub",
    drives: "Laufwerke", scanAll: "Alle Laufwerke scannen", scans: "Scans", clearDone: "Fertige entfernen",
    dropHint: "Ordner irgendwo hinziehen — jeder wird als eigener Scan eingereiht.",
    dropHere: "Ordner ablegen zum Scannen",
    excludesNone: "Keine Ausschlüsse", excludesOn: "Ausschlüsse aktiv",
    free: "frei", of: "von", used: "belegt",
    kindFixed: "Lokale Festplatte", kindRemovable: "Wechseldatenträger", kindNetwork: "Netzlaufwerk", kindOther: "Volume",
    noAnswer: "antwortet nicht",
    otherName: "ein weiterer Name einer schon gezählten Datei (Hardlink)",
    otherNames: (n) => `${n} weitere Namen, einmal gezählt`,
    nameOnly: "ein weiterer Name einer Datei (Hardlink), zählt hier nicht mit",
    eachName: "Einer der beiden Scans stammt aus einer Version vor 0.14 und zählt eine Datei mit mehreren Namen für jeden davon. Beide werden so verglichen, die Größen hier können also über denen des Scans liegen.",
    stQueued: "Wartet", stRunning: "Scannt", stSearching: "Sucht Duplikate", stDone: "Fertig",
    stCancelled: "Abgebrochen — unvollständig", stError: "Fehler", stLoading: "Lädt",
    queuedPos: "Wartet in der Warteschlange — Position", queuedWhy: "Gleichzeitig laufende Scans:",
    removeFromQueue: "Aus Warteschlange entfernen", cancel: "Abbrechen", close: "Schließen", retry: "Erneut versuchen",
    files: "Dateien", file1: "Datei", bytes: "gefunden", elapsed: "vergangen", rate: "Dateien / s",
    estimated: "des belegten Platzes auf dem Laufwerk", noEstimate: "Größe erst nach dem Scan bekannt",
    queueInfo: (r, q, p) => `${r} laufen · ${q} warten · bis zu ${p} gleichzeitig`,
    welcomeTitle: "Wo ist mein Speicherplatz hin?",
    welcomeText: "Zieh einen oder mehrere Ordner aufs Fenster, wähle unten ein Laufwerk oder nutze Durchsuchen. Jeder Scan bekommt links einen eigenen Eintrag — sie laufen parallel oder warten in der Warteschlange.",
    up: "Hoch", back: "Zurück", rescan: "Neu scannen", dupesHere: "Duplikate hier finden",
    backHint: "Vorheriger Ordner (Maus-Zurück-Taste, Alt+←)", upHint: "Übergeordneter Ordner (Rechtsklick auf die Karte, Rücktaste, Alt+↑)",
    cancelling: "Breche ab…",
    cancelledNotice: "Dieser Scan wurde abgebrochen — alle Zahlen decken nur den gescannten Teil ab.",
    depthNotice: "Max. Tiefe: Tiefere Ordner wurden nicht gelesen. ≥ markiert eine Untergrenze, „nicht gemessen“ einen Ordner, der gar nicht gelesen wurde — und vergleichen lässt sich nur ein vollständiger Scan.",
    notMeasured: "nicht gemessen",
    notEntered: (n, paths) => `Nicht gemessen, im Netz oder erst bei Benutzung eingehängt (${n}): ${paths}. Zum Messen einzeln scannen.`,
    kSize: "Größe", kSizeOfUsed: "des belegten Platzes auf", kSizeOfDisk: "der Platte",
    kFiles: "Dateien", kAvg: "Ø", kPerFile: "pro Datei",
    kFolders: "Ordner", kDirect: "Dateien direkt in diesem Ordner",
    kBiggestFolder: "Größter Ordner", kBiggestFile: "Größte Datei",
    kFree: "Frei auf diesem Laufwerk", kUsedPct: "belegt",
    kScan: "Scan", kSkipped: "nicht lesbar, übersprungen", kNoSkip: "nichts übersprungen",
    kSince: "Seit",
    map: "Karte", mapSub: "Fläche = Größe. Klick öffnet einen Ordner, Rechtsklick geht hoch, drüberfahren zeigt Details.",
    filesHere: "Dateien direkt in diesem Ordner", otherFolders: "kleinere Ordner", filesSmaller: "Dateien & kleinere Ordner",
    shareOfView: "dieses Ordners", folderFiles: "Dateien",
    types: "Woraus es besteht", typesSub: "nach Dateityp, Größe auf der Platte",
    disk: "Laufwerk", diskThis: "Dieser Ordner", diskOther: "Alles andere", diskFree: "Frei",
    tabFolders: "Ordner", tabFiles: "Größte Dateien", tabTypes: "Endungen", tabSizes: "Größenbereiche", tabChanges: "Änderungen",
    colName: "Name", colShare: "Anteil", colSize: "Größe", colPct: "%", colFiles: "Dateien", colDelta: "Änderung",
    colType: "Typ", colExt: "Endung", colCategory: "Kategorie", colCount: "Dateien",
    filterFiles: "Nach Name oder Pfad filtern…", allCategories: "Alle Kategorien",
    sizesCount: "Anzahl Dateien pro Größenbereich", sizesBytes: "Belegter Platz pro Größenbereich",
    sizesHint: "Viele winzige Dateien verschwenden Platz durch Block-Verschnitt und bremsen Kopien; wenige riesige sind der schnellste Gewinn.",
    since: "Vergleichen mit", showChanges: "Änderungen zeigen", comparing: "Vergleiche…",
    firstScan: "Erster Scan dieses Ordners — nach dem nächsten Scan siehst du hier, was gewachsen ist.",
    changes: "Änderungen seit", unchanged: "Nichts geändert.", newBadge: "neu",
    grew: "Gewachsen", shrank: "Geschrumpft", newFolders: "Neue Ordner", removedFolders: "Entfernte Ordner",
    newFiles: "Neue Dateien", removedFiles: "Entfernte Dateien", changedFiles: "Geänderte Dateien", biggest: "die größten",
    sinceLast: "Seit letztem Scan", firstScanShort: "erster Scan — Vergleich ab dem nächsten", clickDetails: "klicken für Details",
    newShort: "neu", goneShort: "weg", changedShort: "geändert",
    oldSnapshotNoFiles: "Dieser Snapshot stammt aus einer älteren Version und kennt nur Ordner — Dateiänderungen gibt es ab dem nächsten Vergleich.",
    snapshots: "Gespeicherte Snapshots", onDisk: "auf der Platte", thisScan: "dieser Scan", filesAndFolders: "Dateien & Ordner",
    foldersOnly: "nur Ordner", compare: "Vergleichen", deleteSnapshot: "Diesen Snapshot löschen?",
    snapshotsHint: (n) => `Jeder vollständige Scan wird automatisch gespeichert (alle Ordner und Dateien, komprimiert); die neuesten ${n} pro Ordner bleiben — siehe Einstellungen.`,
    noDupes: "Keine Duplikate gefunden 🎉", noneShown: "Mit diesen Filtern bleibt nichts übrig.",
    dupHint: "Jede Gruppe ist Byte für Byte derselbe Inhalt (BLAKE3 über die ganze Datei), egal wie die Dateien heißen. Programme und Spiele haben solche Kopien manchmal absichtlich: erst ansehen, dann aufräumen. Einstellungen, Filter und die Ignorierliste wirken sofort auf dieses Ergebnis, ohne neue Suche.",
    identical: "identisch",
    tabGroups: "Gruppen", tabFolderSets: "Ordner-Paare", colFolders: "Ordner mit identischen Dateien",
    folderFilter: "Nur", sameFolder: "Kopien in diesem Ordner", groups: "Gruppen", group1: "Gruppe", reclaimable: "freigebbar",
    filter: "Filter", sort: "Sortierung", from: "ab",
    sortWasted: "Ersparnis", sortSize: "Größe", sortCount: "Anzahl",
    showing: "zeige", dupesIn: "Duplikate in",
    del: "Löschen", deleting: "Entferne…", removedMsg: "entfernt", errors: "Fehler",
    confirmTrash: "In den Papierkorb verschieben?", confirmDelete: "Endgültig löschen?",
    confirmDeleteWarn: "Das lässt sich nicht rückgängig machen.", ok: "OK",
    cleanUp: "Aufräumen…", cleanUpIn: "Aufräumen:", planOf: "Plan vom", openPlan: "Plan öffnen…", savePlan: "Als Plan speichern…",
    planSaved: (file, f) => `Gespeichert: ${file} (weg sollen: ${f})`,
    planThere: "Eine Datei mit diesem Namen gibt es schon. Ein Plan wird nur in eine neue geschrieben: wähle einen anderen Namen.",
    onChanged: "Was eingeschaltet ist, hat sich inzwischen geändert, oder ein Laufwerk ist dazugekommen, weg oder hat einen anderen Buchstaben. Es wurde nichts getan: sieh es dir noch einmal an.",
    allOn: "Alle einschalten", allOff: "Alle ausschalten", reclaimableAll: "Freigebbar", shownOf: "Angezeigt", ofGroups: (n) => `von ${n} gefundenen Gruppen`,
    switchedOn: "Eingeschaltet", nothingOn: "Nichts ist eingeschaltet.",
    isOn: (f, g, size) => `Eingeschaltet: ${f} in ${g}, ${size}`,
    previewHint: "Es geht nur, was eingeschaltet ist. In jeder Gruppe bleibt eine Datei; ein Klick auf den Kreis einer anderen lässt stattdessen diese bleiben. ⋯ oder Rechtsklick: ganze Ordner und die Ignorierliste.",
    groupSwitch: "Kopien dieser Gruppe ein- oder ausschalten", fileSwitch: "Ein: diese Datei geht weg", keepThis: "Diese Datei behalten",
    stays: "bleibt", goes: "geht weg", goesFrees: (n, size) => `weg: ${n}, ${size}`, moreActions: "Mehr: Ordner, Ignorieren",
    stays_same_file: "dieselbe Datei unter anderem Namen (Hardlink)", stays_keep_in: "in einem Ordner, dessen Dateien bleiben",
    stays_other_drive: "auf einem anderen Laufwerk: vielleicht ein Backup", stays_off: "wurde ausgelassen", freesNothing: "macht nichts frei: hat anderswo noch einen Namen",
    brokenOff: "Die Suche wurde angehalten. Was sie bis dahin gefunden hat, steht hier, die größte Ersparnis zuerst.",
    ignoredSay: (f, like) => `Von deiner Ignorierliste ausgelassen: ${f}, etwa ${like}.`, ignoreShow: "Liste zeigen",
    excludedSay: (f) => `Von deinen Ausschlüssen ausgelassen: ${f}.`, excludedShow: "Zeigen", firstOnes: (n) => `Die ersten ${n} werden gezeigt.`,
    menuFolder: "Der Ordner mit allem darunter", menuFile: "Diese Datei", folderOn: "Einschalten", folderOff: "Ausschalten",
    folderStays: "Seine Dateien behalten", ignoreFolder: "Diesen Ordner ignorieren", ignoreFile: "Diese Datei ignorieren",
    ignorePattern: "Ein Muster ignorieren", ignorePatternD: "Für Namen, wo auch immer sie sind (*.iso, node_modules), oder für ganze Pfade (D:\\Fotos\\*.raw).", ignoreIt: "Ignorieren",
    ignoredNow: (what) => `Wird ab jetzt ignoriert: ${what}`,
    how_hold: "Beiseitelegen (umkehrbar)", how_trash: "Papierkorb", how_delete: "Endgültig löschen", how_hardlink: "Durch Hardlinks ersetzen",
    go_hold: "Beiseitelegen…", go_trash: "In den Papierkorb…", go_delete: "Löschen…", go_hardlink: "Hardlinks setzen…",
    ask_hold: (f, size) => `${f} beiseitelegen (${size})?`,
    ask_holdD: "Sie kommen in einen Ordner auf ihrem eigenen Laufwerk. Nichts wird gelöscht, und noch wird kein Platz frei: das kommt erst beim Leeren. Bis dahin kannst du jede Datei einzeln oder alle zurückholen.",
    ask_trash: (f, size) => `${f} in den Papierkorb verschieben (${size})?`, ask_trashD: "Der Platz wird frei, sobald der Papierkorb geleert wird.",
    ask_delete: (f, size) => `${f} endgültig löschen (${size})?`, ask_deleteD: "Das lässt sich nicht rückgängig machen. Jede Datei wird vorher ganz gelesen und mit der verglichen, die bleibt.",
    ask_hardlink: (f, size) => `${f} durch Hardlinks ersetzen (${size})?`,
    ask_hardlinkD: "Das lässt sich nicht rückgängig machen. Jeder Name bleibt, aber alle sind dann eine Datei: an einer Stelle geändert, ist sie überall geändert.",
    run_hold: "Lege Dateien beiseite", run_trash: "Verschiebe Dateien in den Papierkorb", run_delete: "Lösche Dateien", run_hardlink: "Setze Hardlinks",
    done_hold: (f, size) => `Beiseitegelegt: ${f}, ${size}.`, done_trash: (f, size) => `Im Papierkorb: ${f}, ${size}.`,
    done_delete: (f, size) => `Gelöscht: ${f}, ${size} frei geworden.`, done_hardlink: (f, size) => `Durch Hardlinks ersetzt: ${f}, ${size} frei geworden.`,
    stop: "Anhalten", stopped: "Angehalten: der Rest ist, wie er war.", busy: "Es läuft noch etwas.",
    leftSay: (f) => `Gelassen wie zuvor: ${f}`, wasAt: "sie war unter",
    damaged: (dir) => `Das Protokoll in ${dir} ist beschädigt oder verloren. Dateien darin, die es nicht kennt, werden genannt und bleiben.`,
    held: "Beiseitegelegt", heldNone: "Nichts ist beiseitegelegt.", heldAway: "gerade nicht da", heldOpen: "Beiseitegelegtes zeigen",
    heldHint: "Hier warten die Dateien, die du aufgeräumt hast, jede auf ihrem eigenen Laufwerk. Hol sie zurück, oder lösche sie endgültig, dann wird ihr Platz frei.",
    heldSince: "seit", heldFiles: "Dateien", backAll: "Alle zurückholen", backOne: "Zurückholen", emptyIt: "Endgültig löschen…",
    held_drive_away: "sein Laufwerk ist nicht da", held_gone: "sein Ordner ist weg", held_unreadable: "nicht lesbar, oder gehört jemand anderem",
    unknownSay: (f) => `Dem Protokoll unbekannt: ${f}. Kein Befehl rührt daran.`,
    run_back: "Hole Dateien zurück", done_back: (f) => `Wieder am alten Platz: ${f}.`,
    ask_empty: (f, size) => `${f} endgültig löschen (${size})?`,
    ask_emptyD: "Das lässt sich nicht rückgängig machen. Jede Datei wird ganz gelesen und nur gelöscht, wenn sie der gleicht, die geblieben ist.",
    run_empty: "Lösche endgültig", done_empty: (f, size) => `Gelöscht: ${f}, ${size} frei geworden.`,
    outdatedBack: "Seit diesem Scan wurden Dateien zurückgeholt: neu scannen, um sie zu sehen.", heldLeftOut: (size) => `Ausgelassen: Dateien, die du beim Aufräumen beiseitegelegt hast, ${size}.`,
    ignoreList: "Ignorierliste", ignoreListD: "Dateien, Ordner und Muster, die bei Duplikaten und beim Aufräumen ausgelassen werden. Es ist deine eigene Liste, am Anfang leer, und dieselbe wie auf der Kommandozeile. Nimmst du einen Ordner herunter, ist er sofort wieder da.",
    ignorePlaceholder: "Ein Ordner oder eine Datei mit Pfad, oder ein Muster: *.iso, node_modules", ignoreEmpty: "Nichts wird ignoriert.",
    ignoreNotWhole: "Sag dazu, wo es anfängt: ein ganzer Pfad ab dem Laufwerk oder /, oder *\\ davor für überall. Ein Name allein (*.iso, node_modules) gilt überall.",
    ignoreNotThere: "dort ist gerade nichts", ignoreOff: "Von der Liste nehmen", ignoreIsPattern: "Muster", ignoreIsPath: "Datei oder Ordner",
    why: {
      gone: "ist nicht mehr da", changed: "wurde geändert, seit sie gefunden wurde", not_a_file: "ist keine gewöhnliche Datei",
      behind_a_link: "liegt hinter einem Link", in_the_cloud: "liegt nur in der Cloud",
      kept_gone: "die Datei, die bleiben soll, ist nicht mehr da", kept_changed: "die Datei, die bleiben soll, wurde geändert",
      kept_behind_a_link: "die Datei, die bleiben soll, liegt hinter einem Link", kept_in_the_cloud: "die Datei, die bleiben soll, liegt nur in der Cloud",
      kept_in_use: "die Datei, die bleiben soll, ist in einem anderen Programm offen", kept_system: "die Datei, die bleiben soll",
      kept_drive_away: "das Laufwerk der Datei, die bleiben soll, ist nicht da",
      same_file: "ist dieselbe Datei unter anderem Namen", one_file_two_paths: "ist dieselbe Datei an einem anderen Pfad; wieder an ihren Platz gelegt",
      perhaps_one_file: "ist vielleicht dieselbe Datei, über ein anderes Laufwerk gesehen", different: "gleicht der Datei nicht, die bleiben soll",
      place_taken: "an ihrem Platz liegt etwas anderes", no_safe_move: "dieses Dateisystem kann keine Datei verschieben, ohne etwas zu ersetzen",
      other_drive: "liegt auf einem anderen Laufwerk als die Datei, die bleibt", in_use: "ist in einem anderen Programm offen",
      thrown_away: "sie oder die Datei, die bleibt, liegt in einem Papierkorb oder ist beiseitegelegt", ignored: "steht auf der Ignorierliste",
      no_such_volume: "ihr Laufwerk ist nicht da", two_volumes: "zwei Laufwerke haben dieselbe Nummer: nimm eins davon ab",
      no_holding_folder: "auf ihrem Laufwerk lässt sich kein Ordner zum Beiseitelegen anlegen",
      not_our_holding_folder: "der Ordner zum Beiseitelegen auf ihrem Laufwerk ist ein Link oder gehört jemand anderem",
      no_path: "ist kein Pfad einer Datei", not_in_the_journal: "steht nicht im Protokoll", no_kept_known: "das Protokoll ist beschädigt: es sagt nicht, welche Datei für sie geblieben ist",
      system: "vom System",
    },
    enterPath: "Bitte zuerst einen Ordnerpfad eingeben.",
    cat_video: "Video", cat_image: "Bilder", cat_audio: "Audio", cat_archive: "Archive",
    cat_diskimage: "Disk-Images & VMs", cat_document: "Dokumente", cat_code: "Code & Textdaten",
    cat_program: "Programme & Bibliotheken", cat_gamedata: "Spieldaten", cat_database: "Datenbanken", cat_other: "Sonstiges",
    noExt: "(keine Endung)",
    setTitle: "Einstellungen", setDone: "Fertig", setReset: "Auf Standard zurücksetzen",
    setExcl: "Ausschlüsse", setExclDesc: "Vorlagen für bekannte Build-Ausgaben, Caches und Systemdateien. Ausgeschlossene Ordner werden komplett übersprungen — kein Zeitaufwand. Klick auf ein Muster schaltet nur dieses ab. Gilt für neue Scans, für einen offenen „Neu scannen“; gefundene Duplikate folgen sofort.",
    setCustom: "Eigene Muster", setCustomDesc: "Ein Ordner- oder Dateiname (node_modules), ein Platzhalter (*.iso) oder ein Pfadmuster.",
    setAdd: "Hinzufügen", setBadGlob: "Kein gültiges Muster:", setDup: "Steht schon in der Liste.",
    setScan: "Scannen", setTop: "Einträge pro Liste", setTopD: "Ordner und Dateien pro Ansicht.",
    setDepth: "Max. Tiefe", setDepthD: "Leer = unbegrenzt.", setFollow: "Symlinks / Junctions folgen", setFollowD: "Aus vermeidet Schleifen und Doppelzählung. Für Scans; eine Duplikatsuche folgt ihnen nie.",
    setParallel: "Parallele Scans", setParallelD: "Gleichzeitig laufende Scans; weitere warten. 1 ist am besten für eine einzelne HDD.",
    setDupes: "Duplikate", setMinMb: "Dateien zeigen ab (MB)", setMinMbD: "Wirkt sofort auf das, was gefunden ist.",
    setCopy: "Welche Kopie bleibt", setCopyD: "Nur ein Vorschlag: In der Vorschau lässt du mit einem Klick eine andere bleiben. Das wahrscheinliche Original liegt nicht im Download-Ordner und heißt nicht wie die Kopie einer anderen, etwa „a (1).jpg“ neben „a.jpg“; vom Rest ist es die mit dem kürzesten Pfad.",
    copyOriginal: "Das wahrscheinliche Original", copyShortest: "Der kürzeste Pfad", copyOldest: "Die älteste", copyNewest: "Die neueste",
    setHeld: "Beiseitegelegtes auslassen", setHeldD: "Scans zählen die Dateien nicht mit, die du beim Aufräumen beiseitegelegt hast, und sagen es.",
    onlyAlike: "Aufräumen lässt sich nur, was sicher gleich ist.",
    remembered: "Gemerkte Laufwerke", isThere: "ist da", notThere: "nicht da", lastSeen: (when) => `zuletzt gesehen ${when}`, readOn: "gelesen", state: "Stand",
    twoAlike: "zwei Laufwerke mit seiner Nummer sind da: keines wird dafür gehalten",
    memoBroken: "beschädigt: neu scannen", memoDamaged: "beschädigt: Was darüber gemerkt ist, lässt sich nicht lesen. Neu scannen oder vergessen.", memoNotNow: "gerade nicht lesbar", unknownDrive: "Unbekanntes Laufwerk",
    forgetDrive: "Dieses Laufwerk vergessen", askForget: (name) => `${name} vergessen?`, askForgetD: "Was über seine Dateien gemerkt ist, wird gelöscht. Das Laufwerk selbst bleibt, wie es ist; der nächste Scan merkt es sich wieder.", forgetIt: "Vergessen",
    findEverywhere: "Auf allen Laufwerken suchen", findName: "Ein Teil des Namens, oder ein Muster wie *.iso", dupesEverywhere: "Duplikate auf allen Laufwerken",
    findHint: (n, away) => `Durchsucht die gemerkten Dateien von ${n} Laufwerken, ${away} davon nicht da. Stand ist der letzte Scan von jedem: neuere Dateien fehlen.`,
    searching: "Suche läuft…", nothingFound: "Nichts gefunden.", scanAgain: "Bitte neu scannen.", folders: "Ordner", filesAndFolders: "Dateien und Ordner", onlyFiles: "Nur Dateien", onlyFolders: "Nur Ordner",
    tabProven: "Sicher gleich", tabLikely: "Wahrscheinlich", tabSameSize: "Gleich groß",
    is_likely: "Größe und beide Enden sind gleich", is_same_size: "gleich groß, nicht verglichen", noneAlike: "Keine.",
    alike_likely: "Größe und beide Enden sind gleich; der Rest einer Datei auf einem Laufwerk, das nicht da ist, wurde nie gelesen. Ist das Laufwerk da, vergleicht eine neue Suche alles.",
    alike_same_size: "Bekannt ist nur, dass sie gleich groß sind: Dateien auf einem Laufwerk, das nicht da ist, wurden nie gelesen. Ist das Laufwerk da, vergleicht eine neue Suche sie.",
    everywhereHint: "Jede Gruppe ist Byte für Byte derselbe Inhalt, über alle gemerkten Laufwerke. Eine Datei auf einem Laufwerk, das nicht da ist, bleibt, und ihretwegen geht auch keine andere weg.",
    stays_away: "sein Laufwerk ist nicht da",
    across: "Auch Kopien auf anderen Laufwerken", acrossD: "Eine Kopie auf einem anderen Laufwerk ist vielleicht dein Backup: Sie bleibt, bis du das hier einschaltest.",
    acrossSay: "Jetzt können auch Kopien auf anderen Laufwerken weg. Ist eine davon dein Backup? Dann lass sie aus.",
    setRemember: "Dateien gescannter Laufwerke merken", setRememberD: "So findest du Dateien und Duplikate auch auf einem Laufwerk, das gerade nicht dran ist. Namen, Größen und Zeiten, etwa 20 Byte pro Datei; alles bleibt auf diesem PC.",
    setDelete: "Löschen", setTrash: "Gelöschtes in den Papierkorb", setTrashD: "Aus löscht endgültig.",
    engineMft: "Ultra — NTFS MFT (Administrator)",
    engineMftD: "Liest die Dateitabelle (MFT) des Laufwerks am Stück, statt jeden Ordner zu öffnen, auch für die Duplikatsuche. Bringt am meisten auf dem Systemlaufwerk C:, wo Windows das Auflisten bremst (gemessen: 5× schneller). Auf einer SATA-SSD mit Millionen Dateien ist die Tabelle größer als die Ordner, dort kann „Schnell“ schneller sein. Braucht Administratorrechte und ein lokales NTFS-Laufwerk, sonst wird automatisch „Schnell“ benutzt. OneDrive-Ordner werden immer über Windows gelesen; Links werden nicht verfolgt.",
    mftHelperTitle: "Eine Bestätigung pro Sitzung",
    mftHelperText: "Das Lesen der Dateitabelle braucht Administratorrechte. Beim ersten Ultra-Scan fragt Windows einmal nach; danach liest ein unsichtbarer Helfer die Laufwerke. Dieses Fenster selbst läuft nie als Administrator, Ordner reinziehen funktioniert also weiter.",
    dropBlocked: "Diskghost wurde als Administrator gestartet, und Windows lässt den Explorer keine Ordner in so ein Fenster ziehen. Pfad oben einfügen, Durchsuchen… nutzen oder ein Laufwerk anklicken.",
    placeholderAdmin: "Ordnerpfad einfügen oder Durchsuchen…",
    welcomeTextAdmin: "Ordnerpfad oben einfügen, unten ein Laufwerk wählen oder Durchsuchen nutzen. (Als Administrator gestartet: Windows blockiert das Reinziehen von Ordnern — für Ultra unnötig, das fragt selbst nach den Rechten.) Jeder Scan bekommt links einen eigenen Eintrag.",
    adminBadge: "Admin", mftFallback: "MFT nicht benutzt",
    phaseWalk: "Dateien auflisten", phaseWalkD: "Suche Dateien gleicher Größe…",
    phaseCompare: "Inhalte vergleichen (BLAKE3)", phaseCompareD: "Die erste Suche liest alles und dauert länger. Spätere lesen nur, was neu oder geändert ist, und jede Einstellung wirkt dann sofort auf das Ergebnis. Angehalten behält sie, was sie gefunden hat, die größte Ersparnis zuerst.",
    setEngine: "Scan-Engine", engineAuto: "Automatisch (Standard)", engineFast: "Schnell — SSD / NVMe", engineGentle: "Schonend — HDD / im Hintergrund",
    engineAutoD: "Wie Schnell. Läuft Diskghost als Administrator, werden ganze Laufwerke und große Teile davon über die Dateitabelle gelesen, wie bei Ultra. Nach diesen Rechten fragt es dafür nie von sich aus.",
    engineFastD: "Listet viele Ordner gleichzeitig (2 Threads pro CPU-Kern), auf einer Festplatte nur wenige, weil deren Kopf sonst hin und her springt.",
    engineGentleD: "3 Threads auf jedem Laufwerk. Gut für Netzlaufwerke, und der PC bleibt beim Scannen flüssig — auf SSDs langsamer.",
    setKeep: "Snapshots pro Ordner behalten", setKeepD: "Ältere werden automatisch gelöscht. Etwa 8 Byte pro Datei je Snapshot.",
    setLook: "Fenster & Sprache", setWin: "Fenstergröße beim Start", setLang: "Sprache",
    winAuto: "Auto (1440p wenn es passt, sonst maximiert)", winMax: "Maximiert", win1080: "1920 × 1080", win1440: "2560 × 1440", win4k: "3840 × 2160 (4K)",
    langAuto: "System", langEn: "English", langDe: "Deutsch",
    pre_vcs: "Versionskontrolle", pre_node: "JavaScript / Node.js", pre_python: "Python", pre_rust: "Rust / Maven (target)",
    pre_jvm: "Java / Kotlin / Gradle", pre_dotnet: ".NET / C#", pre_vendor: "Go / PHP vendor", pre_cpp: "C / C++ Build-Ausgabe",
    pre_dart: "Dart / Flutter", pre_ide: "IDE- & Editor-Ordner", pre_caches: "Caches", pre_temp: "Temporäre Dateien",
    pre_logs: "Log-Dateien", pre_winsys: "Windows-Systemdateien", pre_macos: "macOS-Systemdateien",
  },
};
const lang = () => {
  if (settings.language !== "auto") return settings.language;
  return (navigator.language || "en").toLowerCase().startsWith("de") ? "de" : "en";
};
const t = (k) => I18N[lang()][k] ?? I18N.en[k] ?? k;
const num = (n) => Number(n || 0).toLocaleString(lang() === "de" ? "de-DE" : "en-US");
const filesOf = (n) => `${num(n)} ${t(n === 1 ? "file1" : "files")}`;
const groupsOf = (n) => `${num(n)} ${t(n === 1 ? "group1" : "groups")}`;

// Started as administrator: Explorer cannot drop into this window, so the
// UI stops inviting it and points at what works instead.
function adaptToElevation() {
  if (!elevated) return;
  document.querySelector(".side-sec .hint").textContent = t("dropBlocked");
  $("path").placeholder = t("placeholderAdmin");
}

function applyI18n() {
  document.documentElement.lang = lang();
  document.querySelectorAll("[data-i18n]").forEach((e) => (e.textContent = t(e.dataset.i18n)));
  document.querySelectorAll("[data-i18n-ph]").forEach((e) => (e.placeholder = t(e.dataset.i18nPh)));
  document.querySelectorAll("[data-i18n-title]").forEach((e) => (e.title = t(e.dataset.i18nTitle)));
  for (const id of ["btn-settings", "btn-repo"]) $(id).setAttribute("aria-label", $(id).title);
  adaptToElevation();
}

// ---------------------------- safe DOM builder ----------------------------
function el(tag, attrs, ...kids) {
  const n = document.createElement(tag);
  if (attrs) {
    for (const [k, v] of Object.entries(attrs)) {
      if (v == null || v === false) continue;
      if (k === "class") n.className = v;
      else if (k === "text") n.textContent = v;
      else if (k === "style") Object.assign(n.style, v);
      else if (k.startsWith("on") && typeof v === "function") n.addEventListener(k.slice(2), v);
      else n.setAttribute(k, v === true ? "" : v);
    }
  }
  for (const kid of kids.flat()) {
    if (kid == null || kid === false) continue;
    n.append(kid.nodeType ? kid : document.createTextNode(String(kid)));
  }
  return n;
}

function status(msg, isError = false) {
  const s = $("status");
  s.textContent = msg || "";
  s.classList.toggle("error-msg", isError);
}

const errText = (e) => (typeof e === "string" ? e : e?.message ?? JSON.stringify(e));

// ------------------------------- tooltip -------------------------------
// One shared hover card. `content` is built lazily on enter.
function tip(node, content) {
  const box = $("tooltip");
  // Measured once per hover; moving only sets a transform (no layout work).
  let w = 0, h = 0;
  const move = (ev) => {
    const pad = 16;
    let x = ev.clientX + pad, y = ev.clientY + pad;
    if (x + w > innerWidth - 8) x = ev.clientX - w - pad;
    if (y + h > innerHeight - 8) y = ev.clientY - h - pad;
    box.style.transform = `translate(${Math.max(8, x)}px, ${Math.max(8, y)}px)`;
  };
  node.addEventListener("mouseenter", (ev) => {
    box.replaceChildren(...[content()].flat().filter(Boolean));
    box.classList.add("show");
    ({ width: w, height: h } = box.getBoundingClientRect());
    move(ev);
  });
  node.addEventListener("mousemove", move);
  node.addEventListener("mouseleave", () => box.classList.remove("show"));
}
const hideTip = () => $("tooltip").classList.remove("show");
const tipRow = (label, value) => el("div", { class: "tr" }, el("span", { text: label }), el("span", { text: value }));

// ------------------------------- dialogs -------------------------------
function ask(question, detail, okLabel, danger) {
  const dlg = $("confirm-dlg");
  return new Promise((resolve) => {
    const done = (v) => { dlg.close(); resolve(v); };
    dlg.replaceChildren(el("div", { class: "dlg-in" },
      el("div", { class: "dlg-head" }, el("h2", { text: question })),
      el("div", { class: "dlg-body" }, detail.map((d) => el("p", { class: d.cls || "", text: d.text }))),
      el("div", { class: "dlg-foot" },
        el("button", { type: "button", onclick: () => done(false) }, t("cancel")),
        el("button", { type: "button", class: danger ? "danger" : "primary", onclick: () => done(true) }, okLabel))));
    dlg.onclose = () => resolve(false);
    dlg.showModal();
  });
}

// ------------------------------- settings -------------------------------
let saveTimer = null;
function saveSettings() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => invoke("save_settings", { settings }).catch((e) => status(errText(e), true)), 250);
  updateExcludeChip();
  dupesFollow();
}

function walkOpts() {
  return {
    exclude: activeExcludes(settings),
    max_depth: settings.max_depth,
    follow_symlinks: settings.follow_symlinks,
    // "gentle" keeps a spinning disk from seeking itself to death and leaves
    // the machine responsive; "fast" lets the walker pick (2 x CPU threads).
    threads: settings.engine === "gentle" ? 3 : null,
    mft: settings.engine === "mft",
    mft_where_it_pays: settings.engine === "auto",
    hide_held: settings.hide_held,
    remember: settings.remember,
  };
}

function updateExcludeChip() {
  const n = activeExcludes(settings).length;
  const b = $("btn-excludes");
  b.textContent = n ? `⛔ ${n} ${t("excludesOn")}` : `⛔ ${t("excludesNone")}`;
  b.classList.toggle("on", n > 0);
  b.title = activeExcludes(settings).join(", ");
}

function field(label, desc, input) {
  return el("label", { class: "field" }, el("span", { class: "fl", text: label }), input, desc ? el("span", { class: "fd", text: desc }) : null);
}
function checkField(label, desc, checked, onchange) {
  const box = el("input", { type: "checkbox", onchange: (e) => onchange(e.target.checked) });
  box.checked = checked;
  return el("label", { class: "field chk" }, box, el("span", {}, el("span", { class: "fl", text: label }), desc ? el("div", { class: "fd", text: desc }) : null));
}
function numberInput(value, min, max, onchange, placeholder) {
  return el("input", {
    type: "number", min, max, value: value ?? "", placeholder,
    onchange: (e) => {
      const v = parseInt(e.target.value, 10);
      onchange(Number.isFinite(v) ? Math.min(max, Math.max(min, v)) : null);
    },
  });
}
function selectInput(value, options, onchange) {
  const s = el("select", { onchange: (e) => onchange(e.target.value) });
  for (const [v, label] of options) {
    const o = el("option", { value: v, text: label });
    if (v === value) o.selected = true;
    s.append(o);
  }
  return s;
}

// `at`: the section that is asked for, "excludes" or "ignore".
function openSettings(at = "") {
  const dlg = $("settings-dlg");
  renderSettings();
  dlg.showModal();
  if (at) dlg.querySelector(at === "ignore" ? "#set-ignore" : ".set-sec")?.scrollIntoView();
}

function renderSettings() {
  const dlg = $("settings-dlg");
  const scrollTop = dlg.querySelector(".dlg-body")?.scrollTop ?? 0;
  const set = (patch, rerender = false) => {
    Object.assign(settings, patch);
    saveSettings();
    if (rerender) renderSettings();
  };

  // Exclusion templates: the whole template, or single patterns inside it.
  const presets = el("div", { class: "presets" });
  for (const p of EXCLUDE_PRESETS) {
    const on = settings.presets.includes(p.id);
    const box = el("input", {
      type: "checkbox",
      onchange: (e) => set({ presets: e.target.checked ? [...settings.presets, p.id] : settings.presets.filter((x) => x !== p.id) }, true),
    });
    box.checked = on;
    const chips = el("div", { class: "chips" }, p.patterns.map((pat) => {
      const key = `${p.id}:${pat}`;
      const off = settings.preset_off.includes(key);
      return el("button", {
        type: "button", class: `chip${!on || off ? " off" : ""}`, disabled: !on,
        onclick: () => set({ preset_off: off ? settings.preset_off.filter((k) => k !== key) : [...settings.preset_off, key] }, true),
      }, pat);
    }));
    presets.append(el("div", { class: `preset${on ? " on" : ""}` }, el("label", { class: "ph" }, box, t(`pre_${p.id}`)), chips));
  }

  // Custom patterns: toggle, remove, add (validated by the core's glob parser).
  const customChips = el("div", { class: "chips" }, settings.custom.map((c, i) =>
    el("span", { class: `chip${c.on ? "" : " off"}` },
      el("button", {
        type: "button", class: "x", style: { color: "inherit", textDecoration: "inherit", fontFamily: "inherit", fontSize: "12px" },
        onclick: () => { settings.custom[i].on = !c.on; set({}, true); },
      }, c.pattern),
      el("button", { type: "button", class: "x", title: t("del"), onclick: () => { settings.custom.splice(i, 1); set({}, true); } }, "✕"))));
  const addInput = el("input", { type: "text", placeholder: "*.iso, Downloads, node_modules", spellcheck: "false" });
  const addMsg = el("span", { class: "fd" });
  const add = async () => {
    const pats = addInput.value.split(",").map((s) => s.trim()).filter(Boolean);
    if (!pats.length) return;
    const bad = await invoke("check_globs", { patterns: pats }).catch(() => []);
    if (bad.length) { addMsg.textContent = `${t("setBadGlob")} ${bad.join(", ")}`; addMsg.style.color = "var(--danger)"; return; }
    const fresh = pats.filter((p) => !settings.custom.some((c) => c.pattern === p));
    if (!fresh.length) { addMsg.textContent = t("setDup"); return; }
    settings.custom.push(...fresh.map((pattern) => ({ pattern, on: true })));
    set({}, true);
    $("settings-dlg").querySelector(".addrow input")?.focus();
  };
  addInput.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); add(); } });

  const body = el("div", { class: "dlg-body" },
    el("section", { class: "set-sec" },
      el("h2", { text: `${t("setExcl")} — ${activeExcludes(settings).length} ${t("excludesOn")}` }),
      el("div", { class: "desc", text: t("setExclDesc") }),
      presets,
      el("h3", { text: t("setCustom"), style: { marginTop: "6px" } }),
      el("div", { class: "desc", text: t("setCustomDesc") }),
      customChips,
      el("div", { class: "addrow" }, addInput, el("button", { type: "button", onclick: add }, t("setAdd"))),
      addMsg),
    ignoreSection(),
    el("section", { class: "set-sec" },
      el("h2", { text: t("setScan") }),
      el("div", { class: "set-grid" },
        field(t("setTop"), t("setTopD"), numberInput(settings.top, 1, 1000, (v) => set({ top: v ?? 50 }))),
        field(t("setDepth"), t("setDepthD"), numberInput(settings.max_depth, 1, 100, (v) => set({ max_depth: v }), "∞")),
        field(t("setParallel"), t("setParallelD"), numberInput(settings.parallel, 1, 8, (v) => { set({ parallel: v ?? 2 }); pump(); })),
        checkField(t("setFollow"), t("setFollowD"), settings.follow_symlinks, (v) => set({ follow_symlinks: v })),
        checkField(t("setRemember"), t("setRememberD"), settings.remember, (v) => set({ remember: v })),
        checkField(t("setHeld"), t("setHeldD"), settings.hide_held, (v) => set({ hide_held: v }))),
      el("div", { class: "set-grid" },
        field(t("setEngine"), t({ auto: "engineAutoD", fast: "engineFastD", gentle: "engineGentleD", mft: "engineMftD" }[settings.engine]),
          selectInput(settings.engine, [["auto", t("engineAuto")], ["fast", t("engineFast")], ["gentle", t("engineGentle")], ["mft", t("engineMft")]],
            (v) => set({ engine: v }, true))),
        settings.engine === "mft" && !elevated
          ? el("div", { class: "field" },
            el("span", { class: "fl", text: `🛡 ${t("mftHelperTitle")}` }),
            el("span", { class: "fd", text: t("mftHelperText") }))
          : null,
        field(t("setKeep"), t("setKeepD"), numberInput(settings.keep_snapshots, 1, 100, (v) => set({ keep_snapshots: v ?? 10 }))))),
    el("section", { class: "set-sec" },
      el("h2", { text: `${t("setDupes")} & ${t("setDelete")}` }),
      el("div", { class: "set-grid" },
        field(t("setMinMb"), t("setMinMbD"), numberInput(settings.min_mb, 0, 1_000_000, (v) => set({ min_mb: v ?? 0 }))),
        field(t("setCopy"), t("setCopyD"), selectInput(settings.keep_copy,
          [["original", t("copyOriginal")], ["shortest", t("copyShortest")], ["oldest", t("copyOldest")], ["newest", t("copyNewest")]],
          (v) => set({ keep_copy: v }))),
        checkField(t("setTrash"), t("setTrashD"), settings.trash, (v) => set({ trash: v })))),
    el("section", { class: "set-sec" },
      el("h2", { text: t("setLook") }),
      el("div", { class: "set-grid" },
        field(t("setWin"), null, selectInput(settings.window_size,
          [["auto", t("winAuto")], ["maximized", t("winMax")], ["1080p", t("win1080")], ["1440p", t("win1440")], ["4k", t("win4k")]],
          (v) => set({ window_size: v }))),
        field(t("setLang"), null, selectInput(settings.language,
          [["auto", t("langAuto")], ["en", t("langEn")], ["de", t("langDe")]],
          (v) => { set({ language: v }, true); applyI18n(); renderAll(); })))));

  dlg.replaceChildren(el("div", { class: "dlg-in" },
    el("div", { class: "dlg-head" }, el("h2", { text: t("setTitle") }),
      el("button", { type: "button", class: "icon-btn", "aria-label": t("close"), onclick: () => dlg.close() }, "✕")),
    body,
    el("div", { class: "dlg-foot" },
      el("button", { type: "button", onclick: () => { settings = mergeSettings(null); saveSettings(); renderSettings(); applyI18n(); renderAll(); } }, t("setReset")),
      el("button", { type: "button", class: "primary", onclick: () => dlg.close() }, t("setDone")))));
  body.scrollTop = scrollTop;
}

// --------------------------------- drives ---------------------------------
async function loadDrives() {
  try { drives = await invoke("list_drives"); } catch (_) { drives = []; }
  renderDrives();
  if (!active()) renderMain();
}

const kindLabel = (k) => t({ fixed: "kindFixed", removable: "kindRemovable", network: "kindNetwork" }[k] || "kindOther");
const driveIcon = (k) => ({ removable: "🔌", network: "🌐" }[k] || "💽");

function driveButton(d) {
  const used = d.total - d.free;
  const silent = !d.total; // a drive that did not answer
  const name = d.label ? `${d.path.replace(/\\$/, "")} ${d.label}` : d.path;
  const btn = el("button", { type: "button", class: "drive", onclick: () => enqueue("scan", d.path) },
    el("span", { class: "dicon", text: driveIcon(d.kind) }),
    el("span", { class: "dname", text: name }),
    el("span", { class: "dsub", text: silent ? t("noAnswer") : `${human(d.free)} ${t("free")} ${t("of")} ${human(d.total)}` }),
    silent ? null : el("span", { class: "meter" }, el("span", { class: used / d.total > 0.9 ? "hot" : "used", style: { width: `${(100 * used) / d.total}%` } })));
  if (silent) {
    tip(btn, () => [el("b", { text: name }), tipRow(kindLabel(d.kind), t("noAnswer"))]);
    return btn;
  }
  tip(btn, () => [el("b", { text: name }),
    tipRow(kindLabel(d.kind), d.fs || ""),
    tipRow(t("used"), `${human(used)} (${pct(used, d.total)})`),
    tipRow(t("free"), human(d.free)),
    tipRow(t("colSize"), human(d.total))]);
  return btn;
}

function renderDrives() {
  $("drives").replaceChildren(...drives.map(driveButton));
  $("btn-scan-all").disabled = drives.length === 0;
}

// ---------------------------------- jobs ----------------------------------
const active = () => jobs.find((j) => j.id === activeId) || null;
const byId = (id) => jobs.find((j) => j.id === id);

// How a duplicate search reads. What is left out and how small is no part of it:
// that works on the result.
function dupeOpts() {
  const { threads, mft, mft_where_it_pays, remember } = walkOpts();
  return { threads, mft, mft_where_it_pays, remember };
}

function enqueue(kind, path, { select = true } = {}) {
  path = String(path || "").trim();
  if (!path) return status(t("enterPath"), true);
  const opts = kind === "scan" ? walkOpts() : dupeOpts();
  // The same scan again: just show it (Rescan walks it afresh).
  const same = jobs.find((j) => j.kind === kind && j.root === path && j.state !== "error" &&
    JSON.stringify(j.opts) === JSON.stringify(opts));
  if (same) {
    if (select) selectJob(same.id);
    return same;
  }
  const j = {
    id: nextId++, kind, root: path, path, opts, top: settings.top,
    state: "queued", files: 0, bytes: 0, startedAt: 0, elapsedMs: null,
    view: null, found: null, shown: null, choose: { sort: "saves" }, error: null, tab: "folders",
    cache: new Map(), // folder -> view, so going back is instant
    back: [], // folders visited before, for Back
  };
  jobs.push(j);
  if (select) activeId = j.id;
  pump();
  renderAll();
  return j;
}

function pump() {
  for (const j of jobsToStart(jobs, settings.parallel)) runJob(j);
  renderQueueInfo();
}

// The sidebar always; the main area only if `j` is the job on screen — a scan
// finishing in the background never rebuilds the view you are looking at.
function renderFor(j) {
  renderJobs();
  renderQueueInfo();
  if (!j || j.id === activeId) renderMain();
}

async function runJob(j) {
  j.state = "running";
  j.files = 0;
  j.bytes = 0;
  j.cancelRequested = false;
  j.startedAt = performance.now();
  j.scanUnix = Math.floor(Date.now() / 1000);
  j.error = null;
  renderFor(j);
  try {
    if (j.kind === "scan") {
      const view = await invoke("scan_dir", {
        job: j.id, path: j.root, top: j.top, opts: j.opts, keepSnapshots: settings.keep_snapshots,
      });
      j.elapsedMs = performance.now() - j.startedAt;
      j.root = String(view.root);
      j.cache = new Map([[j.root, view]]);
      j.back = [];
      j.view = view;
      j.path = j.root;
      j.diff = null;
      j.history = null;
      j.state = view.cancelled ? "cancelled" : "done";
      // Cancelled or cut off by the depth limit: browsable, not comparable.
      j.partial = view.complete === false;
      const back = j.returnTo;
      j.returnTo = null;
      if (back && back !== j.root) navigate(j, back, { keepTab: true, record: false });
      if (!j.partial) autoCompare(j);
      if (view.mft_fallback) status(`${t("mftFallback")}: ${view.mft_fallback}`, true);
    } else {
      const found = j.kind === "plan"
        ? await invoke("open_plan", { job: j.id, path: j.root })
        : j.kind === "everywhere" ? await invoke("dupes_on_all", { job: j.id, opts: j.opts })
        : await invoke("find_dupes", { job: j.id, path: j.root, opts: j.opts });
      j.elapsedMs = performance.now() - j.startedAt;
      foundIt(j, found);
      await siftDupes(j);
      j.state = found.broken_off ? "cancelled" : "done";
    }
  } catch (e) {
    j.state = "error";
    j.error = errText(e);
  }
  if (byId(j.id)) renderFor(j);
  pump();
  if (j.kind === "scan" && j.state === "done") loadDrives();
  if (j.kind === "everywhere") loadRemembered();
}

async function cancelJob(j) {
  if (j.state === "queued") return closeJob(j);
  if (j.state === "running") {
    j.cancelRequested = true;
    renderFor(j);
    try { await invoke("cancel", { job: j.id }); } catch (_) { /* finished meanwhile */ }
  }
}

function closeJob(j) {
  if (j.state === "running") invoke("cancel", { job: j.id }).catch(() => {});
  const i = jobs.indexOf(j);
  if (i < 0) return;
  jobs.splice(i, 1);
  // Free the tree's memory.
  invoke(j.kind === "scan" ? "forget_tree" : "forget_dupes", { job: j.id }).catch(() => {});
  if (activeId === j.id) activeId = (jobs[i] || jobs[i - 1])?.id ?? null;
  pump();
  renderAll();
}

function selectJob(id) {
  if (activeId === id) return;
  activeId = id;
  const j = active();
  if (j && j.stale && j.kind === "scan" && j.view) {
    j.stale = false;
    navigate(j, j.path, { keepTab: true, record: false, force: true });
  }
  renderAll();
}

function rescan(j) {
  j.opts = j.kind === "scan" ? walkOpts() : dupeOpts();
  j.top = settings.top;
  j.shown = null;
  j.preview = false;
  j.outdated = false;
  j.returnTo = j.kind === "scan" ? j.path : null;
  j.auto = null;
  j.state = "queued";
  pump();
  renderAll();
}

// Open `path` inside job `j` — from the job's view cache (instant) or from
// its tree in memory (a fraction of a second). Never walks the disk.
async function navigate(j, path, { keepTab = false, record = true, force = false } = {}) {
  if (!force && j.view && path === j.path) return;
  if (record && j.path !== path) j.back.push(j.path);
  if (!keepTab && j.tab === "changes") j.tab = "folders";
  const show = (v) => {
    j.view = v;
    j.path = String(v.root);
    j.diff = null;
    j.fileFilter = "";
    j.catFilter = "";
    j.loading = false;
    if (byId(j.id)) renderFor(j);
  };
  const cached = !force && j.cache.get(path);
  if (cached) return show(cached);
  j.loading = true;
  $("main").classList.add("busy");
  try {
    const v = await invoke("view", { job: j.id, path, top: j.top });
    j.cache.set(String(v.root), v);
    show(v);
  } catch (e) {
    j.loading = false;
    if (record) j.back.pop();
    status(errText(e), true);
    if (byId(j.id)) renderFor(j);
  }
}

function goBack(j) {
  if (j?.view && j.back.length) navigate(j, j.back.pop(), { record: false });
}

function goUp(j) {
  const up = j?.view && parentPath(j.path);
  if (up && isUnder(up, j.root)) navigate(j, up);
}

// ------------------------------ rendering ------------------------------
function renderAll() {
  hideTip();
  renderHeldButton();
  renderRemembered();
  renderJobs();
  bringIntoView();
  renderMain();
  renderQueueInfo();
}

// The list is as long as its scans: one that was just begun can be below what is seen.
let broughtId = null;
function bringIntoView() {
  if (activeId === broughtId) return;
  broughtId = activeId;
  jobRows.get(activeId)?.row.scrollIntoView({ block: "nearest" });
}

function renderQueueInfo() {
  const r = jobs.filter((j) => j.state === "running").length;
  const q = jobs.filter((j) => j.state === "queued").length;
  $("queue-info").textContent = r || q ? t("queueInfo")(r, q, settings.parallel) : "";
}

function jobIcon(j) {
  if (j.state === "error") return "⚠";
  if (j.state === "queued") return "⏳";
  if (j.kind === "dupes" || j.kind === "everywhere") return "👯";
  if (j.kind === "plan") return "📋";
  if (j.state === "cancelled") return "⏹";
  return j.state === "running" ? "🔍" : "📁";
}

function jobName(j) {
  if (j.kind === "everywhere") return t("dupesEverywhere");
  return /^[A-Za-z]:\\?$/.test(j.root) || j.root === "/" ? j.root : baseName(j.root);
}

function jobSub(j) {
  if (j.state === "queued") return j.kind === "everywhere" ? t("stQueued") : `${t("stQueued")} · ${j.root}`;
  if (j.state === "running") {
    const what = j.cancelRequested ? t("cancelling") : j.kind !== "scan" ? t("stSearching") : t("stRunning");
    return `${what} · ${num(j.files)} ${t("files")} · ${human(j.bytes)}`;
  }
  if (j.state === "error") return `${t("stError")}: ${j.error}`;
  if (j.kind !== "scan") return dupesSub(j);
  if (j.view) {
    const tag = j.state === "cancelled" ? `${t("stCancelled")} · ` : "";
    return `${tag}${human(j.view.total_size)} · ${num(j.view.total_files)} ${t("files")} · ${fmtMs(j.elapsedMs || 0)}`;
  }
  return "";
}

// Estimated progress of a drive-root scan: bytes found vs the drive's used space.
function estimate(j) {
  const d = drives.find((x) => x.path.toLowerCase() === j.root.toLowerCase() || x.path === `${j.root}\\`);
  if (!d || j.kind !== "scan") return null;
  const used = d.total - d.free;
  return used > 0 ? Math.min(0.99, j.bytes / used) : null;
}

// Sidebar rows are created once per job and then only updated in place:
// progress repaints them several times a second, and replacing the element
// under the pointer between mouse-down and mouse-up swallows the click.
const jobRows = new Map(); // job id -> { row, icon, name, close, sub, meter }

function jobRow(j) {
  let r = jobRows.get(j.id);
  if (r) return r;
  const id = j.id;
  r = {
    icon: el("span", { class: "jicon" }),
    name: el("span", { class: "jname" }),
    close: el("button", {
      type: "button", class: "jclose",
      onclick: (e) => {
        e.stopPropagation();
        const job = byId(id);
        if (job) job.state === "running" ? cancelJob(job) : closeJob(job);
      },
    }),
    sub: el("span", { class: "jsub" }),
    meter: el("span", { class: "meter" }, el("span", { class: "used" })),
  };
  r.row = el("div", {
    role: "button", tabindex: "0",
    onclick: () => selectJob(id),
    onkeydown: (e) => { if (e.key === "Enter") selectJob(id); },
  }, r.icon, r.name, r.close, r.sub, r.meter);
  jobRows.set(id, r);
  return r;
}

// Set a property only when it changes, so unchanged rows cost nothing.
function put(node, key, value) {
  if (node[key] !== value) node[key] = value;
}

function renderJobs() {
  const box = $("jobs");
  for (const id of jobRows.keys()) if (!byId(id)) jobRows.delete(id);
  jobs.forEach((j, i) => {
    const r = jobRow(j);
    const busy = j.state === "running";
    put(r.row, "className", `job ${j.state}${j.id === activeId ? " active" : ""}`);
    put(r.row, "title", j.kind === "everywhere" ? jobName(j) : j.root);
    put(r.icon, "textContent", jobIcon(j));
    put(r.name, "textContent", `${j.kind === "dupes" ? `${t("dupesIn")} ` : ""}${jobName(j)}`);
    put(r.close, "textContent", busy ? "⏹" : "✕");
    put(r.close, "title", busy ? t("cancel") : t("close"));
    put(r.sub, "textContent", jobSub(j));
    const est = busy ? estimate(j) : null;
    put(r.meter.style, "display", busy ? "" : "none");
    put(r.meter, "className", est == null ? "meter indeterminate" : "meter");
    put(r.meter.firstChild.style, "width", est == null ? "" : `${est * 100}%`);
    if (box.children[i] !== r.row) box.insertBefore(r.row, box.children[i] || null);
  });
  while (box.children.length > jobs.length) box.lastChild.remove();
  $("btn-clear-done").disabled = !jobs.some((j) => ["done", "cancelled", "error"].includes(j.state));
}

function renderMain() {
  const main = $("main");
  hideTip();
  if (mapObserver) { mapObserver.disconnect(); mapObserver = null; }
  dupUi = null;
  finder?.stop();
  finder = null;
  if (work && work.owner === activeId) {
    main.replaceChildren(workView());
    return updateWorkView();
  }
  if (activeId === HELD) return main.replaceChildren(heldView());
  if (activeId === EVERYWHERE) return main.replaceChildren(finderView());
  const j = active();
  main.classList.toggle("busy", Boolean(j?.loading));
  if (j?.loading && j.view) return; // keep the current view until the next one is ready
  if (!j) return main.replaceChildren(welcomeView());
  if (j.state === "queued") return main.replaceChildren(queuedView(j));
  if (j.state === "running") return main.replaceChildren(progressView(j));
  if (j.state === "error") return main.replaceChildren(errorView(j));
  if (j.kind !== "scan") return main.replaceChildren(dupesView(j));
  main.replaceChildren(scanView(j));
  // The map needs its laid-out size, so it is drawn once in the DOM.
  const map = main.querySelector(".treemap");
  if (map) {
    drawTreemap(map, j);
    let last = `${map.clientWidth}x${map.clientHeight}`;
    mapObserver = new ResizeObserver(() => {
      const now = `${map.clientWidth}x${map.clientHeight}`;
      if (now !== last) { last = now; drawTreemap(map, j); }
    });
    mapObserver.observe(map);
  }
}
let mapObserver = null;

function welcomeView() {
  return el("div", { class: "center" }, el("div", { class: "welcome" },
    el("div", { class: "hero" },
      el("div", { class: "big", text: "👻" }),
      el("h1", { text: t("welcomeTitle") }),
      el("p", { text: t(elevated ? "welcomeTextAdmin" : "welcomeText") })),
    drives.length ? el("div", { class: "drive-grid" }, drives.map(driveButton)) : null));
}

function queuedView(j) {
  const pos = jobs.filter((x) => x.state === "queued").indexOf(j) + 1;
  return el("div", { class: "center" }, el("div", { class: "card progress-card" },
    el("h2", { text: t("stQueued") }),
    el("div", { class: "path", text: j.root }),
    el("div", { class: "big", text: `${t("queuedPos")} ${pos}` }),
    el("div", { class: "muted", text: `${t("queuedWhy")} ${settings.parallel}` }),
    el("div", {}, el("button", { type: "button", onclick: () => closeJob(j) }, t("removeFromQueue")))));
}

// Title, 0..1 fraction (or null) and detail line of a running job: a scan
// estimates against the drive's used space, a duplicate search reports how much it
// has compared of what it has to.
function progressInfo(j) {
  if (j.kind === "scan") {
    const est = estimate(j);
    return {
      title: `${t("stRunning")}${j.opts?.mft ? " · NTFS MFT" : ""}`,
      frac: est,
      detail: est == null ? t("noEstimate") : `≈ ${pct(est, 1)} ${t("estimated")}`,
    };
  }
  if (!j.phase || !j.totalFiles) return { title: `1/2 · ${t("phaseWalk")}`, frac: null, detail: t("phaseWalkD") };
  return {
    title: `2/2 · ${t("phaseCompare")}`,
    frac: j.totalBytes ? j.bytes / j.totalBytes : j.files / j.totalFiles,
    detail: `${human(j.bytes)} / ${human(j.totalBytes)} · ${num(j.files)} / ${num(j.totalFiles)} ${t("files")}`,
  };
}

function progressView(j) {
  const secs = (performance.now() - j.startedAt) / 1000;
  const p = progressInfo(j);
  return el("div", { class: "center" }, el("div", { class: "card progress-card" },
    el("h2", { id: "pv-title", text: p.title }),
    el("div", { class: "path", text: j.root }),
    el("div", { class: "big", id: "pv-bytes", text: human(j.bytes) }),
    el("div", { class: "meter big" + (p.frac == null ? " indeterminate" : ""), id: "pv-meter" },
      el("span", { class: "used", style: p.frac == null ? {} : { width: `${p.frac * 100}%` } })),
    el("div", { class: "muted", id: "pv-est", text: p.detail }),
    j.kind === "dupes" ? el("div", { class: "notice calm", text: `ⓘ ${t("phaseCompareD")}` }) : null,
    el("div", { class: "progress-grid" },
      kpi(t("kFiles"), num(j.files), null, { id: "pv-files" }),
      kpi(t("elapsed"), fmtMs(secs * 1000), null, { id: "pv-time" }),
      kpi(t("rate"), secs > 0.5 ? num(Math.round(j.files / secs)) : "–", null, { id: "pv-rate" })),
    el("div", {}, el("button", { type: "button", class: "danger", disabled: j.cancelRequested, onclick: () => cancelJob(j) },
      j.cancelRequested ? t("cancelling") : t("cancel")))));
}

// Cheap in-place update of the progress card (no rebuild per event).
function updateProgressView(j) {
  const secs = (performance.now() - j.startedAt) / 1000;
  const set = (id, v) => { const n = $(id); if (n) n.querySelector?.(".v") ? (n.querySelector(".v").textContent = v) : (n.textContent = v); };
  const p = progressInfo(j);
  set("pv-title", p.title);
  set("pv-bytes", human(j.bytes));
  set("pv-files", num(j.files));
  set("pv-time", fmtMs(secs * 1000));
  set("pv-rate", secs > 0.5 ? num(Math.round(j.files / secs)) : "–");
  set("pv-est", p.detail);
  const meter = $("pv-meter");
  if (meter) {
    meter.classList.toggle("indeterminate", p.frac == null);
    meter.firstChild.style.width = p.frac == null ? "" : `${Math.min(1, p.frac) * 100}%`;
  }
}

function errorView(j) {
  return el("div", { class: "center" }, el("div", { class: "card progress-card" },
    el("h2", { text: t("stError") }),
    el("div", { class: "path", text: j.root }),
    el("div", { class: "error", text: `⚠ ${j.error}` }),
    el("div", { style: { display: "flex", gap: "10px" } },
      el("button", { type: "button", class: "primary", onclick: () => rescan(j) }, t("retry")),
      el("button", { type: "button", onclick: () => closeJob(j) }, t("close")))));
}

function kpi(label, value, sub, attrs = {}, cls = "", extra = null) {
  return el("div", { class: `kpi ${cls}`, ...attrs },
    el("div", { class: "l", text: label }),
    el("div", { class: `v${cls.includes("name") ? " name" : ""}`, text: value, title: value }),
    sub ? el("div", { class: "s", text: sub, title: sub }) : null,
    extra);
}

// ------------------------------ scan view ------------------------------
function driveOf(path) {
  return drives
    .filter((d) => isUnder(path, d.path))
    .sort((a, b) => b.path.length - a.path.length)[0] || null;
}

// Folders left out by intent (network drives), named; nothing where there are none.
function notEnteredNote(all) {
  const { count, paths } = notEnteredText(all);
  return count ? el("div", { class: "notice calm", text: `ⓘ ${t("notEntered")(num(count), paths)}` }) : null;
}

function scanView(j) {
  const v = j.view;
  const diffMap = j.diff ? changesByPath(j.diff) : null;
  const view = el("div", { class: "view" });

  // Header: up, breadcrumbs (clickable inside this scan's tree), actions.
  const parent = parentPath(j.path);
  const head = el("div", { class: "viewhead" },
    el("button", { type: "button", class: "small", title: t("backHint"), disabled: !j.back.length, onclick: () => goBack(j) }, `← ${t("back")}`),
    el("button", { type: "button", class: "small", title: t("upHint"), disabled: !parent || !isUnder(parent, j.root), onclick: () => goUp(j) }, `↑ ${t("up")}`),
    crumbBar(j),
    el("span", { class: "grow" }),
    el("button", { type: "button", class: "small", onclick: () => openCompare(j) }, `⇄ ${t("compare")}`),
    el("button", { type: "button", class: "small", onclick: () => enqueue("dupes", j.path) }, `👯 ${t("dupesHere")}`),
    el("button", { type: "button", class: "small", onclick: () => rescan(j) }, `↻ ${t("rescan")}`));
  view.append(el("div", { class: "full", style: { display: "flex", flexDirection: "column", gap: "12px" } },
    head, v.cancelled ? el("div", { class: "notice", text: `⚠ ${t("cancelledNotice")}` })
      : cutByDepth(v) ? el("div", { class: "notice", text: `⚠ ${t("depthNotice")}` }) : null,
    j.outdated ? el("div", { class: "notice calm", text: `↩ ${t("outdatedBack")}` }) : null,
    v.held ? el("div", { class: "notice calm", text: `🧺 ${t("heldLeftOut")(human(v.held.size))}` }) : null,
    notEnteredNote((v.not_entered || []).filter((n) => n.reason !== "held"))));

  view.append(kpiRow(j, v));

  // Map (left) and drive + file types (right).
  view.append(el("div", { class: "card", style: { gridColumn: "1" } },
    el("div", { class: "card-head" }, el("h2", { text: t("map") }), el("span", { class: "sub", text: t("mapSub") })),
    el("div", { class: "treemap", oncontextmenu: (e) => { e.preventDefault(); goUp(j); } })));
  view.append(el("div", { style: { display: "flex", flexDirection: "column", gap: "16px", minHeight: "0", gridColumn: "2" } },
    diskCard(v), typesCard(j, v)));

  view.append(detailsCard(j, v, diffMap));
  return view;
}

function crumbBar(j) {
  const nav = el("nav", { class: "crumbs", "aria-label": "Path" });
  const parts = crumbs(j.path);
  parts.forEach((c, i) => {
    const last = i === parts.length - 1;
    const inTree = isUnder(c.target, j.root);
    nav.append(el("button", {
      type: "button", class: `crumb${last ? " cur" : ""}`, disabled: last || !inTree,
      onclick: () => navigate(j, c.target),
    }, c.label));
    if (!last) nav.append(el("span", { class: "crumb sep", text: "›" }));
  });
  return nav;
}

function kpiRow(j, v) {
  const row = el("div", { class: "kpis full" });
  const d = driveOf(v.root);
  const used = v.disk_total - v.disk_free;
  const atLeast = v.complete === false ? "≥ " : "";
  row.append(kpi(t("kSize"), atLeast + human(v.total_size),
    used > 0 ? `${pct(v.total_size, used)} ${t("kSizeOfUsed")} ${d ? d.path : t("kSizeOfDisk")}` : null));
  row.append(kpi(t("kFiles"), atLeast + num(v.total_files),
    v.total_files ? `${t("kAvg")} ${human(Math.round(v.total_size / v.total_files))} ${t("kPerFile")}${v.other_names ? ` · ${t("otherNames")(num(v.other_names))}` : ""}` : null));
  row.append(kpi(t("kFolders"), atLeast + num(v.total_dirs), `${num(v.root_files_count)} ${t("kDirect")}`));
  const bigDir = v.children[0];
  if (bigDir) {
    row.append(kpi(t("kBiggestFolder"), baseName(bigDir.path), `${sizeText(bigDir, t("notMeasured"))} · ${pct(bigDir.size, v.total_size)} · ${countText(bigDir, num)} ${t("files")}`,
      { role: "button", tabindex: "0", style: { cursor: "pointer" }, onclick: () => navigate(j, bigDir.path) }, "name"));
  }
  const bigFile = v.top_files[0];
  if (bigFile) row.append(kpi(t("kBiggestFile"), baseName(bigFile.path), `${human(bigFile.size)} · ${pct(bigFile.size, v.total_size)}`, { title: bigFile.path }, "name"));
  if (v.disk_total > 0) {
    row.append(kpi(t("kFree"), human(v.disk_free), `${t("of")} ${human(v.disk_total)} · ${pct(used, v.disk_total)} ${t("kUsedPct")}`, {}, "",
      el("span", { class: "meter" }, el("span", { class: used / v.disk_total > 0.9 ? "hot" : "used", style: { width: `${(100 * used) / v.disk_total}%` } }))));
  }
  const secs = (j.elapsedMs || 0) / 1000;
  row.append(kpi(v.engine === "mft" ? `${t("kScan")} · NTFS MFT` : t("kScan"), fmtMs(j.elapsedMs || 0),
    `${secs > 0 ? `${num(Math.round(v.total_files / secs))} ${t("rate")} · ` : ""}${v.skipped ? `${num(v.skipped)} ${t("kSkipped")}` : t("kNoSkip")}`,
    {}, v.skipped ? "" : ""));
  if (j.diff) {
    const tint = deltaTint(j.diff.delta, Math.abs(j.diff.delta));
    row.append(kpi(`${t("kSince")} ${fmtDate(j.diff.old_taken_at)}`, humanDelta(j.diff.delta),
      `${human(j.diff.old_size)} → ${human(j.diff.new_size)}`, {}, tint.cls));
  } else if (j.path === j.root && j.auto) {
    row.append(sinceLastCard(j));
  }
  return row;
}

// "Since last scan": filled in by autoCompare() right after a scan; a click
// opens the full comparison.
function sinceLastCard(j) {
  const open = { role: "button", tabindex: "0", style: { cursor: "pointer" }, onclick: () => openCompare(j) };
  const a = j.auto;
  if (a.state === "loading") return kpi(t("sinceLast"), "…", t("comparing"), open);
  if (a.state === "none") return kpi(t("sinceLast"), "—", t("firstScanShort"), open);
  if (a.state !== "done") return kpi(t("sinceLast"), "?", a.error || "", open);
  const d = a.diff;
  const files = d.files_compared
    ? ` · ${num(d.new_files_count)} ${t("newShort")}, ${num(d.removed_files_count)} ${t("goneShort")}, ${num(d.changed_files_count)} ${t("changedShort")}`
    : "";
  return kpi(`${t("sinceLast")} (${fmtDate(d.old_taken_at)})`, humanDelta(d.delta), `${t("clickDetails")}${files}`, open,
    deltaTint(d.delta, Math.abs(d.delta)).cls);
}

// Compare a finished scan with the newest earlier snapshot of its root.
async function autoCompare(j) {
  j.auto = { state: "loading" };
  renderFor(j);
  try {
    j.history = (await invoke("list_snapshots", { job: j.id })).snapshots || [];
    const older = j.history.filter((s) => s.taken_at < j.scanUnix);
    if (!older.length) {
      j.auto = { state: "none" };
    } else {
      const diff = await invoke("diff_since", { job: j.id, path: j.root, takenAt: older[0].taken_at, top: j.top });
      j.auto = { state: "done", diff };
    }
  } catch (e) {
    j.auto = { state: "error", error: errText(e) };
  }
  if (byId(j.id)) renderFor(j);
}

// The Compare button / card: show the changes tab with a comparison of the
// folder on screen against the newest earlier snapshot.
async function openCompare(j) {
  j.tab = "changes";
  if (j.partial) return renderMain();
  if (j.path === j.root && j.auto?.state === "done") {
    j.diff = j.auto.diff;
    j.sinceAt = j.diff.old_taken_at;
    return renderMain();
  }
  renderMain();
  if (!j.history) {
    try { j.history = (await invoke("list_snapshots", { job: j.id })).snapshots || []; } catch (_) { j.history = []; }
  }
  const older = j.history.filter((s) => s.taken_at < j.scanUnix);
  if (older.length) await showChanges(j, j.sinceAt ?? older[0].taken_at);
  else renderMain();
}

function diskCard(v) {
  if (!(v.disk_total > 0)) return null;
  const used = v.disk_total - v.disk_free;
  const other = Math.max(0, used - v.total_size);
  const d = driveOf(v.root);
  const seg = (cls, size, label) => {
    const s = el("span", { class: cls, style: { width: `${(100 * size) / v.disk_total}%` } });
    tip(s, () => [el("b", { text: label }), tipRow(t("colSize"), human(size)), tipRow(t("colPct"), pct(size, v.disk_total))]);
    return s;
  };
  return el("div", { class: "card" },
    el("div", { class: "card-head" },
      el("h2", { text: t("disk") }),
      el("span", { class: "sub", text: d ? `${d.path}${d.label ? ` · ${d.label}` : ""}${d.fs ? ` · ${d.fs}` : ""}` : human(v.disk_total) })),
    el("div", { class: "meter big" }, seg("used", v.total_size, t("diskThis")), seg("other", other, t("diskOther"))),
    el("div", { class: "legend" },
      el("span", {}, el("i", { class: "k-used" }), `${t("diskThis")} ${human(v.total_size)} (${pct(v.total_size, v.disk_total)})`),
      el("span", {}, el("i", { class: "k-other" }), `${t("diskOther")} ${human(other)}`),
      el("span", {}, el("i", { class: "k-free" }), `${t("diskFree")} ${human(v.disk_free)}`)));
}

const catIcon = { video: "🎬", image: "🖼", audio: "🎵", archive: "🗜", diskimage: "💿", document: "📄", code: "🧩", program: "⚙", gamedata: "🎮", database: "🗄", other: "📦" };

function typesCard(j, v) {
  const cats = categorize(v.stats.extensions);
  const max = cats[0]?.size || 1;
  const list = el("div", { class: "hbars" }, cats.map((c) => {
    const row = el("button", {
      type: "button", class: "hbar",
      onclick: () => { j.tab = "types"; j.catFilter = c.id; renderMain(); },
    },
    el("span", { class: "hl", text: `${catIcon[c.id]} ${t(`cat_${c.id}`)}` }),
    el("span", { class: "htrack" }, el("span", { class: "hfill", style: { display: "block", width: `${(100 * c.size) / max}%` } })),
    el("span", { class: "hv" }, el("b", { text: human(c.size) }), ` · ${pct(c.size, v.total_size)}`));
    tip(row, () => [
      el("b", { text: `${catIcon[c.id]} ${t(`cat_${c.id}`)}` }),
      tipRow(t("colSize"), `${human(c.size)} (${pct(c.size, v.total_size)})`),
      tipRow(t("colFiles"), num(c.count)),
      el("div", { class: "tp", style: { marginTop: "6px" }, text: c.exts.slice(0, 6).map((e) => `${e.ext ? `.${e.ext}` : t("noExt")} ${human(e.size)}`).join(" · ") }),
    ]);
    return row;
  }));
  return el("div", { class: "card", style: { flex: "1" } },
    el("div", { class: "card-head" }, el("h2", { text: t("types") }), el("span", { class: "sub", text: t("typesSub") })),
    list);
}

// Two-level squarified map: each big folder frames its own biggest
// sub-folders; small ones are a single tile. Pseudo tiles ("files directly
// here", "smaller folders") make the areas add up to the folder's total.
function drawTreemap(container, j) {
  const v = j.view;
  container.replaceChildren();
  const W = container.clientWidth, H = container.clientHeight;
  if (!W || !H || !v.total_size) return;
  const diffMap = j.diff ? changesByPath(j.diff) : null;
  const kids = v.children.map((c, i) => ({ ...c, nested: v.nested?.[i] || [] }));
  const items = mapItems(v.total_size, kids, v.root_files_size);
  const rects = squarify(items, 0, 0, W, H);
  const maxL1 = Math.max(1, ...items.filter((i) => i.path).map((i) => i.size));
  const maxL2 = Math.max(1, ...kids.flatMap((k) => k.nested.map((n) => n.size)));
  const GAP = 2, HEAD = 24;

  const place = (node, x, y, w, h) => {
    node.style.left = `${x}px`;
    node.style.top = `${y}px`;
    node.style.width = `${Math.max(0, w)}px`;
    node.style.height = `${Math.max(0, h)}px`;
    container.append(node);
  };
  const label = (name, item, share, w, h, stacked) => {
    if (w < 46 || h < 18) return [];
    const out = [el("span", { class: "tn", text: name })];
    if (stacked ? h > 34 : w > 150) out.push(el("span", { class: "ts", text: `${sizeText(item, t("notMeasured"))}${share ? ` · ${share}` : ""}` }));
    return out;
  };
  const decorate = (node, path) => {
    const c = diffMap?.map.get(String(path));
    if (!c) return;
    const { cls, strength } = c.added ? { cls: "added", strength: 1 } : deltaTint(c.delta, diffMap.maxAbs);
    node.classList.add(cls);
    node.style.setProperty("--tint", String(0.25 + 0.75 * strength));
  };
  const folderTip = (item, parentSize) => () => {
    const out = [el("b", { text: item.path ? baseName(item.path) : item.label }), item.path ? el("div", { class: "tp", text: item.path }) : null,
      tipRow(t("colSize"), sizeText(item, t("notMeasured"))),
      tipRow(`${t("colPct")} ${t("shareOfView")}`, pct(item.size, v.total_size))];
    if (item.path && parentSize && parentSize !== v.total_size) out.push(tipRow(`${t("colPct")} ${baseName(parentPath(item.path) || "")}`, pct(item.size, parentSize)));
    if (item.file_count != null) out.push(tipRow(t("colFiles"), countText(item, num)));
    const c = diffMap?.map.get(String(item.path));
    if (c) out.push(tipRow(t("colDelta"), c.added ? t("newBadge") : humanDelta(c.delta)));
    return out;
  };

  for (const rc of rects) {
    const it = rc.item;
    const x = rc.x + GAP / 2, y = rc.y + GAP / 2, w = rc.w - GAP, h = rc.h - GAP;
    if (!it.path) {
      it.label = it.rest === "files" ? `${num(v.root_files_count)} ${t("filesHere")}` : t("otherFolders");
      const node = el("div", { class: "tile l1 leaf rest" });
      node.append(el("div", { class: "thead" }, label(it.label, it, pct(it.size, v.total_size), w, h, true)));
      tip(node, folderTip(it));
      place(node, x, y, w, h);
      continue;
    }
    const framed = w > 150 && h > 90 && it.nested.length > 0;
    const node = el("button", { type: "button", class: `tile l1${framed ? "" : " leaf"}`, onclick: () => navigate(j, it.path) });
    node.style.setProperty("--s", String(Math.sqrt(it.size / maxL1)));
    node.append(el("div", { class: "thead" }, label(baseName(it.path), it, pct(it.size, v.total_size), w, h, !framed)));
    decorate(node, it.path);
    tip(node, folderTip(it));
    place(node, x, y, w, h);
    if (!framed) continue;

    const inner = mapItems(it.size, it.nested, 0);
    const ix = x + 3, iy = y + HEAD, iw = w - 6, ih = h - HEAD - 3;
    for (const r2 of squarify(inner, ix, iy, iw, ih)) {
      const n2 = r2.item;
      const x2 = r2.x + 1, y2 = r2.y + 1, w2 = r2.w - 2, h2 = r2.h - 2;
      if (!n2.path) {
        n2.label = t("filesSmaller");
        const rest = el("div", { class: "tile l2 rest" }, label(n2.label, n2, null, w2, h2, true));
        tip(rest, folderTip(n2, it.size));
        place(rest, x2, y2, w2, h2);
        continue;
      }
      const t2 = el("button", { type: "button", class: "tile l2", onclick: (e) => { e.stopPropagation(); navigate(j, n2.path); } },
        label(baseName(n2.path), n2, null, w2, h2, true));
      t2.style.setProperty("--s", String(Math.sqrt(n2.size / maxL2)));
      tip(t2, folderTip(n2, it.size));
      place(t2, x2, y2, w2, h2);
    }
  }
}

// Details: folders / files / extensions / size ranges / changes.
function detailsCard(j, v, diffMap) {
  const tabs = [
    ["folders", t("tabFolders"), v.children.length],
    ["files", t("tabFiles"), v.top_files.length],
    ["types", t("tabTypes"), v.stats.extensions.length],
    ["sizes", t("tabSizes"), null],
    ["changes", t("tabChanges"), null],
  ];
  const body = el("div", { class: "tabbody" });
  const tools = el("div", { class: "tabtools" });
  const card = el("div", { class: "card full" },
    el("div", { class: "tabs", role: "tablist" }, tabs.map(([id, label, count]) =>
      el("button", { type: "button", role: "tab", class: `tab${j.tab === id ? " on" : ""}`, onclick: () => { j.tab = id; renderMain(); } },
        label, count != null ? el("span", { class: "count", text: num(count) }) : null))),
    tools, body);
  if (j.tab === "folders") foldersTab(j, v, body, diffMap);
  else if (j.tab === "files") filesTab(j, v, body, tools);
  else if (j.tab === "types") typesTab(j, v, body, tools);
  else if (j.tab === "sizes") sizesTab(v, body);
  else changesTab(j, v, body, tools);
  if (!tools.childNodes.length) tools.remove();
  return card;
}

function shareBar(part, whole) {
  return el("div", { class: "share" }, el("span", { style: { width: `${whole ? (100 * part) / whole : 0}%` } }));
}

function delButton(path) {
  return el("button", { type: "button", class: "del", title: t("del"), onclick: (e) => { e.stopPropagation(); deletePath(path); } }, "🗑");
}

function foldersTab(j, v, body, diffMap) {
  const table = el("table", { class: "table" },
    el("thead", {}, el("tr", {},
      el("th", { text: t("colName") }), el("th", { text: t("colShare") }), el("th", { class: "num", text: t("colSize") }),
      el("th", { class: "num", text: t("colPct") }), el("th", { class: "num", text: t("colFiles") }),
      diffMap ? el("th", { class: "num", text: t("colDelta") }) : null, el("th", {}))));
  const tb = el("tbody");
  for (const d of v.children) {
    const c = diffMap?.map.get(String(d.path));
    let cls = "click", delta = "";
    if (c?.added) { cls += " added"; delta = t("newBadge"); } else if (c) { cls += ` ${deltaTint(c.delta, diffMap.maxAbs).cls}`; delta = humanDelta(c.delta); }
    tb.append(el("tr", { class: cls, onclick: () => navigate(j, d.path) },
      el("td", { class: "namecell" }, el("div", { class: "nm", text: `📁 ${baseName(d.path)}` }), el("div", { class: "pth", text: d.path })),
      el("td", { class: "barcell" }, shareBar(d.size, v.total_size)),
      el("td", { class: "num", text: sizeText(d, t("notMeasured")) }),
      el("td", { class: "num", text: unmeasured(d) ? "—" : pct(d.size, v.total_size) }),
      el("td", { class: "num", text: countText(d, num) }),
      diffMap ? el("td", { class: "num" }, el("span", { class: "delta", text: delta })) : null,
      el("td", { class: "acts" }, delButton(d.path))));
  }
  if (v.root_files_count > 0) {
    tb.append(el("tr", {},
      el("td", { class: "namecell" }, el("div", { class: "nm muted", text: `📄 ${num(v.root_files_count)} ${t("filesHere")}` })),
      el("td", { class: "barcell" }, shareBar(v.root_files_size, v.total_size)),
      el("td", { class: "num", text: human(v.root_files_size) }),
      el("td", { class: "num", text: pct(v.root_files_size, v.total_size) }),
      el("td", { class: "num", text: num(v.root_files_count) }),
      diffMap ? el("td") : null, el("td")));
  }
  const listed = v.children.reduce((a, d) => a + d.size, 0) + v.root_files_size;
  if (v.total_size > listed) {
    tb.append(el("tr", {},
      el("td", { class: "namecell" }, el("div", { class: "nm muted", text: `… ${t("otherFolders")}` })),
      el("td", { class: "barcell" }, shareBar(v.total_size - listed, v.total_size)),
      el("td", { class: "num", text: human(v.total_size - listed) }),
      el("td", { class: "num", text: pct(v.total_size - listed, v.total_size) }),
      el("td"), diffMap ? el("td") : null, el("td")));
  }
  table.append(tb);
  body.append(table);
}

function filesTab(j, v, body, tools) {
  const input = el("input", { type: "text", placeholder: t("filterFiles"), value: j.fileFilter || "", style: { width: "360px" } });
  tools.append(input);
  const box = el("div", { class: "vlist" });
  body.append(box);
  const draw = () => {
    const f = (j.fileFilter || "").toLowerCase();
    const items = f ? v.top_files.filter((x) => String(x.path).toLowerCase().includes(f)) : v.top_files;
    const head = el("div", { class: "vrow vhead" },
      el("span", { text: t("colName") }), el("span", { text: t("colType") }),
      el("span", { class: "num", text: t("colSize") }), el("span", { class: "num", text: t("colPct") }), el("span"));
    virtualList(box, head, items, 44, (x) => {
      const ext = (String(x.path).match(/\.([^.\\/]+)$/) || [])[1] || "";
      return el("div", { class: "vrow" },
        el("div", { style: { minWidth: "0" } },
          el("div", { class: "nm", style: { fontWeight: "600", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }, text: baseName(x.path) }),
          el("div", { class: "pth", style: { fontSize: "12px", color: "var(--muted)", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }, text: `${parentPath(x.path) || ""}${x.counted === false ? ` · ${t("otherName")}` : ""}` })),
        el("span", {}, ext ? el("span", { class: "ext", text: `.${ext.toLowerCase()}` }) : null),
        el("span", { class: "num", text: human(x.size) }),
        el("span", { class: "num", text: x.counted === false ? "—" : pct(x.size, v.total_size) }),
        delButton(x.path));
    });
  };
  input.addEventListener("input", () => { j.fileFilter = input.value; draw(); });
  draw();
}

// Windowed list: only rows in view are built.
function virtualList(container, head, items, rowH, renderRow) {
  const inner = el("div", { class: "vlist-inner" });
  inner.style.height = `${items.length * rowH}px`;
  container.replaceChildren(head, inner);
  const draw = () => {
    const top = Math.max(0, container.scrollTop - head.offsetHeight);
    const vh = container.clientHeight || 400;
    const start = Math.max(0, Math.floor(top / rowH) - 6);
    const end = Math.min(items.length, Math.ceil((top + vh) / rowH) + 6);
    const frag = document.createDocumentFragment();
    for (let k = start; k < end; k++) {
      const row = renderRow(items[k], k);
      Object.assign(row.style, { position: "absolute", top: `${k * rowH}px`, left: "0", right: "0" });
      frag.append(row);
    }
    inner.replaceChildren(frag);
  };
  container.onscroll = draw;
  draw();
}

function typesTab(j, v, body, tools) {
  const cats = categorize(v.stats.extensions);
  tools.append(selectInput(j.catFilter || "", [["", t("allCategories")], ...cats.map((c) => [c.id, `${catIcon[c.id]} ${t(`cat_${c.id}`)}`])],
    (val) => { j.catFilter = val; renderMain(); }));
  const rows = v.stats.extensions.filter((e) => !j.catFilter || categoryOf(e.ext) === j.catFilter);
  const max = rows[0]?.size || 1;
  const shown = rows.slice(0, 500);
  const table = el("table", { class: "table" },
    el("thead", {}, el("tr", {},
      el("th", { text: t("colExt") }), el("th", { text: t("colCategory") }), el("th", { text: t("colShare") }),
      el("th", { class: "num", text: t("colSize") }), el("th", { class: "num", text: t("colPct") }),
      el("th", { class: "num", text: t("colCount") }), el("th", { class: "num", text: `Ø ${t("colSize")}` }))),
    el("tbody", {}, shown.map((e) => el("tr", {},
      el("td", {}, el("span", { class: "ext", text: e.ext ? `.${e.ext}` : t("noExt") })),
      el("td", { text: `${catIcon[categoryOf(e.ext)]} ${t(`cat_${categoryOf(e.ext)}`)}` }),
      el("td", { class: "barcell" }, shareBar(e.size, max)),
      el("td", { class: "num", text: human(e.size) }),
      el("td", { class: "num", text: pct(e.size, v.total_size) }),
      el("td", { class: "num", text: num(e.count) }),
      el("td", { class: "num", text: human(Math.round(e.size / Math.max(1, e.count))) })))));
  body.append(table);
  if (rows.length > shown.length) body.append(el("div", { class: "muted", style: { padding: "8px 10px" }, text: `… ${t("showing")} ${shown.length} / ${num(rows.length)}` }));
}

// Two single-measure column charts side by side (never one chart, two axes).
function sizesTab(v, body) {
  const b = v.stats.size_buckets;
  const chart = (title, values, fmt) => {
    const max = Math.max(1, ...values);
    return el("div", { class: "cols" },
      el("h4", { text: title }),
      el("div", { class: "plot" }, values.map((val, i) => {
        const col = el("div", { class: "col" },
          el("div", { class: "val", text: val ? fmt(val) : "" }),
          el("div", { class: "bar", style: { height: `${(100 * val) / max}%` } }));
        tip(col, () => [el("b", { text: bucketLabel(b, i) }),
          tipRow(t("colFiles"), `${num(b[i].count)} (${pct(b[i].count, v.total_files)})`),
          tipRow(t("colSize"), `${human(b[i].size)} (${pct(b[i].size, v.total_size)})`)]);
        return col;
      })),
      el("div", { class: "axis" }, b.map((_, i) => el("span", { text: bucketLabel(b, i) }))));
  };
  body.append(el("div", { style: { display: "flex", flexDirection: "column", gap: "12px", height: "100%" } },
    el("div", { class: "muted", text: t("sizesHint") }),
    el("div", { class: "cols-wrap", style: { flex: "1" } },
      chart(t("sizesCount"), b.map((x) => x.count), num),
      chart(t("sizesBytes"), b.map((x) => x.size), human))));
}

// ------------------------------ what grew ---------------------------------
// Every complete scan is stored as a snapshot of its root (every folder and
// file, compressed). Compare the folder on screen against an earlier one.
async function changesTab(j, v, body, tools) {
  if (j.partial) return body.append(el("div", { class: "muted", text: t(v.cancelled ? "cancelledNotice" : "depthNotice") }));
  if (!j.history) {
    try {
      j.history = (await invoke("list_snapshots", { job: j.id })).snapshots || [];
    } catch (_) {
      j.history = [];
    }
    if (active() === j && j.tab === "changes") renderMain();
    return;
  }
  // Snapshots older than this scan; the newest one is usually the scan itself.
  const older = j.history.filter((s) => s.taken_at < j.scanUnix);
  if (older.length) {
    const chosen = older.some((s) => s.taken_at === j.sinceAt) ? j.sinceAt : older[0].taken_at;
    const sel = selectInput(String(chosen), older.map((s) => [String(s.taken_at), `${fmtDate(s.taken_at)}${s.files ? "" : ` (${t("foldersOnly")})`}`]),
      (val) => { j.sinceAt = parseInt(val, 10); });
    tools.append(el("label", { class: "inlabel" }, `${t("since")} `, sel),
      el("button", { type: "button", class: "small primary", onclick: () => showChanges(j, parseInt(sel.value, 10)) }, t("showChanges")));
  }
  if (j.diff) renderChanges(j.diff, body, j);
  else if (!older.length) body.append(el("div", { class: "muted", text: t("firstScan") }));
  snapshotList(j, body);
}

async function showChanges(j, takenAt) {
  j.sinceAt = takenAt;
  status(t("comparing"));
  try {
    j.diff = await invoke("diff_since", { job: j.id, path: j.path, takenAt, top: j.top });
    status("");
  } catch (e) {
    status(errText(e), true);
  }
  if (active() === j) renderMain();
}

// The stored snapshots of this scan's root: when, how big on disk, compare
// or delete.
function snapshotList(j, box) {
  if (!j.history.length) return;
  const total = j.history.reduce((a, s) => a + s.bytes, 0);
  box.append(el("h3", { text: `${t("snapshots")} — ${j.history.length} · ${human(total)} ${t("onDisk")}`, style: { margin: "18px 0 6px" } }));
  box.append(el("div", { class: "muted", text: t("snapshotsHint")(settings.keep_snapshots) }));
  box.append(el("table", { class: "table" }, el("tbody", {}, j.history.map((s) => {
    const current = s.taken_at >= j.scanUnix;
    return el("tr", {},
      el("td", { text: fmtDate(s.taken_at) }),
      el("td", { class: "muted", text: current ? t("thisScan") : s.files ? t("filesAndFolders") : t("foldersOnly") }),
      el("td", { class: "num", text: human(s.bytes) }),
      el("td", { class: "acts" },
        current ? null : el("button", { type: "button", class: "small", onclick: () => showChanges(j, s.taken_at) }, t("compare")),
        el("button", {
          type: "button", class: "del", title: t("del"),
          onclick: async () => {
            if (!(await ask(t("deleteSnapshot"), [{ text: fmtDate(s.taken_at) }], t("del"), true))) return;
            try { await invoke("delete_snapshot", { job: j.id, takenAt: s.taken_at }); } catch (e) { status(errText(e), true); }
            j.history = null;
            if (j.diff?.old_taken_at === s.taken_at) j.diff = null;
            if (active() === j) renderMain();
          },
        }, "🗑")));
  }))));
}

function renderChanges(d, box, j) {
  const tint = deltaTint(d.delta, Math.abs(d.delta));
  box.append(el("div", { class: "chead" },
    el("span", { class: `delta-big ${tint.cls}`, text: humanDelta(d.delta) }),
    el("span", { class: "muted", text: `${t("changes")} ${fmtDate(d.old_taken_at)}: ${human(d.old_size)} → ${human(d.new_size)}, ${d.files_delta >= 0 ? "+" : ""}${num(d.files_delta)} ${t("files")}` })));
  const changedDelta = d.changed_files_delta - (d.changed_files_delta_again || 0);
  if (d.files_compared) {
    box.append(el("div", { class: "kpis", style: { margin: "10px 0" } },
      kpi(t("newFiles"), num(d.new_files_count), `+${human(d.new_files_bytes - (d.new_files_bytes_again || 0))}`, {}, d.new_files_count ? "grow" : ""),
      kpi(t("removedFiles"), num(d.removed_files_count), `-${human(d.removed_files_bytes - (d.removed_files_bytes_again || 0))}`, {}, d.removed_files_count ? "shrink" : ""),
      kpi(t("changedFiles"), num(d.changed_files_count), humanDelta(changedDelta), {}, deltaTint(changedDelta, 1).cls)));
  } else {
    box.append(el("div", { class: "muted", text: t("oldSnapshotNoFiles") }));
  }
  if (d.each_name_counted) box.append(el("div", { class: "muted", text: t("eachName") }));
  const unchanged = !d.grown.length && !d.shrunk.length && !d.added.length && !d.removed.length &&
    !d.new_files_count && !d.removed_files_count && !d.changed_files_count;
  if (unchanged) {
    box.append(el("div", { class: "ok", text: t("unchanged") }));
    return;
  }
  const section = (title, items, cols, total) => {
    if (!items.length) return;
    const more = total > items.length ? ` — ${t("biggest")} ${num(items.length)} / ${num(total)}` : "";
    box.append(el("h3", { text: `${title}${more}`, style: { margin: "14px 0 6px" } }));
    box.append(el("table", { class: "table" }, el("tbody", {}, items.map(cols))));
  };
  const nameCells = (x) => el("td", { class: "namecell" }, el("div", { class: "nm", text: baseName(x.path) }), el("div", { class: "pth", text: `${x.path}${x.counted === false ? ` · ${t("nameOnly")}` : ""}` }));
  const deltaRow = (clickable) => (x) => el("tr", { class: clickable ? "click" : "", onclick: clickable ? () => navigate(j, x.path) : null },
    el("td", { class: "num", style: { width: "120px" } }, el("span", { class: `delta ${x.delta > 0 ? "grow" : "shrink"}`, text: humanDelta(x.delta) })),
    nameCells(x),
    el("td", { class: "num", text: `${human(x.old_size)} → ${human(x.new_size)}` }));
  const sizeRow = (clickable) => (x) => el("tr", { class: clickable ? "click" : "", onclick: clickable ? () => navigate(j, x.path) : null },
    el("td", { class: "num", style: { width: "120px" }, text: human(x.size) }),
    nameCells(x),
    el("td"));
  section(t("grew"), d.grown, deltaRow(true));
  section(t("shrank"), d.shrunk, deltaRow(true));
  section(t("newFolders"), d.added, sizeRow(true));
  section(t("removedFolders"), d.removed, sizeRow(false));
  section(t("newFiles"), d.new_files_list, deltaRow(false), d.new_files_count);
  section(t("changedFiles"), d.changed_files_list, deltaRow(false), d.changed_files_count);
  section(t("removedFiles"), d.removed_files_list, deltaRow(false), d.removed_files_count);
}

// -------------------------------- delete ----------------------------------
// Remove a file/folder — to the Recycle Bin by default (settings). Every open
// scan holding the path has it taken out of its tree by the backend, so the
// views just re-read their folder (instant) and show the freed space.
async function deletePath(path) {
  const trash = settings.trash;
  const ok = await ask(trash ? t("confirmTrash") : t("confirmDelete"),
    [{ text: path, cls: "path" }, trash ? null : { text: t("confirmDeleteWarn"), cls: "error" }].filter(Boolean),
    t("del"), !trash);
  if (!ok) return;
  status(t("deleting"));
  const id = nextId++;
  let msg;
  try {
    const t0 = performance.now();
    const r = await invoke("remove_path_cmd", { job: id, path, trash, apply: true });
    msg = `${t("del")}: ${num(r.files)} ${t("files")}, ${human(r.bytes)} ${t("removedMsg")} (${fmtMs(performance.now() - t0)})`;
    if (r.errors?.length) msg += ` — ${r.errors.length} ${t("errors")}`;
    status(msg, Boolean(r.errors?.length));
  } catch (e) {
    return status(errText(e), true);
  }
  for (const j of jobs) {
    if (j.kind !== "scan" || !j.view || !isUnder(path, j.root)) continue;
    // The backend took the path out of the tree; cached views are outdated.
    j.cache.clear();
    j.back = j.back.filter((p) => !isUnder(p, path));
    // Stay in the deleted folder's parent if the view was inside it.
    if (isUnder(j.path, path)) j.path = parentPath(path) || j.root;
    if (j === active()) navigate(j, j.path, { keepTab: true, record: false, force: true });
    else j.stale = true;
  }
  loadDrives();
}

// -------------------------------- wiring --------------------------------
async function browse() {
  try {
    const picked = await invoke("pick_folders");
    picked.forEach((p, i) => enqueue("scan", p, { select: i === 0 }));
  } catch (e) {
    status(errText(e), true);
  }
}

$("pathform").addEventListener("submit", (e) => { e.preventDefault(); enqueue("scan", $("path").value); });
$("btn-dupes").addEventListener("click", () => enqueue("dupes", $("path").value.trim() || active()?.path || ""));
$("btn-browse").addEventListener("click", browse);
$("btn-open-plan").addEventListener("click", openPlan);
$("btn-held").addEventListener("click", showHeld);
$("btn-find").addEventListener("click", showFinder);
$("btn-dupes-all").addEventListener("click", () => enqueue("everywhere", ALL_DRIVES));
$("btn-settings").addEventListener("click", () => openSettings());
$("btn-repo").addEventListener("click", () => invoke("open_repository").catch((e) => status(errText(e), true)));
$("btn-excludes").addEventListener("click", () => openSettings("excludes"));
$("btn-scan-all").addEventListener("click", () => drives.filter((d) => d.total).forEach((d, i) => enqueue("scan", d.path, { select: i === 0 })));
$("btn-drives-refresh").addEventListener("click", () => { loadDrives(); loadRemembered(); });
$("btn-clear-done").addEventListener("click", () => {
  for (const j of jobs.filter((x) => ["done", "cancelled", "error"].includes(x.state) && !x.loading)) closeJob(j);
});
$("settings-dlg").addEventListener("close", () => renderAll());

// Live progress for every running job; repaint at most once per frame.
let paintQueued = false;
try {
  window.__TAURI__?.event?.listen?.("progress", (e) => {
    if (work && e.payload?.job === work.id) {
      work.files = e.payload.files;
      work.total = e.payload.total_files;
      updateWorkView();
      return;
    }
    const j = e.payload && byId(e.payload.job);
    if (!j || j.state !== "running") return;
    j.files = e.payload.files;
    j.phase = e.payload.phase;
    j.totalFiles = e.payload.total_files;
    j.totalBytes = e.payload.total_bytes;
    j.bytes = e.payload.bytes;
    if (paintQueued) return;
    paintQueued = true;
    requestAnimationFrame(() => {
      paintQueued = false;
      renderJobs();
      const a = active();
      if (a && a.state === "running") updateProgressView(a);
    });
  });
} catch (_) { /* events unavailable */ }

// Drag & drop: every dropped folder becomes its own queued scan.
try {
  const wv = window.__TAURI__?.webview?.getCurrentWebview?.();
  if (wv && wv.onDragDropEvent) {
    wv.onDragDropEvent((e) => {
      const p = e.payload || {};
      if (p.type === "enter" || p.type === "over") $("dropzone").classList.add("show");
      else $("dropzone").classList.remove("show");
      if (p.type === "drop" && p.paths?.length) p.paths.forEach((path, i) => enqueue("scan", path, { select: i === 0 }));
    });
  }
} catch (_) { /* drag-drop unavailable */ }

// Back / up without reaching for the toolbar: the mouse's back button,
// Alt+Left, Alt+Up and Backspace (outside text fields).
window.addEventListener("mouseup", (e) => {
  if (e.button === 3) { e.preventDefault(); goBack(active()); }
});
document.addEventListener("keydown", (e) => {
  if (e.target.closest?.("input, textarea, select, dialog")) return;
  const j = active();
  if (!j?.view) return;
  if (e.altKey && e.key === "ArrowLeft") { e.preventDefault(); goBack(j); }
  else if ((e.altKey && e.key === "ArrowUp") || e.key === "Backspace") { e.preventDefault(); goUp(j); }
});

// What was read is kept in the background; the list of drives follows.
try {
  window.__TAURI__?.event?.listen?.("remembered", (e) => {
    if (e.payload) status(e.payload, true);
    loadRemembered();
  });
} catch (_) { /* events unavailable */ }

// A finished scan's snapshot is written in the background; refresh the list.
try {
  window.__TAURI__?.event?.listen?.("snapshot-saved", (e) => {
    const [id, err] = e.payload || [];
    const j = byId(id);
    if (err) status(err, true);
    if (!j) return;
    j.history = null;
    if (j === active() && j.tab === "changes") renderMain();
  });
} catch (_) { /* events unavailable */ }

(async function start() {
  Promise.all([invoke("app_version").catch(() => ""), invoke("is_elevated").catch(() => false)]).then(([v, admin]) => {
    elevated = Boolean(admin);
    $("version").textContent = `${v ? `v${v}` : ""}${elevated ? ` · ${t("adminBadge")}` : ""}`;
    adaptToElevation();
    if (!active()) renderMain();
  });
  try { settings = mergeSettings(await invoke("load_settings")); } catch (_) { /* defaults */ }
  applyI18n();
  updateExcludeChip();
  renderAll();
  loadDrives();
  loadRemembered();
  loadHeld();
})();
