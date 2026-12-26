//! Scanning an NTFS volume by reading its Master File Table directly.
//!
//! Listing a directory costs Windows an open, a query and a close; on a system
//! drive with millions of folders that — not the disk — is the limit. Every
//! file and folder of an NTFS volume is one 1 KB record in the MFT, so reading
//! that table sequentially in big blocks (and parsing the records in parallel)
//! yields the whole tree in a few seconds. It needs administrator rights (the
//! volume itself is opened) and works on local NTFS volumes only; callers fall
//! back to the directory walk otherwise.
//!
//! What is counted matches the walk: the unnamed data stream of each file
//! (logical size, or the allocated size for sparse / compressed / cloud files),
//! one entry per hard link (and which are one file), symbolic links and junctions named and not
//! followed, NTFS metafiles (`$MFT`, `$Extend`, …) left out.

use std::collections::HashMap;
use std::ffi::{c_void, OsString};
use std::fs::File;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::Ordering;
use std::time::Duration;

use rayon::prelude::*;

use crate::ignore::Rules;
use crate::names::Known;
use crate::pages::Pages;
use crate::walk::Batch;
use crate::{FileEntry, Options, Progress};

/// Record number of the volume's root directory.
const ROOT: u64 = 5;
/// Records below this are NTFS metafiles (except the root).
const FIRST_USER_RECORD: u64 = 24;
/// Bytes read from the volume per request.
const CHUNK: u64 = 8 << 20;

const ATTR_STANDARD_INFORMATION: u32 = 0x10;
const ATTR_FILE_NAME: u32 = 0x30;
const ATTR_DATA: u32 = 0x80;
const ATTR_REPARSE_POINT: u32 = 0xC0;
const ATTR_END: u32 = 0xFFFF_FFFF;

/// Flags of a data stream whose size on disk is not its length.
const COMPRESSED_OR_SPARSE: u16 = 0x0001 | 0x8000;
/// The bit of a reparse tag that says: this stands for something elsewhere.
const NAME_SURROGATE: u32 = 0x2000_0000;
/// The tag of a file that Windows keeps compressed (CompactOS, `compact /exe`), and the
/// name of the stream that holds what it is then.
const PACKED: u32 = 0x8000_0017;
const PACKED_STREAM: &str = "WofCompressedData";

/// How a folder is best read, where both ways can be taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pays {
    /// Folder by folder.
    Folders,
    /// By the table.
    Table,
    /// Folder by folder, and by the table once that has taken so long: then it takes
    /// about twice as long as the better way at most, whatever is in the folder and
    /// whether it was read before.
    TableAfter(Duration),
}

/// Which way pays for `root`, where [`Options::mft_where_it_pays`] asks.
pub(crate) fn pays(root: &Path, opts: &Options) -> Pays {
    if opts.mft || !opts.mft_where_it_pays || opts.follow_symlinks {
        return Pays::Folders;
    }
    let Ok(at) = std::path::absolute(root) else {
        return Pays::Folders;
    };
    // Only an administrator is told, and only of NTFS.
    let Some(records) = drive_letter(&at).and_then(records) else {
        return Pays::Folders;
    };
    if opts.max_depth.is_some() {
        // How much lies so far up nobody knows.
        return way(false, None, records);
    }
    let whole = at.parent().is_none();
    let known = || crate::drives::files_known(&crate::data_dir()?, &at);
    way(whole, if whole { None } else { known() }, records)
}

/// The same for a `whole` drive, or a folder of so many `files`, on a drive whose table
/// has so many `records`.
fn way(whole: bool, files: Option<u64>, records: u64) -> Pays {
    /// The table is read as a whole. A folder with a sixteenth of it takes about as long
    /// folder by folder where it was read before, and else many times as long.
    const PART: u64 = 16;
    /// What reading the table takes, as measured on GitHub's machines.
    const FIRST: Duration = Duration::from_millis(300);
    const EACH: Duration = Duration::from_nanos(3000);
    if whole || files.is_some_and(|f| f.saturating_mul(PART) >= records) {
        return Pays::Table;
    }
    let records = u32::try_from(records).unwrap_or(u32::MAX);
    Pays::TableAfter(FIRST + EACH.saturating_mul(records))
}

/// How many records the table of this drive has. Asked, and not read: the first reading
/// from a drive can take a second where much was written to it.
fn records(letter: char) -> Option<u64> {
    #[link(name = "kernel32")]
    extern "system" {
        fn DeviceIoControl(
            device: *mut c_void,
            code: u32,
            input: *const c_void,
            input_len: u32,
            output: *mut c_void,
            output_len: u32,
            returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }
    const GET_NTFS_VOLUME_DATA: u32 = 0x0009_0064;
    let volume = open_volume(letter).ok()?;
    // NTFS_VOLUME_DATA_BUFFER
    let mut data = [0u64; 12];
    let mut got = 0u32;
    // SAFETY: an open handle, and a buffer as long as said.
    let done = unsafe {
        DeviceIoControl(
            volume.as_raw_handle().cast(),
            GET_NTFS_VOLUME_DATA,
            std::ptr::null(),
            0,
            data.as_mut_ptr().cast(),
            std::mem::size_of_val(&data) as u32,
            &mut got,
            std::ptr::null_mut(),
        )
    };
    // The length of a record in bytes, and of all of the table that is in use.
    let (record, table) = (data[6] & 0xFFFF_FFFF, data[7]);
    (done != 0 && got as usize >= 64 && record > 0).then(|| table / record)
}

/// The same for the drive that `path` lies on.
#[cfg(test)]
pub(crate) fn records_of(path: &Path) -> Option<u64> {
    drive_letter(path).and_then(records)
}

/// The volume itself, which only an administrator can open. It stays usable.
fn open_volume(letter: char) -> std::io::Result<File> {
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(7) // read | write | delete
        .open(format!(r"\\.\{letter}:"))
}

/// Why the MFT could not be used.
#[derive(Debug)]
pub(crate) enum MftError {
    /// Not a local drive letter path.
    NotADrive,
    /// The volume could not be opened (usually: not running as administrator).
    Open(std::io::Error),
    /// Not NTFS, or the table could not be understood.
    NotNtfs(&'static str),
    Io(std::io::Error),
}

impl std::fmt::Display for MftError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MftError::NotADrive => write!(f, "not a local drive"),
            MftError::Open(e) => write!(
                f,
                "cannot open the volume, administrator rights needed ({e})"
            ),
            MftError::NotNtfs(why) => write!(f, "{why}"),
            MftError::Io(e) => write!(f, "read error: {e}"),
        }
    }
}

impl From<std::io::Error> for MftError {
    fn from(e: std::io::Error) -> Self {
        MftError::Io(e)
    }
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn u64_at(b: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?))
}

/// The drive letter of `root` (`C:\Users` -> `C`).
fn drive_letter(root: &Path) -> Option<char> {
    match root.components().next()? {
        Component::Prefix(p) => match p.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => Some(d as char),
            _ => None,
        },
        _ => None,
    }
}

/// Geometry from the NTFS boot sector.
struct Geometry {
    cluster: u64,
    record: u64,
    mft_lcn: u64,
}

fn geometry(boot: &[u8]) -> Result<Geometry, MftError> {
    if boot.get(3..11) != Some(b"NTFS    ") {
        return Err(MftError::NotNtfs("not an NTFS volume"));
    }
    let sector = u64::from(u16_at(boot, 0x0B).unwrap_or(0));
    let per_cluster = u64::from(boot[0x0D]);
    let cluster = sector * per_cluster;
    let mft_lcn = u64_at(boot, 0x30).unwrap_or(0);
    let raw = boot[0x40] as i8;
    let record = if raw < 0 {
        1u64 << (-raw as u32)
    } else {
        raw as u64 * cluster
    };
    if cluster == 0 || !(512..=65536).contains(&record) || mft_lcn == 0 {
        return Err(MftError::NotNtfs("unexpected boot sector"));
    }
    Ok(Geometry {
        cluster,
        record,
        mft_lcn,
    })
}

/// Undo the update-sequence protection of one record in place. `false` if
/// the record is torn or not a FILE record.
fn fixup(rec: &mut [u8]) -> bool {
    if rec.get(0..4) != Some(b"FILE") {
        return false;
    }
    let (Some(off), Some(count)) = (u16_at(rec, 4), u16_at(rec, 6)) else {
        return false;
    };
    let (off, count) = (off as usize, count as usize);
    let Some(usn) = u16_at(rec, off) else {
        return false;
    };
    for i in 1..count {
        let end = i * 512;
        if end > rec.len() || u16_at(rec, end - 2) != Some(usn) {
            return false;
        }
        let Some(fix) = u16_at(rec, off + 2 * i) else {
            return false;
        };
        rec[end - 2..end].copy_from_slice(&fix.to_le_bytes());
    }
    true
}

/// One attribute of a record.
struct Attr<'a> {
    kind: u32,
    named: bool,
    flags: u16,
    /// Resident value, or `None` for a non-resident attribute.
    value: Option<&'a [u8]>,
    /// Whole attribute (for non-resident fields).
    raw: &'a [u8],
}

fn attrs(rec: &[u8]) -> impl Iterator<Item = Attr<'_>> {
    let mut off = u16_at(rec, 0x14).map_or(usize::MAX, usize::from);
    let used = u32_at(rec, 0x18).map_or(0, |u| u as usize).min(rec.len());
    std::iter::from_fn(move || {
        let kind = u32_at(rec, off)?;
        if kind == ATTR_END || off >= used {
            return None;
        }
        let len = u32_at(rec, off + 4)? as usize;
        if len < 0x18 || off + len > used {
            return None;
        }
        let raw = &rec[off..off + len];
        off += len;
        let non_resident = raw[8] != 0;
        let value = if non_resident {
            None
        } else {
            let vlen = u32_at(raw, 0x10)? as usize;
            let voff = u16_at(raw, 0x14)? as usize;
            Some(raw.get(voff..voff + vlen)?)
        };
        Some(Attr {
            kind,
            named: raw[9] != 0,
            flags: u16_at(raw, 0x0C)?,
            value,
            raw,
        })
    })
}

/// Data runs of a non-resident attribute as (first cluster, cluster count).
fn runs(raw: &[u8]) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    let Some(mut p) = u16_at(raw, 0x20).map(usize::from) else {
        return out;
    };
    let mut lcn: i64 = 0;
    while let Some(&head) = raw.get(p) {
        if head == 0 {
            break;
        }
        let (len_size, off_size) = ((head & 0x0F) as usize, (head >> 4) as usize);
        let Some(bytes) = raw.get(p + 1..p + 1 + len_size + off_size) else {
            break;
        };
        let mut length = 0u64;
        for (i, b) in bytes[..len_size].iter().enumerate() {
            length |= u64::from(*b) << (8 * i);
        }
        if off_size > 0 {
            let mut delta = 0i64;
            for (i, b) in bytes[len_size..].iter().enumerate() {
                delta |= i64::from(*b) << (8 * i);
            }
            // Sign-extend the delta.
            let shift = 64 - 8 * off_size as u32;
            delta = (delta << shift) >> shift;
            lcn += delta;
            out.push((lcn as u64, length));
        } // a run without offset is sparse: not part of the table
        p += 1 + len_size + off_size;
    }
    out
}

/// What one record (or an extension record of it) contributes.
#[derive(Default)]
struct Rec {
    /// Base record this belongs to (itself for a base record).
    base: u64,
    is_dir: bool,
    /// How often the record was used: Windows says it above the file's number.
    used: u16,
    /// (parent record, name) per non-DOS file name — several for hard links.
    names: Vec<(u64, OsString)>,
    /// The short aliases (8.3) of those, only where this record has no other
    /// name: the long one can stand in another record of the same file.
    short: Vec<(u64, OsString)>,
    modified: u64,
    /// A symbolic link, junction or other name surrogate: never followed.
    surrogate: bool,
    /// Any reparse point (cloud placeholders included).
    reparse: bool,
    /// The cluster that holds what the reparse point is, where that is too long
    /// for the record: a junction to a long path. See [`read_tags`].
    tag_at: Option<u64>,
    /// From the unnamed data stream's first extent: (on-disk, logical) size.
    data: Option<(u64, u64)>,
    /// The tag of a file that Windows keeps compressed.
    packed: bool,
    /// What is set aside for its compressed stream.
    packed_size: Option<u64>,
}

/// Parse one fixed-up record.
fn parse(index: u64, rec: &[u8]) -> Option<Rec> {
    let flags = u16_at(rec, 0x16)?;
    if flags & 1 == 0 {
        return None; // not in use
    }
    let base = u64_at(rec, 0x20)? & 0xFFFF_FFFF_FFFF;
    let mut r = Rec {
        base: if base == 0 { index } else { base },
        is_dir: flags & 2 != 0,
        used: u16_at(rec, 0x10)?,
        ..Rec::default()
    };
    let mut dos_names: Vec<(u64, OsString)> = Vec::new();
    let mut units: Vec<u16> = Vec::new();
    for a in attrs(rec) {
        match a.kind {
            ATTR_STANDARD_INFORMATION => {
                if let Some(v) = a.value {
                    // FILETIME (100 ns since 1601) -> ns since 1970.
                    let ft = u64_at(v, 0x08).unwrap_or(0);
                    r.modified = ft
                        .saturating_sub(116_444_736_000_000_000)
                        .saturating_mul(100);
                }
            }
            ATTR_FILE_NAME => {
                let Some(v) = a.value else { continue };
                let parent = u64_at(v, 0)? & 0xFFFF_FFFF_FFFF;
                let len = *v.get(0x40)? as usize;
                let space = *v.get(0x41)?;
                units.clear();
                units.extend(
                    v.get(0x42..0x42 + 2 * len)?
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]])),
                );
                let name = OsString::from_wide(&units);
                if space == 2 {
                    dos_names.push((parent, name)); // 8.3 alias of a long name
                } else {
                    r.names.push((parent, name));
                }
            }
            ATTR_DATA if !a.named => {
                let size = match a.value {
                    Some(v) => Some((v.len() as u64, v.len() as u64)),
                    // Sizes are only valid in the extent starting at VCN 0.
                    None if u64_at(a.raw, 0x10) == Some(0) => {
                        let logical = u64_at(a.raw, 0x30)?;
                        // Like the walk reports it: the length, and for a
                        // compressed or sparse file what is set aside for it,
                        // which Windows never says to be more than the length.
                        // The stream itself tells which it is. The file's
                        // attributes do not: they may stand in another record,
                        // and one of them means something else on the disk
                        // (extended attributes) than in a listing (cloud).
                        let on_disk = if a.flags & COMPRESSED_OR_SPARSE != 0 {
                            u64_at(a.raw, 0x40)?.min(logical)
                        } else {
                            logical
                        };
                        Some((on_disk, logical))
                    }
                    None => None,
                };
                if size.is_some() {
                    r.data = size;
                }
            }
            // Only in its first extent, as above. One so small that it lies in the
            // record is left to Windows.
            ATTR_DATA if a.value.is_none() && u64_at(a.raw, 0x10) == Some(0) => {
                if is_named(a.raw, PACKED_STREAM) {
                    let sparse = a.flags & COMPRESSED_OR_SPARSE != 0;
                    r.packed_size = u64_at(a.raw, if sparse { 0x40 } else { 0x28 });
                }
            }
            ATTR_REPARSE_POINT => {
                r.reparse = true;
                match a.value {
                    Some(v) => {
                        r.surrogate = is_surrogate(v);
                        r.packed = u32_at(v, 0) == Some(PACKED);
                    }
                    None => r.tag_at = runs(a.raw).first().map(|run| run.0),
                }
            }
            _ => {}
        }
    }
    if r.names.is_empty() {
        r.short = dos_names;
    }
    Some(r)
}

/// Whether the attribute `raw` has this name.
fn is_named(raw: &[u8], name: &str) -> bool {
    let (Some(&long), Some(at)) = (raw.get(9), u16_at(raw, 0x0A)) else {
        return false;
    };
    let (at, long) = (usize::from(at), usize::from(long) * 2);
    let own = raw.get(at..at + long).unwrap_or_default();
    own.len() == name.len() * 2
        && own
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .eq(name.encode_utf16())
}

/// Whether a reparse point of this content is a symlink, a junction or the like.
fn is_surrogate(content: &[u8]) -> bool {
    u32_at(content, 0).is_some_and(|tag| tag & NAME_SURROGATE != 0)
}

/// Fill `buf` from the volume; what was there to be read.
fn read_at(volume: &File, buf: &mut [u8], from: u64) -> std::io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        let n = volume.seek_read(&mut buf[got..], from + got as u64)?;
        if n == 0 {
            break;
        }
        got += n;
    }
    Ok(got)
}

/// Look up on the volume what those reparse points are whose record has no room
/// for it. Taken for a cloud folder, a junction would be followed, and all that
/// is behind it counted here once more.
fn read_tags(volumes: &[File], cluster: u64, mut records: Vec<&mut Rec>) -> std::io::Result<()> {
    /// Read in one go with the one before where no more than this lies between:
    /// a package manager makes many of them at once, side by side.
    const GAP: u64 = 64 << 10;
    const AT_ONCE: usize = 256;
    let gap = (GAP / cluster).max(1);
    let place = |r: &Rec| r.tag_at.unwrap_or(0);
    records.sort_unstable_by_key(|r| place(r));
    let groups: Vec<_> = records
        .chunk_by_mut(|a, b| place(b) - place(a) <= gap)
        .flat_map(|near| near.chunks_mut(AT_ONCE))
        .collect();
    groups
        .into_par_iter()
        .enumerate()
        .try_for_each(|(i, group)| {
            let first = place(group[0]);
            let last = place(group[group.len() - 1]);
            let mut buf = Pages::new(((last - first + 1) * cluster) as usize);
            let buf = &mut *buf;
            let got = read_at(&volumes[i % volumes.len()], buf, first * cluster)?;
            for r in group {
                let at = ((place(r) - first) * cluster) as usize;
                r.surrogate = buf[..got].get(at..).is_some_and(is_surrogate);
            }
            Ok(())
        })
}

/// A merged base record.
struct Node {
    is_dir: bool,
    used: u16,
    names: Vec<(u64, OsString)>,
    modified: u64,
    surrogate: bool,
    /// A reparse point that is not a link — a cloud placeholder (OneDrive …):
    /// only its filter driver knows what is stored locally.
    cloud: bool,
    /// (on-disk, logical) size of the unnamed data stream.
    size: (u64, u64),
}

/// Prints phase timings to stderr when `DISKGHOST_TRACE` is set.
struct Trace(Option<std::time::Instant>);

impl Trace {
    fn new() -> Trace {
        Trace(std::env::var_os("DISKGHOST_TRACE").map(|_| std::time::Instant::now()))
    }
    fn mark(&mut self, what: &str) {
        if let Some(t) = self.0 {
            eprintln!(
                "mft: {what:<28} {:>8.0} ms",
                t.elapsed().as_secs_f64() * 1000.0
            );
            self.0 = Some(std::time::Instant::now());
        }
    }
}

/// Volume handles read from in parallel: synchronous reads on one handle are
/// served one after another, so each reader thread gets its own.
const HANDLES: usize = 4;

/// Read and parse the whole MFT of the volume holding `root`; the result is
/// indexed by record number.
fn read_table(
    root: &Path,
    threads: Option<usize>,
    progress: &Progress,
    trace: &mut Trace,
) -> Result<Vec<Option<Node>>, MftError> {
    let letter = drive_letter(root).ok_or(MftError::NotADrive)?;
    // Buffered on purpose: reading without the cache was measured to be no
    // faster the first time, and through it a repeated scan comes from RAM.
    let open = || open_volume(letter).map_err(MftError::Open);
    let volume = open()?;
    trace.mark("open volume");

    // The first reading by a handle takes its time where much was written: Windows brings
    // the drive up to date before. So the table is that of now, without asking for it.
    let mut boot = Pages::new(4096);
    volume.seek_read(&mut boot, 0)?;
    let g = geometry(&boot)?;

    // Record 0 describes the MFT itself: where its pieces are on the volume.
    let mut first_buf = Pages::new(g.record.max(g.cluster).max(4096) as usize);
    volume.seek_read(&mut first_buf, g.mft_lcn * g.cluster)?;
    let first = &mut first_buf[..g.record as usize];
    if !fixup(first) {
        return Err(MftError::NotNtfs("unreadable $MFT record"));
    }
    let mut table_size = 0;
    let mut extents = Vec::new();
    for a in attrs(first) {
        if a.kind == ATTR_DATA && !a.named && a.value.is_none() {
            if u64_at(a.raw, 0x10) == Some(0) {
                table_size = u64_at(a.raw, 0x30).unwrap_or(0);
            }
            extents.extend(runs(a.raw));
        }
    }
    if extents.is_empty() || table_size == 0 {
        return Err(MftError::NotNtfs("no $MFT data runs"));
    }

    // Byte ranges of the table on the volume, cut into chunks; each chunk
    // knows the record number it starts with.
    let mut chunks: Vec<(u64, u64, u64)> = Vec::new(); // (volume offset, bytes, first record)
    let mut record_no = 0u64;
    let mut left = table_size;
    for (lcn, clusters) in extents {
        let mut off = lcn * g.cluster;
        let mut bytes = (clusters * g.cluster).min(left);
        left -= bytes;
        while bytes > 0 {
            let n = bytes.min(CHUNK);
            chunks.push((off, n, record_no));
            record_no += n / g.record;
            off += n;
            bytes -= n;
        }
        if left == 0 {
            break;
        }
    }
    let mut handles = vec![volume];
    for _ in 1..HANDLES {
        handles.push(open()?);
    }
    trace.mark("boot sector + other handles");

    let record = g.record as usize;
    let chunk = chunks
        .par_iter()
        .enumerate()
        .map(|(c, &(off, n, first_no))| {
            if progress.cancelled() {
                return Ok(Vec::new());
            }
            let volume = &handles[c % HANDLES];
            // Whole clusters (the table may end mid-cluster).
            let len = n.div_ceil(g.cluster) * g.cluster;
            let mut buf = Pages::new(len as usize);
            let buf = &mut *buf;
            let got = read_at(volume, buf, off)?.min(n as usize);
            let mut out = Vec::with_capacity(got / record);
            for (i, rec) in buf[..got].chunks_exact_mut(record).enumerate() {
                let index = first_no + i as u64;
                if fixup(rec) {
                    if let Some(r) = parse(index, rec) {
                        out.push((index, r));
                    }
                }
            }
            // Records are not files: progress counts files once the tree is
            // built from them.
            Ok(out)
        });
    let threads = crate::disk::readers(threads, root);
    let mut parsed: Vec<Vec<(u64, Rec)>> =
        crate::disk::with_threads(threads, || chunk.collect::<Result<_, std::io::Error>>())?;
    trace.mark(&format!("read + parse {} MB", table_size >> 20));

    if progress.cancelled() {
        return Ok(Vec::new());
    }
    let records = parsed.iter_mut().flatten().map(|(_, r)| r);
    let long: Vec<_> = records.filter(|r| r.tag_at.is_some()).collect();
    let found = long.len();
    crate::disk::with_threads(threads, || read_tags(&handles, g.cluster, long))?;
    trace.mark(&format!("look up {found} long links"));

    let nodes = merge(parsed.into_iter().flatten(), record_no as usize);
    trace.mark("merge records");
    Ok(nodes)
}

/// One node for each file and folder, by record number, from the records - several
/// where one was too small for all of its names or pieces.
fn merge(records: impl Iterator<Item = (u64, Rec)>, count: usize) -> Vec<Option<Node>> {
    let mut nodes: Vec<Option<Node>> = Vec::new();
    nodes.resize_with(count, || None);
    let mut extensions = Vec::new();
    let mut short = Vec::new();
    // Of files that Windows keeps compressed: the tag and the size, which can stand in
    // two records.
    let mut packed: HashMap<u64, (bool, Option<u64>)> = HashMap::new();
    for (index, mut r) in records {
        if r.packed || r.packed_size.is_some() {
            let one = packed.entry(r.base).or_default();
            *one = (one.0 || r.packed, one.1.or(r.packed_size));
        }
        if !r.short.is_empty() {
            short.push((r.base, std::mem::take(&mut r.short)));
        }
        if r.base != index {
            extensions.push(r);
            continue;
        }
        let Some(slot) = nodes.get_mut(index as usize) else {
            continue;
        };
        *slot = Some(Node {
            is_dir: r.is_dir,
            used: r.used,
            names: r.names,
            modified: r.modified,
            surrogate: r.surrogate,
            cloud: r.reparse && !r.surrogate,
            size: r.data.unwrap_or_default(),
        });
    }
    for r in extensions {
        if let Some(Some(n)) = nodes.get_mut(r.base as usize) {
            n.names.extend(r.names);
            if let Some(size) = r.data {
                n.size = size;
            }
            n.surrogate |= r.surrogate;
            n.cloud |= r.reparse && !r.surrogate;
        }
    }
    // Nothing is asked of Windows where the table says it.
    for (base, one) in packed {
        if let (Some(Some(n)), (true, Some(size))) = (nodes.get_mut(base as usize), one) {
            n.cloud = false;
            n.size.0 = size;
        }
    }
    // A short name is one of its own only where no record has a long one.
    for (base, names) in short {
        if let Some(Some(n)) = nodes.get_mut(base as usize) {
            if n.names.is_empty() {
                n.names = names;
            }
        }
    }
    nodes
}

/// One directory entry: (parent record, child record, which of the child's
/// names).
pub(crate) type Link = (u32, u32, u32);

/// The parsed table of a volume plus a parent -> children index.
pub(crate) struct Table {
    nodes: Vec<Option<Node>>,
    /// Folders synced by OneDrive: its filter hides and resizes files there,
    /// so they are listed through Windows like other cloud folders.
    synced: Vec<u64>,
    /// Every entry, sorted by parent: a directory's entries are one slice.
    links: Vec<Link>,
    trace: Trace,
}

/// What a tree needs to know about one entry.
pub(crate) struct Entry<'a> {
    pub(crate) record: u64,
    /// The number Windows says it has.
    pub(crate) number: u64,
    pub(crate) name: &'a OsString,
    /// A symlink, a junction or the like: neither counted nor followed.
    pub(crate) link: bool,
    /// A folder, and no link to one.
    pub(crate) is_dir: bool,
    /// A cloud placeholder (file or folder): sizes and contents must be
    /// asked from Windows.
    pub(crate) cloud: bool,
    pub(crate) size: u64,
    pub(crate) logical: u64,
    pub(crate) modified: u64,
    /// The file has more than one name on this volume.
    pub(crate) several: bool,
}

impl Entry<'_> {
    /// Which file it is, where it can be met again.
    pub(crate) fn known(&self) -> Option<Known> {
        let id = (0, self.record);
        (self.several && !self.is_dir).then_some(Known { id, by_link: false })
    }
}

/// The files of a folder listed through Windows, numbered as this table numbers
/// them: a file number is the record's and, above it, how often that was used.
pub(crate) fn numbered_as_here(b: &mut Batch) {
    for k in b.known.iter_mut().flatten() {
        k.id = (0, k.id.1 & 0xFFFF_FFFF_FFFF);
    }
}

/// Number, whether a folder, names with the folders they are in, size.
#[cfg(test)]
pub(crate) type TestRecord<'a> = (u32, bool, &'a [(u64, &'a str)], u64);

impl Table {
    /// A table of these records.
    #[cfg(test)]
    pub(crate) fn of(records: &[TestRecord<'_>]) -> Table {
        let last = records.iter().map(|r| r.0).max().unwrap_or(0) as usize;
        let mut nodes: Vec<Option<Node>> = Vec::new();
        nodes.resize_with(last + 1, || None);
        let mut links = Vec::new();
        for (number, is_dir, names, size) in records {
            for (k, (parent, _)) in names.iter().enumerate() {
                links.push((*parent as u32, *number, k as u32));
            }
            let names = names.iter().map(|(p, n)| (*p, OsString::from(*n)));
            nodes[*number as usize] = Some(Node {
                is_dir: *is_dir,
                used: 1,
                names: names.collect(),
                modified: 0,
                surrogate: false,
                cloud: false,
                size: (*size, *size),
            });
        }
        links.sort_unstable();
        Table {
            nodes,
            synced: Vec::new(),
            links,
            trace: Trace(None),
        }
    }

    /// This record is a link.
    #[cfg(test)]
    pub(crate) fn make_link(&mut self, record: usize) {
        self.nodes[record].as_mut().unwrap().surrogate = true;
    }

    /// Read the MFT of the volume holding `root`.
    pub(crate) fn read(
        root: &Path,
        threads: Option<usize>,
        progress: &Progress,
    ) -> Result<Table, MftError> {
        let root = &std::path::absolute(root).map_err(MftError::Io)?;
        let mut trace = Trace::new();
        let nodes = read_table(root, threads, progress, &mut trace)?;
        let mut links: Vec<Link> = Vec::new();
        for (index, n) in nodes.iter().enumerate() {
            let Some(n) = n else { continue };
            let index = index as u64;
            if index < FIRST_USER_RECORD && index != ROOT {
                continue;
            }
            for (k, (parent, _)) in n.names.iter().enumerate() {
                if *parent != index && *parent <= u64::from(u32::MAX) {
                    links.push((*parent as u32, index as u32, k as u32));
                }
            }
        }
        links.par_sort_unstable_by_key(|l| l.0);
        trace.mark("index children");
        let mut table = Table {
            nodes,
            synced: Vec::new(),
            links,
            trace,
        };
        let letter = drive_letter(root);
        for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
            let Some(dir) = std::env::var_os(var).map(PathBuf::from) else {
                continue;
            };
            if drive_letter(&dir).map(|d| d.to_ascii_uppercase())
                == letter.map(|d| d.to_ascii_uppercase())
            {
                if let Ok(record) = table.find(&dir) {
                    table.synced.push(record);
                }
            }
        }
        Ok(table)
    }

    /// The entries of directory `dir`.
    pub(crate) fn children(&self, dir: u64) -> impl Iterator<Item = Entry<'_>> {
        let lo = self.links.partition_point(|l| u64::from(l.0) < dir);
        let hi = self.links.partition_point(|l| u64::from(l.0) <= dir);
        self.links[lo..hi].iter().filter_map(|l| {
            let n = self.nodes[l.1 as usize].as_ref()?;
            Some(Entry {
                record: u64::from(l.1),
                number: u64::from(n.used) << 48 | u64::from(l.1),
                name: &n.names[l.2 as usize].1,
                link: n.surrogate,
                is_dir: n.is_dir && !n.surrogate,
                cloud: n.cloud || self.synced.contains(&u64::from(l.1)),
                size: n.size.0,
                logical: n.size.1,
                modified: n.modified,
                several: n.names.len() > 1,
            })
        })
    }

    /// The record of the folder `root` names (matched without regard to
    /// case, like Windows does) and its path as spelled on disk.
    pub(crate) fn find(&self, root: &Path) -> Result<u64, MftError> {
        let root = std::path::absolute(root).map_err(MftError::Io)?;
        self.find_as_named(&root).or_else(|why| {
            // By a short name (`RUNNER~1`) or through a junction: once more by its own.
            match std::fs::canonicalize(&root) {
                Ok(own) if drive_letter(&own) == drive_letter(&root) => self.find_as_named(&own),
                _ => Err(why),
            }
        })
    }

    fn find_as_named(&self, root: &Path) -> Result<u64, MftError> {
        let mut at = ROOT;
        for c in root.components() {
            match c {
                Component::Prefix(_) | Component::RootDir => {}
                Component::Normal(want) => {
                    let want = want.to_string_lossy().to_lowercase();
                    let next = self
                        .children(at)
                        .find(|e| e.is_dir && e.name.to_string_lossy().to_lowercase() == want);
                    at = next
                        .ok_or(MftError::NotNtfs("folder not found in the MFT"))?
                        .record;
                }
                _ => return Err(MftError::NotADrive),
            }
        }
        Ok(at)
    }

    /// Whether `record` is a cloud placeholder or a OneDrive-synced folder.
    pub(crate) fn is_cloud(&self, record: u64) -> bool {
        self.synced.contains(&record)
            || self
                .nodes
                .get(record as usize)
                .and_then(Option::as_ref)
                .is_some_and(|n| n.cloud)
    }

    pub(crate) fn mark(&mut self, what: &str) {
        self.trace.mark(what);
    }
}

/// Walk `root` from the MFT, handing one [`Batch`] per directory to `sink` —
/// the same contract as [`crate::walk::walk`], for callers that need paths
/// (exclusions, duplicate search). Honours exclusions and max depth (links
/// are never followed); cloud folders are listed the ordinary way.
pub(crate) fn walk(
    root: &Path,
    opts: &Options,
    progress: &Progress,
    sink: &mut dyn FnMut(Batch),
) -> Result<(), MftError> {
    let mut table = Table::read(root, opts.threads, progress)?;
    if progress.cancelled() {
        return Ok(());
    }
    let start = table.find(root)?;
    if table.is_cloud(start) {
        // The folder itself is synced: all of it through Windows.
        walk_cloud(&[(root.to_path_buf(), 0)], opts, progress, sink);
        return Ok(());
    }

    let rules = Rules::new(root, opts);
    let mut cloud_dirs: Vec<(PathBuf, usize)> = Vec::new();
    let mut queue = vec![(start, root.to_path_buf(), 0usize)];
    let mut bytes = 0u64;
    while let Some((dir, path, depth)) = queue.pop() {
        if progress.cancelled() {
            return Ok(());
        }
        let mut b = Batch::new(path.clone());
        let child_depth = depth + 1;
        if opts.max_depth.is_some_and(|m| child_depth > m) {
            sink(b);
            continue;
        }
        let descend = opts.max_depth.is_none_or(|m| child_depth < m);
        for e in table.children(dir) {
            let p = path.join(e.name);
            if rules.excluded(&p) {
                continue;
            }
            if e.link {
                b.others.push(p);
                continue;
            }
            if rules.ignored(&p, None) {
                b.ignore(p, e.is_dir);
                continue;
            }
            if e.is_dir && opts.hide_held && crate::walk::is_held(&p) {
                b.leave_out(p, crate::Reason::Held);
                continue;
            }
            if e.is_dir {
                if descend {
                    if e.cloud {
                        // A cloud folder: list it the ordinary way, which
                        // asks the cloud filter what really is there.
                        cloud_dirs.push((p.clone(), child_depth));
                    } else {
                        queue.push((e.record, p.clone(), child_depth));
                    }
                }
                b.subdirs.push(p);
            } else {
                let size = if e.cloud {
                    crate::compressed_size(&p).unwrap_or(e.size)
                } else {
                    e.size
                };
                bytes += size;
                b.files.push(FileEntry {
                    path: p,
                    size,
                    logical_size: e.logical,
                    counted: true,
                });
                b.modified.push(e.modified);
                b.known.push(e.known());
                b.numbers.push(e.number);
                // The table alone does not say whether such a one is here by now.
                b.away.push(e.cloud);
            }
        }
        progress.bytes.store(bytes, Ordering::Relaxed);
        sink(b);
    }
    table.mark("emit directories");
    walk_cloud(&cloud_dirs, opts, progress, sink);
    table.mark("walk cloud folders");
    Ok(())
}

/// List cloud folders found in the MFT the ordinary way, carrying the depth
/// limit on.
pub(crate) fn walk_cloud(
    dirs: &[(PathBuf, usize)],
    opts: &Options,
    progress: &Progress,
    sink: &mut dyn FnMut(Batch),
) {
    for (dir, depth) in dirs {
        if progress.cancelled() {
            break;
        }
        let local = Options {
            max_depth: opts.max_depth.map(|m| m.saturating_sub(*depth)),
            ..opts.by_folders()
        };
        if local.max_depth == Some(0) {
            continue;
        }
        let _ = crate::walk::walk_dyn(dir, &local, progress, &mut |mut b| {
            numbered_as_here(&mut b);
            sink(b);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record as it lies in the table, with these names: (parent, kind, name) -
    /// kind 1 a long name, 2 its short alias, 3 one that is both.
    fn record(base: u64, dir: bool, names: &[(u64, u8, &str)]) -> Vec<u8> {
        let mut rec = vec![0u8; 1024];
        rec[..4].copy_from_slice(b"FILE");
        rec[0x14] = 0x38; // the first attribute
        rec[0x16] = if dir { 3 } else { 1 }; // in use, a folder
        rec[0x20..0x28].copy_from_slice(&base.to_le_bytes());
        let mut at = 0x38;
        for (parent, kind, name) in names {
            let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let value = 0x42 + units.len();
            let len = (0x18 + value).next_multiple_of(8);
            rec[at..at + 4].copy_from_slice(&ATTR_FILE_NAME.to_le_bytes());
            rec[at + 4..at + 8].copy_from_slice(&(len as u32).to_le_bytes());
            rec[at + 0x10..at + 0x14].copy_from_slice(&(value as u32).to_le_bytes());
            rec[at + 0x14] = 0x18;
            let v = at + 0x18;
            rec[v..v + 8].copy_from_slice(&parent.to_le_bytes());
            rec[v + 0x40] = (units.len() / 2) as u8;
            rec[v + 0x41] = *kind;
            rec[v + 0x42..v + 0x42 + units.len()].copy_from_slice(&units);
            at += len;
        }
        rec[at..at + 4].copy_from_slice(&ATTR_END.to_le_bytes());
        rec[0x18..0x1C].copy_from_slice(&(at as u32 + 8).to_le_bytes());
        rec
    }

    #[test]
    fn a_short_alias_is_no_name_of_its_own() {
        let names = |records: &[(u64, Vec<u8>)]| {
            let parsed = records.iter().map(|(i, r)| (*i, parse(*i, r).unwrap()));
            let node = merge(parsed, 64).swap_remove(40).unwrap();
            let names = node.names.into_iter();
            names
                .map(|(p, n)| (p, n.into_string().unwrap()))
                .collect::<Vec<_>>()
        };
        let long = vec![(5, "a long name.txt".to_string())];
        // Both in one record; and in two, as where a file has many names or pieces,
        // in either order.
        let one = record(
            0,
            false,
            &[(5, 2, "ALONGN~1.TXT"), (5, 1, "a long name.txt")],
        );
        assert_eq!(names(&[(40, one)]), long);
        let (alias, own) = ([(5, 2, "ALONGN~1.TXT")], [(5, 1, "a long name.txt")]);
        for (base, more) in [(alias, own), (own, alias)] {
            for dir in [false, true] {
                let records = [(40, record(0, dir, &base)), (50, record(40, dir, &more))];
                assert_eq!(names(&records), long);
            }
        }
        // One that has no other keeps it.
        let only = record(0, false, &alias);
        assert_eq!(names(&[(40, only)]), [(5, "ALONGN~1.TXT".to_string())]);
    }

    /// The same record with one more attribute, whose content lies outside of it.
    fn outside(mut rec: Vec<u8>, kind: u32, flags: u16, sizes: [u64; 3], run: &[u8]) -> Vec<u8> {
        let [allocated, length, on_disk] = sizes;
        let mut a = vec![0u8; 0x48];
        a[..4].copy_from_slice(&kind.to_le_bytes());
        a[8] = 1; // not in the record
        a[0x0C..0x0E].copy_from_slice(&flags.to_le_bytes());
        a[0x20] = 0x48; // the runs
        a[0x28..0x30].copy_from_slice(&allocated.to_le_bytes());
        a[0x30..0x38].copy_from_slice(&length.to_le_bytes());
        a[0x40..0x48].copy_from_slice(&on_disk.to_le_bytes());
        a.extend_from_slice(run);
        a.resize((a.len() + 1).next_multiple_of(8), 0);
        let len = a.len() as u32;
        a[4..8].copy_from_slice(&len.to_le_bytes());
        a.extend_from_slice(&ATTR_END.to_le_bytes());
        let at = u32_at(&rec, 0x18).unwrap() as usize - 8;
        rec[at..at + a.len()].copy_from_slice(&a);
        rec[0x18..0x1C].copy_from_slice(&((at + a.len()) as u32 + 4).to_le_bytes());
        rec
    }

    /// A cluster count of one and the cluster it is.
    fn run(cluster: u16) -> [u8; 4] {
        let [low, high] = cluster.to_le_bytes();
        [0x21, 1, low, high]
    }

    #[test]
    fn a_size_is_what_the_stream_says_whichever_record_it_is_in() {
        let size = |records: &[(u64, Vec<u8>)]| {
            let parsed = records.iter().map(|(i, r)| (*i, parse(*i, r).unwrap()));
            merge(parsed, 64).swap_remove(40).unwrap().size
        };
        let name = [(5, 3, "log")];
        // flags; allocated, length, set aside for it; what is counted.
        let cases = [
            (0, [32768, 28716, 0], (28716, 28716)),
            (1, [262_144, 200_000, 53_248], (53_248, 200_000)),
            (0x8000, [1 << 20, 1 << 20, 0], (0, 1 << 20)),
            // All of it there: rounded up on the disk, not longer than it is.
            (
                0x8000,
                [3_932_160, 3_877_280, 3_932_160],
                (3_877_280, 3_877_280),
            ),
        ];
        for (flags, sizes, want) in cases {
            let one = outside(record(0, false, &name), ATTR_DATA, flags, sizes, &run(9));
            assert_eq!(size(&[(40, one)]), want);
            // A file in many pieces has its data told in a record of its own.
            let more = outside(record(40, false, &[]), ATTR_DATA, flags, sizes, &run(9));
            assert_eq!(size(&[(40, record(0, false, &name)), (50, more)]), want);
        }
    }

    /// The same record with one more stream of this name, and what is set aside for it.
    fn stream(rec: Vec<u8>, name: &str, allocated: u64) -> Vec<u8> {
        let at = u32_at(&rec, 0x18).unwrap() as usize - 8;
        let mut more: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let long = more.len();
        more.extend(run(9));
        let mut rec = outside(rec, ATTR_DATA, 0, [allocated, 7000, 0], &more);
        rec[at + 9] = (long / 2) as u8;
        rec[at + 0x0A] = 0x48; // the name, and the runs behind it
        rec[at + 0x20] = 0x48 + long as u8;
        rec
    }

    /// The same record as a reparse point with this tag.
    fn tagged(rec: Vec<u8>, tag: u32) -> Vec<u8> {
        let at = u32_at(&rec, 0x18).unwrap() as usize - 8;
        let mut rec = outside(rec, ATTR_REPARSE_POINT, 0, [0; 3], &[]);
        rec[at + 8] = 0; // in the record
        rec[at + 0x10..at + 0x14].copy_from_slice(&4u32.to_le_bytes());
        rec[at + 0x14..at + 0x16].copy_from_slice(&0x18u16.to_le_bytes());
        rec[at + 0x18..at + 0x1C].copy_from_slice(&tag.to_le_bytes());
        rec
    }

    /// Windows itself is not asked for each of the many files of its own that it keeps
    /// compressed: their size is in the table.
    #[test]
    fn a_file_windows_keeps_compressed_has_its_size_in_the_table() {
        const CLOUD: u32 = 0x9000_001A;
        let told = |records: &[(u64, Vec<u8>)]| {
            let parsed = records.iter().map(|(i, r)| (*i, parse(*i, r).unwrap()));
            let node = merge(parsed, 64).swap_remove(40).unwrap();
            (node.cloud, node.size)
        };
        let name = [(5, 3, "notepad.exe")];
        // Its own stream is as long as it seems, and empty.
        let file = |base, name: &[(u64, u8, &str)]| {
            let rec = record(base, false, name);
            outside(rec, ATTR_DATA, 0x8000, [1 << 20, 1_000_000, 0], &run(8))
        };
        let packed = |rec| stream(rec, PACKED_STREAM, 425_984);
        let want = (false, (425_984, 1_000_000));
        let one = packed(tagged(file(0, &name), PACKED));
        assert_eq!(told(&[(40, one)]), want);
        // The stream in a record of its own, which can come first.
        let (base, more) = (
            tagged(file(0, &name), PACKED),
            packed(record(40, false, &[])),
        );
        assert_eq!(told(&[(40, base.clone()), (50, more.clone())]), want);
        assert_eq!(told(&[(30, more), (40, base.clone())]), want);
        // Not said here, of the cloud, or by another name: Windows is asked.
        let asked = (true, (0, 1_000_000));
        assert_eq!(told(&[(40, base.clone())]), asked);
        let cloud = packed(tagged(file(0, &name), CLOUD));
        assert_eq!(told(&[(40, cloud)]), asked);
        assert_eq!(
            told(&[(40, stream(base, "WofCompressedDato", 4096))]),
            asked
        );
        // The stream alone makes nothing of a file.
        assert_eq!(
            told(&[(40, packed(file(0, &name)))]),
            (false, (0, 1_000_000))
        );
    }

    #[test]
    fn the_table_is_read_where_it_pays() {
        let after = |us| Pays::TableAfter(Duration::from_micros(us));
        assert_eq!(way(true, None, 1_000_000), Pays::Table);
        // A large part of it, a small one, and one of which nobody knows.
        assert_eq!(way(false, Some(62_500), 1_000_000), Pays::Table);
        assert_eq!(way(false, Some(62_499), 1_000_000), after(3_300_000));
        assert_eq!(way(false, None, 1_000_000), after(3_300_000));
        assert_eq!(way(false, Some(3), 100), after(300_300));

        let system = PathBuf::from(format!("{}\\", std::env::var("SystemDrive").unwrap()));
        let asked = Options {
            mft_where_it_pays: true,
            ..Options::default()
        };
        // Not asked for, asked for anyway, or not possible.
        let mft = true;
        let follow_symlinks = true;
        for opts in [
            Options::default(),
            Options {
                mft,
                ..asked.clone()
            },
            Options {
                follow_symlinks,
                ..asked.clone()
            },
        ] {
            assert_eq!(pays(&system, &opts), Pays::Folders);
        }
        assert_eq!(pays(Path::new(r"\\server\share"), &asked), Pays::Folders);
        // A drive of this machine, where the test has the right to ask.
        let can = open_volume(drive_letter(&system).unwrap()).is_ok();
        let want = if can { Pays::Table } else { Pays::Folders };
        assert_eq!(pays(&system, &asked), want);
        let below = pays(&system.join("no such folder"), &asked);
        assert_eq!(matches!(below, Pays::TableAfter(_)), can, "{below:?}");
    }

    #[test]
    fn a_junction_to_a_long_path_is_a_link_too() {
        const CLUSTER: usize = 512;
        const JUNCTION: u32 = 0xA000_0003;
        const CLOUD: u32 = 0x9000_001A;
        // Far apart and side by side; the last lies beyond the end.
        let places = [(4000u16, JUNCTION), (3, CLOUD), (4, JUNCTION), (9000, 0)];
        let mut volume = vec![0u8; 4001 * CLUSTER];
        for (at, tag) in &places[..3] {
            let at = usize::from(*at) * CLUSTER;
            volume[at..at + 4].copy_from_slice(&tag.to_le_bytes());
        }
        let path = std::env::temp_dir().join(format!("diskghost-tags-{}", std::process::id()));
        std::fs::write(&path, volume).unwrap();

        let mut parsed: Vec<(u64, Rec)> = Vec::new();
        for (i, (at, _)) in places.iter().enumerate() {
            let rec = record(0, true, &[(5, 3, "a folder")]);
            let rec = outside(rec, ATTR_REPARSE_POINT, 0, [512, 400, 0], &run(*at));
            let i = 40 + i as u64;
            parsed.push((i, parse(i, &rec).unwrap()));
        }
        let long = parsed.iter_mut().map(|(_, r)| r).collect();
        read_tags(&[File::open(&path).unwrap()], CLUSTER as u64, long).unwrap();
        std::fs::remove_file(&path).unwrap();
        let nodes = merge(parsed.into_iter(), 64);
        let seen: Vec<_> = nodes.iter().flatten().collect();
        let links: Vec<_> = seen.iter().map(|n| n.surrogate).collect();
        let cloud: Vec<_> = seen.iter().map(|n| n.cloud).collect();
        assert_eq!(links, [true, false, true, false]);
        assert_eq!(cloud, [false, true, false, true]);
    }
}
