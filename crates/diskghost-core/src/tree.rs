//! The whole directory tree from a single walk, held in memory so a UI can
//! drill into any sub-folder — and back up — without touching the disk again.
//!
//! Nodes live in an arena (`Vec<Node>`). Each keeps only its own name: full
//! paths are rebuilt from the parent chain when a report needs one, and a path
//! is found by descending from the root through children kept sorted by name.
//! That keeps a multi-million-file tree to a fraction of the memory full paths
//! would take. A node's totals (`size`, `file_count`, `dir_count`) always
//! cover its entire subtree; the files sitting directly in a directory are kept
//! on that node so any sub-folder can produce the same [`ScanReport`] a fresh
//! scan of it would - but for files with several names: each file counts once in
//! the whole tree, in the folder of its first name by path, so the folders always
//! add up. Every other name is listed there with the file's size and a mark.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeSet, BinaryHeap, HashMap};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use crate::bounds::{NotEntered, Reason};
#[cfg(windows)]
use crate::memory::Past;
use crate::names::{Names, Place, Shared};
use crate::snapshot::{cmp_key, key_of, reason_of, ENTRY_DIR, ENTRY_FILE};
use crate::walk::{walk, Batch, Engine};
use crate::{
    disk_space, DirSize, ExtStat, FileEntry, FileStats, Options, Progress, ScanReport, SizeBucket,
    SIZE_BUCKET_BOUNDS,
};

/// A file sitting directly in a directory.
pub(crate) struct FileRec {
    pub(crate) name: Box<OsStr>,
    pub(crate) size: u64,
    logical_size: u64,
    /// Index into [`ScanTree::exts`].
    ext: u32,
    /// Whether other names here are the same file, and which of them counts.
    pub(crate) shared: Shared,
}

pub(crate) struct Node {
    /// Own name; the root's full path is [`ScanTree::root`].
    pub(crate) name: Box<OsStr>,
    parent: Option<usize>,
    /// Bytes in this directory and everything below it.
    pub(crate) size: u64,
    /// Files in this directory and everything below it.
    pub(crate) file_count: u64,
    /// Directories below this one (not counting itself).
    dir_count: u64,
    /// Sub-directories, sorted by name once the walk is done.
    pub(crate) children: Vec<usize>,
    /// Files directly in this directory, sorted by name once the walk is done.
    pub(crate) files: Vec<FileRec>,
    /// Whether this directory's own listing was read (it was not cut off by
    /// the depth limit or a cancelled walk).
    pub(crate) listed: bool,
    /// Whether this directory and everything below it was read, so its totals
    /// are exact — set once the walk is done.
    complete: bool,
    /// Why it was not read, where that was intent.
    pub(crate) not_entered: Option<Reason>,
}

/// Byte order of two names — the order children and files are kept in.
pub(crate) fn cmp_name(a: &OsStr, b: &OsStr) -> Ordering {
    a.as_encoded_bytes().cmp(b.as_encoded_bytes())
}

/// An in-memory scan of a directory tree. Build it once with
/// [`ScanTree::build`], then ask for a [`ScanReport`] of the root or of any
/// sub-folder with [`ScanTree::report`] — no further I/O.
pub struct ScanTree {
    root: PathBuf,
    /// Arena; index 0 is always the root.
    pub(crate) nodes: Vec<Node>,
    /// Lower-cased file extensions, indexed by [`FileRec::ext`].
    exts: Vec<Box<str>>,
    skipped: u64,
    /// Links, sockets, devices: seen, and neither counted nor followed. A snapshot
    /// does not say them.
    pub(crate) others: Vec<PathBuf>,
    /// What was left out by intent, by path once the walk is done.
    not_entered: Vec<NotEntered>,
    /// The nodes that hold a name of a file with several, sorted by file.
    names: Vec<(u32, u32)>,
    cancelled: bool,
    engine: Engine,
    /// Why the MFT was asked for but the directory walk ran.
    mft_fallback: Option<String>,
    disk_total: u64,
    disk_free: u64,
}

/// Puts batches from the walk into the tree as they arrive (in any order).
struct Builder {
    tree: ScanTree,
    /// Directories created but not listed yet, by path. A directory's own
    /// batch can arrive before its parent's, so any missing ancestor is
    /// created on the spot and found here later.
    pending: HashMap<PathBuf, usize>,
    /// Followed links to folders nothing came of yet, and where they lie.
    links: HashMap<PathBuf, usize>,
    /// The names of files that may have others.
    names: Names,
    ext_ids: HashMap<Box<str>, u32>,
}

/// An empty tree to be filled.
fn builder(root: &Path) -> Builder {
    Builder {
        tree: ScanTree {
            root: root.to_path_buf(),
            nodes: vec![Node::new(OsStr::new(""), None)],
            exts: Vec::new(),
            skipped: 0,
            others: Vec::new(),
            not_entered: Vec::new(),
            names: Vec::new(),
            cancelled: false,
            engine: Engine::Walk,
            mft_fallback: None,
            disk_total: 0,
            disk_free: 0,
        },
        pending: HashMap::new(),
        links: HashMap::new(),
        names: Names::default(),
        ext_ids: HashMap::new(),
    }
}

impl Builder {
    fn push(&mut self, parent: usize, name: &OsStr) -> usize {
        let id = self.tree.nodes.len();
        self.tree.nodes.push(Node::new(name, Some(parent)));
        self.tree.nodes[parent].children.push(id);
        id
    }

    fn dir_id(&mut self, path: &Path) -> usize {
        if path == self.tree.root {
            return 0;
        }
        if let Some(&id) = self.pending.get(path) {
            return id;
        }
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return 0;
        };
        // A link's folder comes after its parent, whose id it knows.
        let linked = self.links.remove(path);
        let parent = linked.unwrap_or_else(|| self.dir_id(parent));
        let id = self.push(parent, name);
        self.pending.insert(path.to_path_buf(), id);
        id
    }

    fn ext_id(&mut self, name: &OsStr) -> u32 {
        let ext = Path::new(name).extension().unwrap_or_default();
        let ext = ext.to_string_lossy();
        let lower;
        let key: &str = if ext
            .bytes()
            .any(|b| !b.is_ascii_lowercase() && !b.is_ascii_digit())
        {
            lower = ext.to_lowercase();
            &lower
        } else {
            &ext
        };
        if let Some(&id) = self.ext_ids.get(key) {
            return id;
        }
        let id = self.tree.exts.len() as u32;
        self.tree.exts.push(key.into());
        self.ext_ids.insert(key.into(), id);
        id
    }

    fn add(&mut self, batch: Batch) {
        let id = self.dir_id(&batch.dir);
        self.pending.remove(&batch.dir);
        self.tree.skipped += batch.skipped;
        self.tree.others.extend(batch.others);

        // Children already here were created early, by a batch from deeper
        // down that arrived first; don't create them twice.
        let early: HashMap<Box<OsStr>, usize> = self.tree.nodes[id]
            .children
            .iter()
            .map(|&c| (self.tree.nodes[c].name.clone(), c))
            .collect();
        for sub in batch.subdirs {
            let Some(name) = sub.file_name() else {
                continue;
            };
            if early.contains_key(name) {
                continue;
            }
            let cid = self.push(id, name);
            self.pending.insert(sub, cid);
        }
        for n in &batch.not_entered {
            // Nothing will come of it, so it waits for no batch.
            if let Some(cid) = self.pending.remove(&n.path) {
                self.tree.nodes[cid].not_entered = Some(n.reason);
            }
        }
        self.tree.not_entered.extend(batch.not_entered);

        self.links.extend(batch.links.into_iter().map(|l| (l, id)));

        let mut files = Vec::with_capacity(batch.files.len());
        let mut size = 0u64;
        let before = self.tree.nodes[id].files.len();
        for (f, known) in batch.files.into_iter().zip(batch.known) {
            let Some(name) = f.path.file_name() else {
                continue;
            };
            if let Some(known) = known {
                self.names.add(known, id, before + files.len());
            }
            let ext = self.ext_id(name);
            size += f.size;
            files.push(FileRec {
                name: name.into(),
                size: f.size,
                logical_size: f.logical_size,
                ext,
                shared: Shared::default(),
            });
        }
        let node = &mut self.tree.nodes[id];
        node.listed = true;
        node.size += size;
        node.file_count += files.len() as u64;
        node.files.extend(files);
    }

    fn finish(mut self, cancelled: bool) -> ScanTree {
        let tree = &mut self.tree;
        tree.others.extend(self.links.into_keys());
        let mut file = 0;
        self.names.several(|places| {
            tree.count_once(file, places);
            file += 1;
        });
        tree.cancelled = cancelled;
        // A cancelled walk may have stopped inside any listing: nothing in
        // it is exact.
        for node in &mut tree.nodes {
            node.complete = node.listed && !cancelled;
        }
        // Roll the totals up. A child is always created after its parent, so
        // walking the arena backwards visits every node before its parent.
        for id in (1..tree.nodes.len()).rev() {
            let node = &tree.nodes[id];
            let (size, files, dirs, complete, parent) = (
                node.size,
                node.file_count,
                node.dir_count + 1,
                node.complete || node.not_entered.is_some(),
                node.parent,
            );
            if let Some(p) = parent {
                let pn = &mut tree.nodes[p];
                pn.size += size;
                pn.file_count += files;
                pn.dir_count += dirs;
                pn.complete &= complete;
            }
        }
        // Sort children and files by name: lookups binary-search them, and
        // snapshots list them in this order.
        for id in 0..tree.nodes.len() {
            let mut kids = std::mem::take(&mut tree.nodes[id].children);
            kids.sort_by(|&a, &b| cmp_name(&tree.nodes[a].name, &tree.nodes[b].name));
            tree.nodes[id].children = kids;
            tree.nodes[id]
                .files
                .sort_by(|a, b| cmp_name(&a.name, &b.name));
        }
        tree.not_entered.sort_by(|a, b| a.path.cmp(&b.path));
        let (disk_total, disk_free) = disk_space(&tree.root);
        tree.disk_total = disk_total;
        tree.disk_free = disk_free;
        self.tree
    }
}

#[cfg(windows)]
impl Builder {
    /// Build the tree straight from the NTFS Master File Table — no path is
    /// made except for cloud placeholders, which are sized (files) or listed
    /// (folders) the ordinary way, through the cloud filter.
    fn add_mft(
        &mut self,
        table: &crate::mft::Table,
        opts: &Options,
        progress: &Progress,
        recorder: &mut Option<crate::Recorder>,
    ) -> Result<(), crate::mft::MftError> {
        use std::sync::atomic::Ordering;
        let start = table.find(&self.tree.root)?;
        let mut queue = vec![(start, 0usize, 0usize)]; // (record, node, depth)
        let mut cloud = Vec::new();
        if table.is_cloud(start) {
            // The folder itself is synced: all of it through Windows.
            queue.clear();
            cloud.push((0usize, 0usize));
        }
        while let Some((dir, id, depth)) = queue.pop() {
            if progress.cancelled() {
                break;
            }
            let child_depth = depth + 1;
            if opts.max_depth.is_some_and(|m| child_depth > m) {
                continue;
            }
            let descend = opts.max_depth.is_none_or(|m| child_depth < m);
            self.tree.nodes[id].listed = true;
            let (mut size, mut count) = (0u64, 0u64);
            let (mut folders, mut files) = (Vec::new(), Vec::new());
            for e in table.children(dir) {
                if e.link {
                    let path = self.tree.path_of(id).join(e.name);
                    self.tree.others.push(path);
                } else if e.is_dir {
                    if recorder.is_some() {
                        folders.push(PathBuf::from(e.name));
                    }
                    let child = self.push(id, e.name);
                    if descend {
                        if e.cloud {
                            cloud.push((child, child_depth));
                        } else {
                            queue.push((e.record, child, child_depth));
                        }
                    }
                } else {
                    let mut bytes = e.size;
                    if e.cloud {
                        let path = self.tree.path_of(id).join(e.name);
                        bytes = crate::compressed_size(&path).unwrap_or(bytes);
                    }
                    let ext = self.ext_id(e.name);
                    if recorder.is_some() {
                        let past = Past {
                            length: e.logical,
                            disk: bytes,
                            modified: e.modified,
                            // Of every file, as the ordinary walk says it.
                            id: Some(e.number),
                            ..Past::default()
                        };
                        files.push((e.name.as_os_str(), past));
                    }
                    if let Some(known) = e.known() {
                        let place = self.tree.nodes[id].files.len();
                        self.names.add(known, id, place);
                    }
                    self.tree.nodes[id].files.push(FileRec {
                        name: e.name.as_os_str().into(),
                        size: bytes,
                        logical_size: e.logical,
                        ext,
                        shared: Shared::default(),
                    });
                    size += bytes;
                    count += 1;
                }
            }
            if let Some(r) = recorder {
                r.folder(&self.tree.path_of(id), true, folders.iter(), files);
            }
            let node = &mut self.tree.nodes[id];
            node.size += size;
            node.file_count += count;
            progress.files.fetch_add(count, Ordering::Relaxed);
            progress.bytes.fetch_add(size, Ordering::Relaxed);
        }
        // Cloud folders, listed the ordinary way into this same tree.
        for (id, depth) in cloud {
            if progress.cancelled() {
                break;
            }
            let local = Options {
                max_depth: opts.max_depth.map(|m| m.saturating_sub(depth)),
                ..opts.by_folders()
            };
            if local.max_depth == Some(0) {
                continue;
            }
            let path = self.tree.path_of(id);
            self.pending.insert(path.clone(), id);
            let _ = walk(&path, &local, progress, |mut b| {
                crate::mft::numbered_as_here(&mut b);
                if let Some(r) = recorder {
                    r.batch(&b);
                }
                self.add(b);
            });
        }
        Ok(())
    }
}

/// Fill `b` the way that is asked for, or that pays where that is left open. Returns the
/// engine used and, if the MFT was asked for but not used, why.
#[cfg(windows)]
fn fill(
    b: &mut Builder,
    root: &Path,
    opts: &Options,
    progress: &Progress,
) -> (Engine, Option<String>) {
    use crate::mft::Pays;
    match crate::mft::pays(root, opts) {
        Pays::Folders => return fill_by(b, root, opts, progress),
        Pays::Table => {}
        Pays::TableAfter(most) => {
            if walk_for(most, b, root, opts, progress) {
                return (Engine::Walk, None);
            }
        }
    }
    let by_table = Options {
        mft: true,
        ..opts.clone()
    };
    // Nobody asked for the table, so nobody is told where it could not be read.
    (fill_by(b, root, &by_table, progress).0, None)
}

/// Fill `b` folder by folder if that takes no longer than `most`; else nothing came of
/// it, and all is as before.
#[cfg(windows)]
fn walk_for(
    most: std::time::Duration,
    b: &mut Builder,
    root: &Path,
    opts: &Options,
    progress: &Progress,
) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (files, bytes) = (progress.files(), progress.bytes());
    let enough = std::sync::Arc::new(AtomicBool::new(false));
    let (part, started) = (progress.part(&enough), std::time::Instant::now());
    walk(root, &opts.by_folders(), &part, |batch| {
        if started.elapsed() > most {
            enough.store(true, Ordering::Relaxed);
        } else {
            b.add(batch);
        }
    });
    if !enough.load(Ordering::Relaxed) || progress.cancelled() {
        return true;
    }
    *b = builder(root);
    progress.set_counts(files, bytes);
    progress.forget_last();
    false
}

/// Fill `b` from the MFT if asked and possible (no exclusions: those need
/// paths), else from the directory walk. Returns the engine used and, if the
/// MFT was asked for but not used, why.
#[cfg(windows)]
fn fill_by(
    b: &mut Builder,
    root: &Path,
    opts: &Options,
    progress: &Progress,
) -> (Engine, Option<String>) {
    let every = opts.exclude.is_empty() && opts.ignore.is_empty() && !opts.hide_held;
    if opts.mft && every && !opts.follow_symlinks {
        let direct = crate::mft::Table::read(root, opts.threads, progress).and_then(|mut table| {
            let mut recorder = progress.recorder(root, opts);
            let done = b.add_mft(&table, opts, progress, &mut recorder);
            progress.give_back(recorder.filter(|_| done.is_ok()));
            done?;
            table.mark("build tree");
            Ok(())
        });
        return match direct {
            Ok(()) => (Engine::Mft, None),
            Err(e) => {
                let (engine, _) = walk(root, &opts.by_folders(), progress, |batch| b.add(batch));
                (engine, Some(e.to_string()))
            }
        };
    }
    walk(root, opts, progress, |batch| b.add(batch))
}

#[cfg(not(windows))]
fn fill(
    b: &mut Builder,
    root: &Path,
    opts: &Options,
    progress: &Progress,
) -> (Engine, Option<String>) {
    walk(root, opts, progress, |batch| b.add(batch))
}

impl Node {
    fn new(name: &OsStr, parent: Option<usize>) -> Node {
        Node {
            name: name.into(),
            parent,
            size: 0,
            file_count: 0,
            dir_count: 0,
            children: Vec::new(),
            files: Vec::new(),
            listed: false,
            complete: false,
            not_entered: None,
        }
    }
}

impl ScanTree {
    /// Walk `root` (honouring `opts`, reporting to `progress`) and build the
    /// tree while the walk is still listing directories.
    pub fn build(root: &Path, opts: &Options, progress: &Progress) -> ScanTree {
        let mut b = builder(root);
        let (engine, fallback) = fill(&mut b, root, opts, progress);
        b.tree.engine = engine;
        b.tree.mft_fallback = fallback;
        let started = std::time::Instant::now();
        let tree = b.finish(progress.cancelled());
        // While it went on every name was shown; at the end, what counts.
        progress.set_counts(tree.nodes[0].file_count, tree.nodes[0].size);
        if std::env::var_os("DISKGHOST_TRACE").is_some() {
            eprintln!(
                "tree: finish {:.0} ms",
                started.elapsed().as_secs_f64() * 1000.0
            );
        }
        tree
    }

    /// A tree from snapshot entries: (key, kind, size, shared) in snapshot order,
    /// where a folder comes before everything inside it. Keys are paths
    /// relative to `root` with `/` between components; kinds are the
    /// snapshot's `ENTRY_*` values.
    pub(crate) fn from_entries(root: &Path, entries: Vec<(Vec<u8>, u8, u64, Shared)>) -> ScanTree {
        let mut b = builder(root);
        b.tree.nodes[0].listed = true;
        // Node ids of the folders on the path to the current entry.
        let mut stack: Vec<usize> = vec![0];
        for (key, kind, size, shared) in entries {
            let depth = key.iter().filter(|&&c| c == b'/').count() + 1;
            let name_bytes = key.rsplit(|&c| c == b'/').next().unwrap_or(&[]);
            let name = crate::memory::name_of(name_bytes);
            stack.truncate(depth);
            let Some(&parent) = stack.last() else {
                continue;
            };
            if kind != ENTRY_FILE {
                let id = b.push(parent, &name);
                b.tree.nodes[id].listed = kind == ENTRY_DIR;
                if let Some(reason) = reason_of(kind) {
                    b.tree.nodes[id].not_entered = Some(reason);
                    let path = b.tree.path_of(id);
                    b.tree.not_entered.push(NotEntered { path, reason });
                }
                stack.push(id);
            } else {
                let ext = b.ext_id(&name);
                if let (Some(file), Ok(node)) = (shared.file(), u32::try_from(parent)) {
                    b.tree.names.push((file, node));
                }
                let node = &mut b.tree.nodes[parent];
                if !shared.again() {
                    node.size += size;
                    node.file_count += 1;
                }
                node.files.push(FileRec {
                    name: name.into_boxed_os_str(),
                    size,
                    logical_size: size,
                    ext,
                    shared,
                });
            }
        }
        b.tree.names.sort_unstable();
        b.finish(false)
    }

    /// Mark which of the names at `places` counts - all of them are the file
    /// numbered `file` - and take the others out of their folders' own figures.
    fn count_once(&mut self, file: u32, places: &[Place]) {
        for p in places {
            let shared = Shared::new(file, p.by_link(), true);
            self.nodes[p.node as usize].files[p.file()].shared = shared;
            self.names.push((file, p.node));
        }
        let mut all: Vec<(usize, usize)> =
            places.iter().map(|p| (p.node as usize, p.file())).collect();
        let first = self.first_name(&all);
        // A name's listing can be older than what another name of the file says;
        // then the file itself is asked.
        #[cfg(windows)]
        {
            let sizes = |&(n, f): &(usize, usize)| {
                let rec = &self.nodes[n].files[f];
                (rec.size, rec.logical_size)
            };
            if all.iter().any(|at| sizes(at) != sizes(&all[0])) {
                let path = self.path_of(all[first].0);
                let path = path.join(&*self.nodes[all[first].0].files[all[first].1].name);
                if let Ok(meta) = std::fs::metadata(&path) {
                    let size = crate::on_disk_size(&meta, &path);
                    for &(n, f) in &all {
                        let node = &mut self.nodes[n];
                        node.size = node.size - node.files[f].size + size;
                        node.files[f].size = size;
                        node.files[f].logical_size = meta.len();
                    }
                }
            }
        }
        let (node, at) = all.swap_remove(first);
        let rec = &mut self.nodes[node].files[at];
        rec.shared = rec.shared.counted(true);
        for (node, at) in all {
            let node = &mut self.nodes[node];
            node.size -= node.files[at].size;
            node.file_count -= 1;
        }
    }

    /// Which of these names (node, place among its files) counts: the first by
    /// path, one of the file itself before a link to it.
    fn first_name(&self, names: &[(usize, usize)]) -> usize {
        let key = |&(node, at): &(usize, usize)| {
            let rec = &self.nodes[node].files[at];
            let mut key = key_of(&self.root, &self.path_of(node)).unwrap_or_default();
            if !key.is_empty() {
                key.push(b'/');
            }
            key.extend_from_slice(rec.name.as_encoded_bytes());
            (rec.shared.by_link(), key)
        };
        let keys = names.iter().map(key).enumerate();
        let first = keys.min_by(|(_, a), (_, b)| a.0.cmp(&b.0).then_with(|| cmp_key(&a.1, &b.1)));
        first.map_or(0, |(i, _)| i)
    }

    /// The names left of file `file`, as (node, place among its files).
    fn names_left(&self, file: u32) -> Vec<(usize, usize)> {
        let from = self.names.partition_point(|n| n.0 < file);
        let nodes: BTreeSet<usize> = self.names[from..]
            .iter()
            .take_while(|n| n.0 == file)
            .map(|n| n.1 as usize)
            .collect();
        let mut left = Vec::new();
        for node in nodes {
            let files = self.nodes[node].files.iter().enumerate();
            let same = files.filter(|(_, f)| f.shared.file() == Some(file));
            left.extend(same.map(|(at, _)| (node, at)));
        }
        left
    }

    /// The name that counted is gone: the next one does. Where only links to the
    /// file are left, it is gone itself, unless it was known by links alone.
    fn count_next(&mut self, gone: Shared) {
        let Some(file) = gone.file() else { return };
        let left = self.names_left(file);
        if left.is_empty() {
            return;
        }
        let (node, at) = left[self.first_name(&left)];
        let rec = &mut self.nodes[node].files[at];
        if rec.shared.by_link() && !gone.by_link() {
            return;
        }
        rec.shared = rec.shared.counted(true);
        let size = rec.size;
        let mut up = Some(node);
        while let Some(n) = up {
            self.nodes[n].size += size;
            self.nodes[n].file_count += 1;
            up = self.nodes[n].parent;
        }
    }

    /// The directory this tree was built from.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Node id of the directory `path`, if it is in the tree.
    fn find(&self, path: &Path) -> Option<usize> {
        let rel = path.strip_prefix(&self.root).ok()?;
        let mut id = 0;
        for c in rel.components() {
            let Component::Normal(name) = c else {
                return None;
            };
            let kids = &self.nodes[id].children;
            let pos = kids
                .binary_search_by(|&k| cmp_name(&self.nodes[k].name, name))
                .ok()?;
            id = kids[pos];
        }
        Some(id)
    }

    /// Full path of node `id`, rebuilt from its parent chain.
    pub(crate) fn path_of(&self, id: usize) -> PathBuf {
        let mut names = Vec::new();
        let mut cur = id;
        while let Some(p) = self.nodes[cur].parent {
            names.push(&*self.nodes[cur].name);
            cur = p;
        }
        let mut path = self.root.clone();
        for n in names.into_iter().rev() {
            path.push(n);
        }
        path
    }

    /// Whether `path` is a directory in this tree (the root included).
    pub fn contains(&self, path: &Path) -> bool {
        self.find(path).is_some()
    }

    /// True if the walk was cancelled; the tree then covers only what was seen.
    pub fn cancelled(&self) -> bool {
        self.cancelled
    }

    /// How the tree was read: `"mft"` (NTFS Master File Table) or `"walk"`.
    pub fn engine(&self) -> &'static str {
        match self.engine {
            Engine::Mft => "mft",
            Engine::Walk => "walk",
        }
    }

    /// Record how a tree rebuilt elsewhere was read — for one that came from
    /// another process (`mft`: read from the Master File Table; `fallback`:
    /// why not, if it was asked for).
    pub fn set_engine(&mut self, mft: bool, fallback: Option<String>) {
        self.engine = if mft { Engine::Mft } else { Engine::Walk };
        self.mft_fallback = fallback;
    }

    /// Flag a tree rebuilt elsewhere as the result of a cancelled walk.
    pub fn mark_cancelled(&mut self) {
        self.cancelled = true;
        for node in &mut self.nodes {
            node.complete = false;
        }
    }

    /// True if every directory that was to be read was: no depth limit cut the
    /// walk short and it was not cancelled. Only then are the totals exact — and
    /// only then is the tree worth a snapshot to compare against. A network drive
    /// left out by intent ([`ScanReport::not_entered`]) is no gap in that.
    pub fn complete(&self) -> bool {
        self.nodes[0].complete
    }

    /// Why the MFT engine was requested but not used (e.g. no administrator
    /// rights), if so.
    pub fn mft_fallback(&self) -> Option<&str> {
        self.mft_fallback.as_deref()
    }

    /// Re-query the filesystem's total/free bytes (e.g. after deleting files).
    pub fn refresh_disk_space(&mut self) {
        let (total, free) = disk_space(&self.root);
        self.disk_total = total;
        self.disk_free = free;
    }

    /// Report for the root: the same shape a fresh [`crate::scan`] returns.
    pub fn root_report(&self, top_n: usize) -> ScanReport {
        self.report_of(0, top_n)
    }

    /// Report for `path` — the root or any directory below it — as if that
    /// directory had been scanned on its own, except that a file which counts
    /// under a name elsewhere in the tree does not count here. `None` if it is not
    /// in the tree.
    pub fn report(&self, path: &Path, top_n: usize) -> Option<ScanReport> {
        Some(self.report_of(self.find(path)?, top_n))
    }

    /// The folders of the tree that are shown as `path` says: one, or none, or more where
    /// names that are no text look the same.
    pub fn folders_shown_as(&self, path: &Path) -> Vec<PathBuf> {
        if !path.to_string_lossy().contains(char::REPLACEMENT_CHARACTER) {
            return self.find(path).map(|_| path.into()).into_iter().collect();
        }
        let root = self.root.to_string_lossy();
        let Ok(below) = path.strip_prefix(&*root) else {
            return Vec::new();
        };
        let mut at = vec![0usize];
        for part in below {
            let shown = part.to_string_lossy();
            let kids = at.iter().flat_map(|&id| &self.nodes[id].children);
            let same = kids.filter(|&&kid| self.nodes[kid].name.to_string_lossy() == shown);
            at = same.copied().collect();
        }
        at.into_iter().map(|id| self.path_of(id)).collect()
    }

    /// The `top_n` biggest immediate sub-folders of `path`, largest first —
    /// the `children` of its report without the rest. `None` if `path` is not
    /// in the tree.
    pub fn children(&self, path: &Path, top_n: usize) -> Option<Vec<DirSize>> {
        let id = self.find(path)?;
        Some(self.children_of(id, &self.path_of(id), top_n))
    }

    fn children_of(&self, id: usize, base: &Path, top_n: usize) -> Vec<DirSize> {
        let mut kids: Vec<usize> = self.nodes[id].children.clone();
        kids.sort_by_key(|&k| Reverse(self.nodes[k].size));
        kids.iter()
            .take(top_n)
            .map(|&k| {
                let n = &self.nodes[k];
                DirSize {
                    path: base.join(&*n.name),
                    size: n.size,
                    file_count: n.file_count,
                    complete: n.complete,
                    not_measured: n.not_entered,
                }
            })
            .collect()
    }

    /// Every node id in the subtree of `id`, `id` included.
    fn subtree(&self, id: usize) -> impl Iterator<Item = usize> + '_ {
        let mut stack = vec![id];
        std::iter::from_fn(move || {
            let i = stack.pop()?;
            stack.extend(self.nodes[i].children.iter().copied());
            Some(i)
        })
    }

    /// Bytes per file extension and per size range for every file at or
    /// below `path`. `None` if `path` is not in the tree.
    pub fn file_stats(&self, path: &Path) -> Option<FileStats> {
        let id = self.find(path)?;
        let mut by_ext = vec![(0u64, 0u64); self.exts.len()];
        let mut buckets: Vec<SizeBucket> = SIZE_BUCKET_BOUNDS
            .iter()
            .map(|&b| Some(b))
            .chain(std::iter::once(None))
            .map(|upper| SizeBucket {
                upper,
                size: 0,
                count: 0,
            })
            .collect();
        for i in self.subtree(id) {
            for f in self.nodes[i].files.iter().filter(|f| !f.shared.again()) {
                let e = &mut by_ext[f.ext as usize];
                e.0 += f.size;
                e.1 += 1;
                let b = SIZE_BUCKET_BOUNDS.partition_point(|&bound| bound <= f.size);
                buckets[b].size += f.size;
                buckets[b].count += 1;
            }
        }
        let mut extensions: Vec<ExtStat> = by_ext
            .into_iter()
            .enumerate()
            .filter(|(_, (_, count))| *count > 0)
            .map(|(i, (size, count))| ExtStat {
                ext: self.exts[i].to_string(),
                size,
                count,
            })
            .collect();
        extensions.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.ext.cmp(&b.ext)));
        Some(FileStats {
            extensions,
            size_buckets: buckets,
        })
    }

    fn report_of(&self, id: usize, top_n: usize) -> ScanReport {
        let node = &self.nodes[id];
        let base = self.path_of(id);
        let children = self.children_of(id, &base, top_n);

        let own = || node.files.iter().filter(|f| !f.shared.again());
        let root_files_size = own().map(|f| f.size).sum();
        let root_files_count = own().count() as u64;
        // Few trees have any, and most reports need no count of them.
        let other_names = if self.names.is_empty() {
            0
        } else {
            let files = self.subtree(id).flat_map(|i| &self.nodes[i].files);
            files.filter(|f| f.shared.again()).count() as u64
        };

        // Biggest files anywhere below `id`: a min-heap holding the best
        // `top_n` seen so far, so the subtree is scanned once without
        // collecting it. Of equal sizes a name that counts is better than one that
        // does not, then the earlier one: they come in the order of their paths.
        let mut heap: BinaryHeap<Reverse<(u64, bool, Reverse<usize>)>> = BinaryHeap::new();
        let mut places: HashMap<usize, (usize, usize)> = HashMap::new();
        if top_n > 0 {
            let mut nth = 0;
            self.files_by_path(id, &mut |i, j, f| {
                let this = (f.size, !f.shared.again());
                if heap.len() >= top_n {
                    match heap.peek() {
                        Some(Reverse(least)) if this > (least.0, least.1) => {
                            let out = heap.pop();
                            out.map(|Reverse((.., Reverse(n)))| places.remove(&n));
                        }
                        _ => return,
                    }
                }
                heap.push(Reverse((this.0, this.1, Reverse(nth))));
                places.insert(nth, (i, j));
                nth += 1;
            });
        }
        let mut top_files: Vec<FileEntry> = places
            .into_values()
            .map(|(i, j)| {
                let f = &self.nodes[i].files[j];
                FileEntry {
                    path: self.path_of(i).join(&*f.name),
                    size: f.size,
                    logical_size: f.logical_size,
                    counted: !f.shared.again(),
                }
            })
            .collect();
        // Biggest first; equal sizes in that same order, so the list never reshuffles.
        top_files.sort_by(|a, b| {
            let by_size = (b.size, b.counted).cmp(&(a.size, a.counted));
            by_size.then_with(|| a.path.cmp(&b.path))
        });

        ScanReport {
            not_entered: self.not_entered(&base),
            root: base,
            total_size: node.size,
            total_files: node.file_count,
            total_dirs: node.dir_count,
            other_names,
            skipped: self.skipped,
            children,
            root_files_size,
            root_files_count,
            top_files,
            disk_total: self.disk_total,
            disk_free: self.disk_free,
            cancelled: self.cancelled,
            complete: node.complete,
        }
    }

    /// Every file at or below `id`, in the order of their paths, with its node and
    /// its place there.
    fn files_by_path(&self, id: usize, each: &mut dyn FnMut(usize, usize, &FileRec)) {
        // (node, how many of its folders and of its files were passed)
        let mut todo = vec![(id, 0, 0)];
        while let Some((at, mut dirs, mut files)) = todo.pop() {
            let node = &self.nodes[at];
            loop {
                let dir = node.children.get(dirs).copied();
                let file = node.files.get(files);
                let dir_first = match (dir, file) {
                    (Some(d), Some(f)) => cmp_name(&self.nodes[d].name, &f.name).is_le(),
                    (dir, _) => dir.is_some(),
                };
                if let Some(d) = dir.filter(|_| dir_first) {
                    dirs += 1;
                    todo.push((at, dirs, files));
                    todo.push((d, 0, 0));
                    break;
                }
                let Some(f) = file else { break };
                each(at, files, f);
                files += 1;
            }
        }
    }

    /// What was left out by intent at or below `base`.
    pub(crate) fn not_entered(&self, base: &Path) -> Vec<NotEntered> {
        let below = self.not_entered.iter().filter(|n| n.path.starts_with(base));
        below.cloned().collect()
    }

    /// Every directory below the root with its subtree totals, sorted by path.
    /// The root itself is not included.
    pub fn dir_sizes(&self) -> Vec<DirSize> {
        let mut out = Vec::with_capacity(self.nodes.len());
        let mut stack: Vec<(usize, PathBuf)> = self.nodes[0]
            .children
            .iter()
            .rev()
            .map(|&c| (c, self.root.join(&*self.nodes[c].name)))
            .collect();
        while let Some((id, path)) = stack.pop() {
            let n = &self.nodes[id];
            for &c in n.children.iter().rev() {
                stack.push((c, path.join(&*self.nodes[c].name)));
            }
            out.push(DirSize {
                path,
                size: n.size,
                file_count: n.file_count,
                complete: n.complete,
                not_measured: n.not_entered,
            });
        }
        out
    }

    /// Drop a directory (with everything below it) or a single file from the
    /// tree, adjusting every ancestor's totals — what a UI does after deleting
    /// the path on disk, instead of re-walking. The root cannot be removed.
    /// Returns `false` if the path is not in the tree.
    pub fn remove(&mut self, path: &Path) -> bool {
        if let Some(id) = self.find(path) {
            let Some(parent) = self.nodes[id].parent else {
                return false; // the root
            };
            let n = &self.nodes[id];
            let (size, files, dirs) = (n.size, n.file_count, n.dir_count + 1);
            self.nodes[parent].children.retain(|&c| c != id);
            self.subtract(parent, size, files, dirs);
            self.recheck_complete(parent);
            self.not_entered.retain(|n| !n.path.starts_with(path));
            // The subtree is unreachable now; give its memory back.
            let mut stack = vec![id];
            let mut counted = Vec::new();
            while let Some(i) = stack.pop() {
                let files = std::mem::take(&mut self.nodes[i].files);
                let shared = files.iter().map(|f| f.shared);
                counted.extend(shared.filter(|s| s.file().is_some() && !s.again()));
                stack.extend(std::mem::take(&mut self.nodes[i].children));
            }
            for gone in counted {
                self.count_next(gone);
            }
            return true;
        }
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return false;
        };
        let Some(pid) = self.find(parent) else {
            return false;
        };
        let files = &mut self.nodes[pid].files;
        let Ok(pos) = files.binary_search_by(|f| cmp_name(&f.name, name)) else {
            return false;
        };
        let file = files.remove(pos);
        if !file.shared.again() {
            self.subtract(pid, file.size, 1, 0);
            self.count_next(file.shared);
        }
        true
    }

    /// Recompute `complete` for `id` and its ancestors after a child went
    /// away: removing the only unread folder makes the rest exact again.
    fn recheck_complete(&mut self, mut id: usize) {
        loop {
            let n = &self.nodes[id];
            let whole = |c: &Node| c.complete || c.not_entered.is_some();
            let complete =
                n.listed && !self.cancelled && n.children.iter().all(|&c| whole(&self.nodes[c]));
            self.nodes[id].complete = complete;
            match self.nodes[id].parent {
                Some(p) => id = p,
                None => break,
            }
        }
    }

    /// Subtract totals from `id` and every ancestor up to the root.
    fn subtract(&mut self, mut id: usize, size: u64, files: u64, dirs: u64) {
        loop {
            let n = &mut self.nodes[id];
            n.size = n.size.saturating_sub(size);
            n.file_count = n.file_count.saturating_sub(files);
            n.dir_count = n.dir_count.saturating_sub(dirs);
            match n.parent {
                Some(p) => id = p,
                None => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmpdir(label: &str) -> PathBuf {
        let mut d = std::env::temp_dir();
        d.push(format!("diskghost-tree-{}-{label}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, content: &[u8]) {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).unwrap();
        }
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(content).unwrap();
    }

    fn logical_total(dir: &Path) -> u64 {
        crate::walk_files(dir).iter().map(|f| f.logical_size).sum()
    }

    #[test]
    fn drill_in_matches_a_fresh_scan() {
        // Sizes are spread well beyond one filesystem block: on-disk sizes
        // round up to the block (4 KB on ext4), so small files would tie.
        let d = tmpdir("drill");
        write(&d.join("a/1.bin"), &[0u8; 100_000]);
        write(&d.join("a/x/2.bin"), &[0u8; 40_000]);
        write(&d.join("a/x/y/3.bin"), &[0u8; 20_000]);
        write(&d.join("b/4.bin"), &[0u8; 10_000]);
        write(&d.join("top.bin"), &[0u8; 100]);
        std::fs::create_dir_all(d.join("empty")).unwrap();

        let tree = ScanTree::build(&d, &Options::default(), &Progress::default());
        assert_eq!(tree.root(), d.as_path());
        assert!(tree.contains(&d.join("a/x/y")));
        assert!(tree.contains(&d.join("empty")));
        assert!(!tree.contains(&d.join("nope")));
        assert!(!tree.cancelled());

        let root = tree.root_report(10);
        let fresh = crate::scan(&d, 10);
        assert_eq!(root.total_size, fresh.total_size);
        assert_eq!(root.total_files, 5);
        assert_eq!(root.total_dirs, 5); // a, a/x, a/x/y, b, empty
        assert_eq!(root.root_files_count, 1);
        assert_eq!(root.children[0].path, d.join("a"));
        assert_eq!(root.top_files[0].path, d.join("a/1.bin"));
        assert_eq!(root.children.len(), 3);
        assert_eq!(root.children[2].path, d.join("empty"));
        assert_eq!(root.children[2].size, 0);

        // A sub-folder from the tree equals a fresh scan of just that folder.
        let sub = tree.report(&d.join("a/x"), 10).unwrap();
        let fresh_sub = crate::scan(&d.join("a/x"), 10);
        assert_eq!(sub.root, fresh_sub.root);
        assert_eq!(sub.total_size, fresh_sub.total_size);
        assert_eq!(sub.total_files, 2);
        assert_eq!(sub.total_dirs, 1);
        assert_eq!(sub.root_files_count, 1);
        assert_eq!(sub.children.len(), 1);
        assert_eq!(sub.children[0].path, d.join("a/x/y"));
        assert_eq!(sub.top_files.len(), 2);
        assert_eq!(sub.top_files[0].path, d.join("a/x/2.bin"));

        assert!(tree.report(&d.join("nope"), 10).is_none());

        // top_n bounds both lists; 0 yields none.
        let one = tree.root_report(1);
        assert_eq!(one.children.len(), 1);
        assert_eq!(one.top_files.len(), 1);
        let none = tree.root_report(0);
        assert!(none.children.is_empty() && none.top_files.is_empty());

        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn dir_sizes_lists_every_directory() {
        let d = tmpdir("dirsizes");
        write(&d.join("a/1.bin"), &[0u8; 10]);
        write(&d.join("a/b/2.bin"), &[0u8; 20]);
        let tree = ScanTree::build(&d, &Options::default(), &Progress::default());
        let dirs = tree.dir_sizes();
        assert_eq!(dirs.len(), 2);
        assert_eq!(dirs[0].path, d.join("a"));
        assert_eq!(dirs[1].path, d.join("a/b"));
        assert_eq!(dirs[0].file_count, 2);
        assert_eq!(dirs[1].file_count, 1);
        assert!(dirs[0].size >= dirs[1].size);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn remove_updates_every_ancestor() {
        let d = tmpdir("remove");
        write(&d.join("a/1.bin"), &[0u8; 1000]);
        write(&d.join("a/x/2.bin"), &[0u8; 500]);
        write(&d.join("b/3.bin"), &[0u8; 200]);
        let mut tree = ScanTree::build(&d, &Options::default(), &Progress::default());
        let before = tree.root_report(10);
        let a_x = tree.report(&d.join("a/x"), 10).unwrap();

        // A directory: its subtree leaves the tree and the totals shrink.
        assert!(tree.remove(&d.join("a/x")));
        assert!(!tree.contains(&d.join("a/x")));
        let after = tree.root_report(10);
        assert_eq!(after.total_size, before.total_size - a_x.total_size);
        assert_eq!(after.total_files, before.total_files - 1);
        assert_eq!(after.total_dirs, before.total_dirs - 1);
        let a = tree.report(&d.join("a"), 10).unwrap();
        assert_eq!(a.total_files, 1);
        assert!(a.children.is_empty());

        // A single file: only its size and count go.
        let one = tree.report(&d.join("b"), 10).unwrap().top_files[0].clone();
        assert!(tree.remove(&one.path));
        let b = tree.report(&d.join("b"), 10).unwrap();
        assert_eq!(b.total_files, 0);
        assert_eq!(b.total_size, 0);
        assert_eq!(tree.root_report(10).total_size, after.total_size - one.size);

        // Unknown paths and the root are refused.
        assert!(!tree.remove(&d.join("a/x")));
        assert!(!tree.remove(&d.join("b/missing.bin")));
        assert!(!tree.remove(&d));
        assert!(!tree.remove(Path::new("/")));

        // Disk space can be refreshed in place.
        tree.refresh_disk_space();
        assert_eq!(tree.root_report(1).disk_total, before.disk_total);

        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn children_and_file_stats_cover_the_subtree() {
        let d = tmpdir("stats");
        write(&d.join("a/movie.MKV"), &[0u8; 2_000_000]);
        write(&d.join("a/x/clip.mkv"), &[0u8; 100_000]);
        write(&d.join("b/notes.txt"), &[0u8; 100_000]);
        write(&d.join("b/README"), &[0u8; 100_000]);
        let tree = ScanTree::build(&d, &Options::default(), &Progress::default());

        let kids = tree.children(&d, 10).unwrap();
        assert_eq!(kids, tree.root_report(10).children);
        assert_eq!(tree.children(&d, 1).unwrap().len(), 1);
        assert!(tree.children(&d.join("nope"), 10).is_none());

        let s = tree.file_stats(&d).unwrap();
        let total = tree.root_report(1).total_size;
        // Extensions are lower-cased; files without one share "".
        let exts: Vec<(&str, u64)> = s
            .extensions
            .iter()
            .map(|e| (e.ext.as_str(), e.count))
            .collect();
        assert_eq!(exts[0], ("mkv", 2));
        assert!(exts.contains(&("txt", 1)));
        assert!(exts.contains(&("", 1)));
        assert_eq!(s.extensions.iter().map(|e| e.size).sum::<u64>(), total);
        // 100 KB files land in 64 KB..1 MB, the 2 MB one in 1..16 MB.
        assert_eq!(s.size_buckets.len(), SIZE_BUCKET_BOUNDS.len() + 1);
        assert_eq!(s.size_buckets[2].count, 3);
        assert_eq!(s.size_buckets[3].count, 1);
        assert_eq!(s.size_buckets.last().unwrap().upper, None);
        assert_eq!(s.size_buckets.iter().map(|b| b.size).sum::<u64>(), total);

        // A sub-folder only counts its own subtree.
        let a = tree.file_stats(&d.join("a")).unwrap();
        assert_eq!(a.extensions.len(), 1);
        assert_eq!(a.extensions[0].count, 2);
        assert!(tree.file_stats(&d.join("nope")).is_none());

        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn depth_limit_marks_what_was_not_read() {
        // root (depth 0) > a, b, c (1) > a/x (2) > a/x/y (3)
        let d = tmpdir("depth");
        write(&d.join("top.bin"), &[0u8; 100_000]);
        write(&d.join("a/1.bin"), &[0u8; 100_000]);
        write(&d.join("a/x/2.bin"), &[0u8; 40_000]);
        write(&d.join("a/x/y/3.bin"), &[0u8; 20_000]);
        write(&d.join("b/4.bin"), &[0u8; 10_000]);
        std::fs::create_dir_all(d.join("c")).unwrap();
        let build = |depth| {
            let opts = Options {
                max_depth: depth,
                ..Default::default()
            };
            ScanTree::build(&d, &opts, &Progress::default())
        };
        let by_name = |r: &ScanReport, name: &str| {
            r.children
                .iter()
                .find(|c| c.path.file_name() == Some(OsStr::new(name)))
                .cloned()
                .unwrap()
        };

        let full = build(None);
        assert!(full.complete());
        let r = full.root_report(10);
        assert!(r.complete && r.children.iter().all(|c| c.complete));

        // Depth 1: the root is listed, its folders are not.
        let one = build(Some(1));
        assert!(!one.complete());
        let r = one.root_report(10);
        assert!(!r.complete);
        assert_eq!(r.total_files, 1);
        assert_eq!(r.children.len(), 3);
        for c in &r.children {
            assert!(!c.complete, "{} was not read", c.path.display());
            assert_eq!((c.size, c.file_count), (0, 0));
        }

        // Depth 2: a, b and c are listed; only a has a folder below.
        let two = build(Some(2));
        let r = two.root_report(10);
        assert!(!r.complete);
        let a = by_name(&r, "a");
        assert!(!a.complete);
        assert_eq!(a.file_count, 1, "a's own file is counted");
        assert!(a.size > 0);
        assert!(by_name(&r, "b").complete);
        assert!(by_name(&r, "c").complete);
        let x = &two.report(&d.join("a"), 10).unwrap().children[0];
        assert!(!x.complete);
        assert_eq!((x.size, x.file_count), (0, 0));
        assert!(two.report(&d.join("b"), 10).unwrap().complete);

        // Depth 3 still stops above y; depth 4 reads everything.
        assert!(!build(Some(3)).complete());
        let four = build(Some(4));
        assert!(four.complete());
        assert_eq!(
            four.root_report(10).total_size,
            full.root_report(10).total_size
        );

        // What a snapshot of a partial scan keeps, and refuses.
        let snap = crate::Snapshot::capture(&two);
        assert!(!snap.complete);
        let file = d.join("partial.dgs");
        snap.save(&file).unwrap();
        let loaded = crate::Snapshot::load(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert!(!loaded.complete && loaded.has_files);
        let back = loaded.to_tree().unwrap();
        assert!(!back.complete());
        assert_eq!(back.root_report(10).children, r.children);
        let full_snap = crate::Snapshot::capture(&full);
        assert!(full_snap.complete);
        for (old, new) in [(&full_snap, &snap), (&snap, &full_snap)] {
            assert!(matches!(
                crate::diff(old, new, &d),
                Err(crate::SnapshotError::Partial)
            ));
        }
        assert!(full_snap.to_tree().unwrap().complete());

        // Removing the only unread folders makes the rest exact again.
        let mut one = one;
        for name in ["a", "b"] {
            assert!(one.remove(&d.join(name)));
            assert!(!one.complete());
        }
        assert!(one.remove(&d.join("c")));
        assert!(one.complete());
        assert!(one.root_report(10).complete);

        std::fs::remove_dir_all(&d).ok();
    }

    /// A folder with one file under several names, in this order of paths:
    /// `a/big.bin`, `b/again.bin`, `b/x/third.bin`, and one of its own in `b`.
    fn with_names(label: &str) -> (PathBuf, u64, u64) {
        let d = tmpdir(label);
        write(&d.join("a/big.bin"), &[7u8; 300_000]);
        write(&d.join("b/own.txt"), &[7u8; 100_000]);
        std::fs::create_dir_all(d.join("b/x")).unwrap();
        std::fs::hard_link(d.join("a/big.bin"), d.join("b/again.bin")).unwrap();
        std::fs::hard_link(d.join("a/big.bin"), d.join("b/x/third.bin")).unwrap();
        let on_disk = |p: &str| {
            let m = std::fs::metadata(d.join(p)).unwrap();
            crate::on_disk_size(&m, &d.join(p))
        };
        let (big, own) = (on_disk("a/big.bin"), on_disk("b/own.txt"));
        (d, big, own)
    }

    /// As before 0.14: every name counts, and none knows of the others.
    fn count_each_name(tree: &mut ScanTree) {
        for at in 0..tree.nodes.len() {
            let again = tree.nodes[at].files.iter().filter(|f| f.shared.again());
            let (size, files) = again.fold((0, 0), |(s, n), f| (s + f.size, n + 1));
            for f in &mut tree.nodes[at].files {
                f.shared = Shared::default();
            }
            let mut up = Some(at);
            while let Some(n) = up {
                tree.nodes[n].size += size;
                tree.nodes[n].file_count += files;
                up = tree.nodes[n].parent;
            }
        }
        tree.names.clear();
    }

    fn scanned(d: &Path) -> ScanTree {
        ScanTree::build(d, &Options::default(), &Progress::default())
    }

    #[test]
    fn a_file_with_several_names_counts_once() {
        let (d, big, own) = with_names("names");
        // The threads come by in another order each time; the count does not.
        for _ in 0..20 {
            let p = Progress::default();
            let tree = ScanTree::build(&d, &Options::default(), &p);
            let r = tree.root_report(10);
            assert_eq!((r.total_size, r.total_files), (big + own, 2));
            assert_eq!(
                (p.bytes(), p.files()),
                (big + own, 2),
                "what was shown live"
            );
            let figures = |c: &DirSize| (c.size, c.file_count);
            assert_eq!(r.children[0].path, d.join("a"), "the first by path counts");
            assert_eq!(figures(&r.children[0]), (big, 1));
            assert_eq!(figures(&r.children[1]), (own, 1));
            // Every name is there, and says which one counts.
            let names: Vec<_> = r.top_files.iter().map(|f| (&f.path, f.counted)).collect();
            let (a, b, c) = (
                d.join("a/big.bin"),
                d.join("b/again.bin"),
                d.join("b/x/third.bin"),
            );
            let e = d.join("b/own.txt");
            assert_eq!(names, [(&a, true), (&b, false), (&c, false), (&e, true)]);
            for top in 1..4 {
                let fewer = tree.root_report(top).top_files;
                assert_eq!(fewer, r.top_files[..top], "the same, only shorter");
            }
            assert_eq!(r.other_names, 2);
            // The types and the folder's own files alike.
            let s = tree.file_stats(&d).unwrap();
            assert_eq!(s.extensions.iter().map(|e| e.count).sum::<u64>(), 2);
            assert_eq!(
                s.size_buckets.iter().map(|b| b.size).sum::<u64>(),
                big + own
            );
            let b = tree.report(&d.join("b"), 10).unwrap();
            assert_eq!((b.root_files_size, b.root_files_count), (own, 1));
        }
        std::fs::remove_dir_all(&d).ok();
    }

    /// The file table says which names are one record; what comes of it is what the
    /// walk makes of the same folder.
    #[cfg(windows)]
    #[test]
    fn the_file_table_counts_as_the_walk_does() {
        let (d, big, own) = with_names("mft");
        // A link to a folder that needs no right to be made.
        let made = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/j", "b\\link", "a"])
            .current_dir(&d)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let walked = scanned(&d);
        // `d` as a folder "r" of drive C, its records in no order.
        let mut table = crate::mft::Table::of(&[
            (40, true, &[(5, "r")], 0),
            (44, true, &[(40, "a")], 0),
            (41, true, &[(40, "b")], 0),
            (50, true, &[(41, "x")], 0),
            (
                45,
                false,
                &[(50, "third.bin"), (41, "again.bin"), (44, "big.bin")],
                big,
            ),
            (43, false, &[(41, "own.txt")], own),
            (46, true, &[(41, "link")], 0),
            // As if the table led on behind it, which is not gone after.
            (47, false, &[(46, "behind.txt")], own),
        ]);
        table.make_link(46);
        let root = Path::new(r"C:\r");
        let mut b = builder(root);
        let p = Progress::default();
        p.record();
        let mut recorder = p.recorder(root, &Options::default());
        b.add_mft(&table, &Options::default(), &p, &mut recorder)
            .unwrap();
        // What is remembered of a file is the same by both ways: also the number of one
        // with a single name.
        let q = Progress::default();
        q.record();
        ScanTree::build(&d, &Options::default(), &q);
        let written = crate::drives::tests::written;
        let (table, folders) = (written(&recorder.unwrap()), written(&q.recorded()[0]));
        assert_eq!(table.len(), 4);
        for (a, b) in table.iter().zip(&folders) {
            assert_eq!((&a.0, &a.1, a.2.length), (&b.0, &b.1, b.2.length));
            assert!(a.2.id.is_some() && b.2.id.is_some(), "{a:?} {b:?}");
        }
        let tree = b.finish(false);
        let shown = |t: &ScanTree, root: &Path| {
            let r = t.root_report(9);
            let below = |p: &Path| p.strip_prefix(root).unwrap().to_path_buf();
            let files = r.top_files.iter();
            let files: Vec<_> = files.map(|f| (below(&f.path), f.size, f.counted)).collect();
            let dirs = r.children.iter();
            let dirs: Vec<_> = dirs
                .map(|c| (below(&c.path), c.size, c.file_count))
                .collect();
            (r.total_size, r.total_files, r.other_names, files, dirs)
        };
        assert_eq!(shown(&tree, root), shown(&walked, &d));
        assert_eq!(tree.others, [root.join(r"b\link")]);
        assert_eq!(walked.others, [d.join(r"b\link")]);
        assert_eq!(tree.root_report(0).total_size, big + own);
        std::fs::remove_dir_all(&d).ok();
    }

    /// The table of a real drive, read as a whole, says the same of a folder as the folder
    /// itself: also of what was written or deleted a moment ago. Only an administrator can
    /// read it, as GitHub's machine is one; anywhere else this says that it did nothing.
    #[cfg(windows)]
    #[test]
    fn a_real_file_table_says_what_is_there_now() {
        let here = std::env::current_dir().unwrap();
        let mut places = vec![std::env::temp_dir(), here];
        places.dedup_by_key(|p| p.components().next().unwrap().as_os_str().to_owned());
        places.retain(|p| crate::mft::records_of(p).is_some());
        places.sort_by_key(|p| crate::mft::records_of(p));
        if places.is_empty() {
            eprintln!("not run: this needs the rights of an administrator, and NTFS");
        }
        // Each reading is of the whole table: of the larger one it is a single one.
        for (nth, place) in places.iter().enumerate() {
            a_real_file_table(place, if nth == 0 { 3 } else { 0 });
        }
    }

    #[cfg(windows)]
    fn a_real_file_table(place: &Path, rounds: usize) {
        let d = place.join(format!("diskghost-real-table-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let output = |program: &str, args: &[&str]| {
            let mut run = std::process::Command::new(program);
            run.args(args).current_dir(&d).output().unwrap()
        };
        let run = |program: &str, args: &[&str]| {
            let made = output(program, args);
            assert!(made.status.success(), "{program} {args:?}: {made:?}");
        };
        let text: Vec<u8> = (0..300_000u32).map(|i| (i / 999) as u8).collect();
        let names = ["plain.bin", "compressed.txt", "sparse.bin", "packed.exe"];
        for name in names.into_iter().chain(["a/first.bin"]) {
            write(&d.join(name), &text);
        }
        write(&d.join("a/deep/Ä ö 漢字.txt"), b"small");
        write(&d.join("a/empty.txt"), b"");
        std::fs::hard_link(d.join("a/first.bin"), d.join("second.bin")).unwrap();
        run("cmd", &["/d", "/c", "mklink", "/j", "link", "a"]);
        run("compact", &["/c", "compressed.txt"]);
        // Not every drive can keep a file so. That of Windows can: it is made for it.
        let packed = output("compact", &["/c", "/exe:xpress4k", "packed.exe"]);
        let can = packed.status.success();
        let system = std::env::var_os("SystemDrive").unwrap();
        assert!(can || !place.starts_with(system), "{packed:?}");
        run("fsutil", &["sparse", "setflag", "sparse.bin"]);
        run(
            "fsutil",
            &["sparse", "setrange", "sparse.bin", "0", "262144"],
        );

        let said_of = |root: &Path, mft: bool| {
            let opts = Options {
                mft,
                ..Options::default()
            };
            let mut t = ScanTree::build(root, &opts, &Progress::default());
            let (engine, why) = (t.engine(), t.mft_fallback());
            assert_eq!(engine, if mft { "mft" } else { "walk" }, "{why:?}");
            let r = t.root_report(1000);
            let file = |f: &FileEntry| (f.path.clone(), f.size, f.logical_size, f.counted);
            let mut files: Vec<_> = r.top_files.iter().map(file).collect();
            files.sort();
            t.others.sort();
            (r.total_size, r.total_files, r.total_dirs, files, t.others)
        };
        let said = |mft: bool| said_of(&d, mft);
        let first = said(true);
        assert_eq!(first, said(false));
        assert_eq!((first.1, first.3.len()), (7, 8));
        assert_eq!(first.4, [d.join("link")]);
        let size = |name: &str| first.3.iter().find(|f| f.0 == d.join(name)).unwrap().1;
        for less in &names[1..if can { 4 } else { 3 }] {
            assert!(size(less) < size("plain.bin"), "{less}");
        }
        // Asked for through the junction, it is the folder behind it.
        let behind = said_of(&d.join("link"), true);
        assert_eq!(behind, said_of(&d.join("link"), false));
        assert_eq!(behind.1, 3);
        // Each time the table is read right after the change, before anybody looks there.
        for round in 0..rounds {
            for i in 0..40 {
                write(&d.join(format!("new/{round}/{i}.bin")), &text[..1000 * i]);
            }
            if round > 0 {
                std::fs::remove_dir_all(d.join(format!("new/{}", round - 1))).unwrap();
            }
            let other = d.join(format!("a/moved {round}.bin"));
            std::fs::rename(d.join("plain.bin"), &other).unwrap();
            write(&d.join("plain.bin"), &text[..100_000 * (round + 1)]);
            let table = said(true);
            assert_eq!(table.1, 7 + 40 + round as u64 + 1, "round {round}");
            assert_eq!(table, said(false), "round {round}");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A scan that is broken off, to go on by the file table, leaves nothing behind.
    #[cfg(windows)]
    #[test]
    fn a_scan_that_takes_too_long_begins_anew() {
        use std::time::Duration;
        let (d, big, own) = with_names("anew");
        let (opts, p) = (Options::default(), Progress::default());
        p.record();
        p.set_counts(3, 5);
        let mut b = builder(&d);
        assert!(!walk_for(Duration::ZERO, &mut b, &d, &opts, &p));
        assert_eq!((p.files(), p.bytes(), p.cancelled()), (3, 5, false));
        assert!(b.pending.is_empty() && b.tree.nodes.len() == 1);
        assert!(p.recorded().is_empty());
        // In time, it is a scan like any other; and it is written down once.
        p.set_counts(0, 0);
        assert!(walk_for(Duration::from_secs(600), &mut b, &d, &opts, &p));
        assert_eq!(p.files(), 4);
        assert_eq!(p.recorded().len(), 1);
        assert_eq!(b.finish(false).root_report(0).total_size, big + own);
        // The user's word ends it for good.
        p.cancel();
        assert!(walk_for(Duration::ZERO, &mut builder(&d), &d, &opts, &p));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_biggest_files_show_the_name_that_counts() {
        // Read in this order, the counting name is the last to come, and among
        // files of one size the first by path is.
        let root = PathBuf::from("/r");
        let file = |p: &str| FileEntry {
            path: root.join(p),
            size: 9,
            logical_size: 9,
            counted: true,
        };
        let known = |by_link| crate::names::Known {
            id: (1, 7),
            by_link,
        };
        let mut b = builder(&root);
        b.add(Batch {
            subdirs: ["z", "m", "a"].map(|d| root.join(d)).into(),
            files: vec![file("n.bin")],
            known: vec![None],
            ..Batch::new(root.clone())
        });
        for (dir, name, known) in [
            ("z", "z/3.bin", Some(known(false))),
            ("m", "m/2.bin", Some(known(false))),
            ("a", "a/1.bin", Some(known(true))),
        ] {
            b.add(Batch {
                files: vec![file(name)],
                known: vec![known],
                ..Batch::new(root.join(dir))
            });
        }
        let tree = b.finish(false);
        let listed = |top| -> Vec<(PathBuf, bool)> {
            let files = tree.root_report(top).top_files.into_iter();
            files.map(|f| (f.path, f.counted)).collect()
        };
        let all = [
            ("m/2.bin", true),
            ("n.bin", true),
            ("a/1.bin", false),
            ("z/3.bin", false),
        ];
        let all = all.map(|(p, c)| (root.join(p), c));
        for top in 1..=4 {
            assert_eq!(listed(top), all[..top]);
        }
    }

    #[test]
    fn a_name_removed_leaves_the_file_to_the_next() {
        let (d, big, own) = with_names("namegone");
        let total = |t: &ScanTree| {
            let r = t.root_report(0);
            (r.total_size, r.total_files)
        };
        // Each time as a scan after it would have it.
        let check = |t: &ScanTree| {
            let new = scanned(&d);
            assert_eq!(total(t), total(&new));
            for dir in ["a", "b", "b/x"] {
                let figures = |t: &ScanTree| {
                    t.report(&d.join(dir), 9)
                        .map(|r| (r.total_size, r.total_files, r.top_files))
                };
                assert_eq!(figures(t), figures(&new), "{dir}");
            }
        };
        let mut tree = scanned(&d);
        let mut remove = |path: &str, dir: bool| {
            let p = d.join(path);
            if dir {
                std::fs::remove_dir_all(&p).unwrap();
            } else {
                std::fs::remove_file(&p).unwrap();
            }
            assert!(tree.remove(&p));
            check(&tree);
            total(&tree)
        };
        // A further name, then the folder of the one that counts, then the last.
        assert_eq!(remove("b/again.bin", false), (big + own, 2));
        assert_eq!(remove("a", true), (big + own, 2));
        assert_eq!(remove("b/x", true), (own, 1));
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_folder_removed_with_two_names_leaves_the_third() {
        let (d, big, own) = with_names("twogone");
        let mut tree = scanned(&d);
        std::fs::hard_link(d.join("a/big.bin"), d.join("c.bin")).unwrap();
        let mut with_c = scanned(&d);
        std::fs::remove_dir_all(d.join("b")).unwrap();
        assert!(tree.remove(&d.join("b")) && with_c.remove(&d.join("b")));
        assert_eq!(tree.root_report(0).total_size, big);
        std::fs::remove_dir_all(d.join("a")).unwrap();
        assert!(tree.remove(&d.join("a")) && with_c.remove(&d.join("a")));
        assert_eq!(tree.root_report(0).total_size, 0);
        let r = with_c.root_report(9);
        assert_eq!((r.total_size, r.root_files_count), (big, 1));
        assert!(r.top_files[0].counted && own > 0);
        std::fs::remove_dir_all(&d).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_followed_link_counts_what_it_leads_to_once() {
        use std::os::unix::fs::symlink;
        let d = tmpdir("followed");
        let away = tmpdir("followed-away");
        write(&d.join("z/real/big.bin"), &[7u8; 300_000]);
        write(&away.join("dir/sub/far.bin"), &[7u8; 100_000]);
        // Before what they lead to, by path: a folder, a file, the root itself.
        symlink(d.join("z/real"), d.join("a-dir")).unwrap();
        symlink(d.join("z/real/big.bin"), d.join("a-file.bin")).unwrap();
        symlink(&d, d.join("a-root")).unwrap();
        // Two ways to a folder outside, one of them to a part of it.
        symlink(away.join("dir"), d.join("m-whole")).unwrap();
        symlink(away.join("dir/sub"), d.join("k-part")).unwrap();
        symlink(away.join("dir/sub/far.bin"), d.join("n-far.bin")).unwrap();
        let opts = Options {
            follow_symlinks: true,
            ..Options::default()
        };
        let first = ScanTree::build(&d, &opts, &Progress::default());
        let r = first.root_report(20);
        assert_eq!(r.total_files, 2, "{:?}", r.top_files);
        let folder = |n: &str| r.children.iter().find(|c| c.path == d.join(n));
        let count = |n: &str| folder(n).map(|c| c.file_count);
        // What is really there counts where it is; behind links the first counts.
        assert_eq!((count("z"), count("a-dir")), (Some(1), None));
        assert_eq!((count("k-part"), count("m-whole")), (Some(1), Some(0)));
        assert_eq!((r.root_files_count, r.other_names), (0, 2));
        for link in ["a-dir", "a-root", "m-whole/sub"] {
            assert!(first.others.contains(&d.join(link)), "{link} is listed");
        }
        for _ in 0..20 {
            let again = ScanTree::build(&d, &opts, &Progress::default());
            assert_eq!(again.root_report(20).children, r.children);
            assert_eq!(again.root_report(20).top_files, r.top_files);
        }
        // The file gone, a link to it counts nothing.
        let mut tree = first;
        assert!(tree.remove(&d.join("z")));
        assert_eq!(tree.root_report(0).total_files, 1);
        for d in [d, away] {
            std::fs::remove_dir_all(&d).ok();
        }
    }

    #[test]
    fn a_snapshot_keeps_which_name_counts() {
        let (d, big, own) = with_names("snapnames");
        let tree = scanned(&d);
        let file = d.join("kept.dgs");
        crate::Snapshot::capture(&tree).save(&file).unwrap();
        let snap = crate::Snapshot::load(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!((snap.total_size, snap.total_files), (big + own, 2));
        let mut back = snap.to_tree().unwrap();
        assert_eq!(back.root_report(9).children, tree.root_report(9).children);
        let names = |t: &ScanTree| -> Vec<(PathBuf, bool)> {
            let files = t.root_report(9).top_files.into_iter();
            files.map(|f| (f.path, f.counted)).collect()
        };
        assert_eq!(names(&back), names(&tree));
        // It still knows which names are one file.
        assert!(back.remove(&d.join("a")));
        assert_eq!(back.root_report(0).total_size, big + own);
        // An unchanged folder has not changed.
        let again = crate::Snapshot::capture(&scanned(&d));
        assert!(crate::diff(&snap, &again, &d).unwrap().is_unchanged());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_snapshot_from_before_shows_no_change_by_the_counting() {
        let (d, big, own) = with_names("before");
        let new = crate::Snapshot::capture(&scanned(&d));
        // As 0.13 wrote it: each name counted, no mark.
        let old = {
            let mut t = scanned(&d);
            count_each_name(&mut t);
            crate::Snapshot::capture(&t).without_names()
        };
        assert_eq!((old.total_size, old.total_files), (3 * big + own, 4));
        for (a, b) in [(&old, &new), (&new, &old)] {
            for at in ["", "a", "b", "b/x"] {
                let at = if at.is_empty() { d.clone() } else { d.join(at) };
                let r = crate::diff(a, b, &at).unwrap();
                assert!(r.is_unchanged(), "{r:?}");
                assert!(r.each_name_counted);
            }
            let r = crate::diff(a, b, &d).unwrap();
            assert_eq!((r.old_size, r.new_size), (3 * big + own, 3 * big + own));
        }
        assert!(!crate::diff(&new, &new, &d).unwrap().each_name_counted);
        // What did change is still seen, and nothing else.
        std::fs::remove_file(d.join("b/again.bin")).unwrap();
        write(&d.join("b/new.bin"), &[1u8; 50_000]);
        let later = crate::Snapshot::capture(&scanned(&d));
        let r = crate::diff(&old, &later, &d).unwrap();
        assert_eq!((r.new_files_count, r.removed_files_count), (1, 1));
        assert_eq!(r.changed_files_count, 0);
        assert_eq!(r.removed_files_list[0].path, d.join("b/again.bin"));
        // Of the new counting alone: that name is gone, and took no space with it.
        let r = crate::diff(&new, &later, &d).unwrap();
        assert_eq!((r.new_files_count, r.removed_files_count), (1, 1));
        assert_eq!(
            (r.removed_files_bytes, r.removed_files_bytes_again),
            (big, big)
        );
        assert!(!r.removed_files_list[0].counted && r.new_files_list[0].counted);
        assert_eq!(r.delta as u64, r.new_files_bytes);
        std::fs::remove_dir_all(&d).ok();
    }

    /// The file lies where it lay, whatever other names it gets or loses.
    #[test]
    fn a_name_more_or_less_is_no_file_gone() {
        let d = tmpdir("nameless");
        write(&d.join("m/film.bin"), &[7u8; 300_000]);
        write(&d.join("m/own.bin"), &[7u8; 50_000]);
        std::fs::create_dir_all(d.join("z")).unwrap();
        std::fs::create_dir_all(d.join("a")).unwrap();
        let take = || crate::Snapshot::capture(&scanned(&d));
        let alone = take();
        std::fs::hard_link(d.join("m/film.bin"), d.join("z/film2.bin")).unwrap();
        let two = take();
        // One that comes first by path, and counts from now on.
        std::fs::hard_link(d.join("m/film.bin"), d.join("a/link.bin")).unwrap();
        let three = take();
        // The one that counted at first goes.
        std::fs::remove_file(d.join("m/film.bin")).unwrap();
        let moved = take();
        let names = |list: &[crate::FileDelta]| -> Vec<(PathBuf, bool)> {
            list.iter().map(|f| (f.path.clone(), f.counted)).collect()
        };
        let (film, film2, link) = ("m/film.bin", "z/film2.bin", "a/link.bin");
        for (old, new, added, gone) in [
            (&alone, &two, vec![film2], vec![]),
            (&two, &three, vec![link], vec![]),
            (&alone, &three, vec![link, film2], vec![]),
            (&three, &moved, vec![], vec![film]),
            (&two, &moved, vec![link], vec![film]),
        ] {
            for (old, new, added, gone) in [(old, new, &added, &gone), (new, old, &gone, &added)] {
                for at in ["", "a", "m", "z"] {
                    let at = if at.is_empty() { d.clone() } else { d.join(at) };
                    let r = crate::diff(old, new, &at).unwrap();
                    let said = format!("{added:?} {gone:?} at {}: {r:?}", at.display());
                    // No space came or went, in no folder.
                    assert_eq!((r.delta, r.files_delta), (0, 0), "{said}");
                    assert!(r.grown.is_empty() && r.shrunk.is_empty(), "{said}");
                    assert_eq!(r.changed_files_count, 0, "{said}");
                    // The names alone, each where it is, and said to be only that.
                    let here = |all: &[&str]| -> Vec<(PathBuf, bool)> {
                        let all = all.iter().map(|p| d.join(p));
                        all.filter(|p| p.starts_with(&at))
                            .map(|p| (p, false))
                            .collect()
                    };
                    assert_eq!(names(&r.new_files_list), here(added), "{said}");
                    assert_eq!(names(&r.removed_files_list), here(gone), "{said}");
                    assert_eq!(r.new_files_bytes, r.new_files_bytes_again, "{said}");
                    assert_eq!(r.removed_files_bytes, r.removed_files_bytes_again, "{said}");
                }
            }
        }
        // The last names gone, the file is.
        std::fs::remove_file(d.join("a/link.bin")).unwrap();
        std::fs::remove_file(d.join("z/film2.bin")).unwrap();
        let r = crate::diff(&moved, &take(), &d).unwrap();
        assert_eq!(
            names(&r.removed_files_list),
            [(d.join(link), true), (d.join(film2), false)]
        );
        assert_eq!(
            r.delta,
            -((r.removed_files_bytes - r.removed_files_bytes_again) as i64)
        );
        assert_eq!(r.files_delta, -1);
        std::fs::remove_dir_all(&d).ok();
    }

    /// A file that grew did so once, however many names say so.
    #[test]
    fn a_file_with_several_names_grows_once() {
        let d = tmpdir("grows");
        write(&d.join("m/film.bin"), &[7u8; 300_000]);
        write(&d.join("z/own.bin"), &[7u8; 50_000]);
        std::fs::hard_link(d.join("m/film.bin"), d.join("z/film2.bin")).unwrap();
        let take = || crate::Snapshot::capture(&scanned(&d));
        let before = take();
        write(&d.join("m/film.bin"), &[7u8; 700_000]);
        write(&d.join("z/own.bin"), &[7u8; 150_000]);
        let after = take();
        // The same with one more name, first by path: compared where both have it.
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::hard_link(d.join("m/film.bin"), d.join("a/link.bin")).unwrap();
        let linked = take();
        for new in [&after, &linked] {
            for (old, new) in [(&before, new), (new, &before)] {
                for (at, names) in [("", 3), ("m", 1), ("z", 2)] {
                    let at = if at.is_empty() { d.clone() } else { d.join(at) };
                    let r = crate::diff(old, new, &at).unwrap();
                    let said = format!("at {}: {r:?}", at.display());
                    assert_eq!(r.changed_files_count, names, "{said}");
                    for f in &r.changed_files_list {
                        let only_a_name = f.path == d.join("z/film2.bin");
                        assert_eq!(f.counted, !only_a_name, "{said}");
                    }
                    // What the files say is what the folder says.
                    let once = r.changed_files_delta - r.changed_files_delta_again;
                    assert_eq!(once, r.delta, "{said}");
                    assert!(r.delta != 0, "{said}");
                }
            }
        }
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_empty_snapshot_of_format_1_against_a_new_one() {
        let (d, big, own) = with_names("format1");
        let new = crate::Snapshot::capture(&scanned(&d));
        let file = d.join("empty.json");
        let root = serde_json::to_string(&d).unwrap();
        let text = format!(
            r#"{{"format":1,"taken_at":0,"root":{root},"total_size":0,"total_files":0,"total_dirs":0,"dirs":[]}}"#
        );
        std::fs::write(&file, text).unwrap();
        let old = crate::Snapshot::load(&file).unwrap();
        let r = crate::diff(&old, &new, &d).unwrap();
        assert_eq!((r.old_size, r.old_files, r.files_compared), (0, 0, false));
        // It has no file that could be counted one way or the other.
        assert_eq!((r.new_size, r.new_files), (big + own, 2));
        assert_eq!(r.added.len(), 2);
        assert!(!r.each_name_counted && r.removed.is_empty() && r.shrunk.is_empty());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_folder_left_out_is_named_and_no_gap() {
        // As the walk hands it over: a network drive in a folder of its own.
        let root = PathBuf::from("/r");
        let nas = root.join("mnt/nas");
        let reason = Reason::Network;
        let file = FileEntry {
            path: root.join("a.bin"),
            size: 5,
            logical_size: 5,
            counted: true,
        };
        let build = |entered: bool| {
            let mut b = builder(&root);
            b.add(Batch {
                files: vec![file.clone()],
                known: vec![None],
                subdirs: vec![root.join("mnt")],
                ..Batch::new(root.clone())
            });
            let not_entered = NotEntered {
                path: nas.clone(),
                reason,
            };
            b.add(Batch {
                subdirs: vec![nas.clone()],
                not_entered: if entered { vec![] } else { vec![not_entered] },
                ..Batch::new(root.join("mnt"))
            });
            if entered {
                b.add(Batch {
                    files: vec![FileEntry {
                        path: nas.join("big.iso"),
                        size: 1000,
                        logical_size: 1000,
                        counted: true,
                    }],
                    known: vec![None],
                    ..Batch::new(nas.clone())
                });
            }
            b.finish(false)
        };
        let mut tree = build(false);
        let snap = crate::Snapshot::capture(&tree);
        let back = snap.to_tree().unwrap();
        for t in [&tree, &back] {
            let r = t.root_report(10);
            assert!(r.complete && t.complete(), "it is no gap in the scan");
            assert_eq!((r.total_size, r.total_dirs), (5, 2));
            assert_eq!(r.not_entered.len(), 1);
            let mnt = t.report(&root.join("mnt"), 10).unwrap();
            let shown = &mnt.children[0];
            assert!(!shown.complete, "never shown as empty");
            assert_eq!(shown.not_measured, Some(reason));
            assert_eq!(mnt.not_entered[0].path, nas);
        }

        // Against a scan that did go in: the drive is left out of both.
        let old = crate::Snapshot::capture(&build(true));
        for (a, b) in [(&old, &snap), (&snap, &old), (&snap, &snap)] {
            for at in [&root, &root.join("mnt")] {
                let d = crate::diff(a, b, at).unwrap();
                assert!(d.is_unchanged(), "{d:?}");
                assert_eq!(d.old_size, if *at == root { 5 } else { 0 });
            }
        }

        assert!(tree.remove(&root.join("mnt")));
        assert!(tree.complete() && tree.root_report(1).not_entered.is_empty());
    }

    #[test]
    fn cancelled_walk_is_flagged() {
        let d = tmpdir("cancel");
        write(&d.join("a/1.bin"), &[0u8; 10]);
        let p = Progress::default();
        p.cancel();
        let tree = ScanTree::build(&d, &Options::default(), &p);
        assert!(tree.cancelled());
        let r = tree.root_report(10);
        assert!(r.cancelled);
        assert!(!r.complete && !tree.complete());
        assert_eq!(r.total_files, 0);
        let ok = ScanTree::build(&d, &Options::default(), &Progress::default());
        assert!(!ok.root_report(10).cancelled);
        assert!(ok.complete() && ok.root_report(10).complete);
        assert_eq!(ok.root_report(10).total_files, 1);
        assert_eq!(logical_total(&d), 10);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn batches_in_any_order_build_one_tree() {
        // The walk hands over directories in whatever order its threads finish:
        // a deep batch first creates its missing ancestors, and the parents'
        // own batches later must not create them a second time.
        let root = PathBuf::from("/r");
        let batch = |dir: &str, subdirs: &[&str], files: &[(&str, u64)]| Batch {
            dir: PathBuf::from(dir),
            files: files
                .iter()
                .map(|&(p, size)| FileEntry {
                    path: PathBuf::from(p),
                    size,
                    logical_size: size,
                    counted: true,
                })
                .collect(),
            modified: vec![0; files.len()],
            known: vec![None; files.len()],
            subdirs: subdirs.iter().map(PathBuf::from).collect(),
            ..Batch::new(PathBuf::new())
        };
        let mut b = builder(&root);
        b.add(batch("/r/p/q", &[], &[("/r/p/q/a.TXT", 5)]));
        b.add(batch("/r", &["/r/p", "/r/z"], &[("/r/top.bin", 1)]));
        b.add(batch("/r/p", &["/r/p/q"], &[("/r/p/b.txt", 2)]));
        b.add(batch("/r/z", &[], &[]));
        let tree = b.finish(false);

        assert_eq!(tree.nodes.len(), 4, "no node created twice");
        assert!(tree.complete(), "every folder got its batch");
        let r = tree.root_report(10);
        assert_eq!(r.total_size, 8);
        assert_eq!(r.total_files, 3);
        assert_eq!(r.total_dirs, 3);
        assert_eq!(r.children[0].path, root.join("p"));
        assert_eq!(r.children[0].size, 7);
        let q = tree.report(&root.join("p").join("q"), 10).unwrap();
        assert_eq!(q.top_files[0].path, root.join("p").join("q").join("a.TXT"));
        // Extensions are folded to lower case.
        let s = tree.file_stats(&root).unwrap();
        assert_eq!(s.extensions[0].ext, "txt");
        assert_eq!(s.extensions[0].count, 2);
    }
}
