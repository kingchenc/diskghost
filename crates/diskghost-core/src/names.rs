//! Which names are one file.
//!
//! A file can have several names (hard links), and a followed link is one more
//! way to it. Each is listed; its space is there once. The walk writes down the
//! file number of every name that may have a sister - on Unix only of files that
//! say they have several names, on Windows, where the listing does not say, of
//! all - and when it is done the numbers that came twice are looked for. Until
//! then nothing is decided, so nothing depends on which thread came first.

use rayon::prelude::*;

/// A file's identity: the volume and its number there.
pub(crate) type Id = (u64, u64);

/// Volumes and shares that number no files say 0, or all ones: that names no
/// file, and taken for one all of them would count as a single file.
pub(crate) fn numbered(volume: u64, number: u64) -> Option<Id> {
    (number != 0 && number != u64::MAX).then_some((volume, number))
}

/// A name's file, and how it is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Known {
    pub(crate) id: Id,
    /// By a followed link: not a name of the file itself.
    pub(crate) by_link: bool,
}

/// What a name shares with others: nothing (0), or the number of its file and two
/// marks. Small, as every file of a scan has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Shared(u32);

impl Shared {
    const AGAIN: u32 = 1;
    const BY_LINK: u32 = 2;

    /// `file`: counted from 0 among those with several names.
    pub(crate) fn new(file: u32, by_link: bool, again: bool) -> Shared {
        let marks = u32::from(by_link) * Self::BY_LINK + u32::from(again) * Self::AGAIN;
        Shared((file + 1) << 2 | marks)
    }
    pub(crate) fn from_bits(bits: u32) -> Shared {
        Shared(bits)
    }
    pub(crate) fn bits(self) -> u32 {
        self.0
    }
    /// The file, where it has several names here.
    pub(crate) fn file(self) -> Option<u32> {
        (self.0 >> 2).checked_sub(1)
    }
    /// Whether the file counts under another name.
    pub(crate) fn again(self) -> bool {
        self.0 & Self::AGAIN != 0
    }
    pub(crate) fn by_link(self) -> bool {
        self.0 & Self::BY_LINK != 0
    }
    pub(crate) fn counted(self, yes: bool) -> Shared {
        if yes {
            Shared(self.0 & !Self::AGAIN)
        } else {
            Shared(self.0 | Self::AGAIN)
        }
    }
}

/// One name: where it stands in the tree. 16 bytes, as there can be millions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    number: u64,
    pub(crate) node: u32,
    /// Its place among the files of the node, and the mark of a followed link.
    file: u32,
}

impl Place {
    const BY_LINK: u32 = 1 << 31;
    pub(crate) fn file(&self) -> usize {
        (self.file & !Self::BY_LINK) as usize
    }
    pub(crate) fn by_link(&self) -> bool {
        self.file & Self::BY_LINK != 0
    }
}

/// The names written down, by volume: there are few of those.
#[derive(Default)]
pub(crate) struct Names(Vec<(u64, Vec<Place>)>);

impl Names {
    pub(crate) fn add(&mut self, known: Known, node: usize, file: usize) {
        let (volume, number) = known.id;
        // Past four billion folders, or two billion files in one: not told apart.
        let (Ok(node), Ok(file)) = (u32::try_from(node), u32::try_from(file)) else {
            return;
        };
        if file & Place::BY_LINK != 0 {
            return;
        }
        let by_link = u32::from(known.by_link) * Place::BY_LINK;
        let place = Place {
            number,
            node,
            file: file | by_link,
        };
        match self.0.iter_mut().find(|(v, _)| *v == volume) {
            Some((_, places)) => places.push(place),
            None => self.0.push((volume, vec![place])),
        }
    }

    /// Calls `each` with the places of every file that was met more than once.
    pub(crate) fn several(self, mut each: impl FnMut(&[Place])) {
        for (_, mut places) in self.0 {
            places.par_sort_unstable_by_key(|p| p.number);
            for one in places.chunk_by(|a, b| a.number == b.number) {
                if one.len() > 1 {
                    each(one);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_that_is_none_names_no_file() {
        assert_eq!(numbered(7, 42), Some((7, 42)));
        assert_eq!((numbered(7, 0), numbered(7, u64::MAX)), (None, None));
    }

    #[test]
    fn names_of_one_file_are_found() {
        let mut names = Names::default();
        let mut add = |volume, number, node, by_link| {
            let id = (volume, number);
            names.add(Known { id, by_link }, node, node);
        };
        add(1, 5, 0, false);
        add(1, 6, 1, false);
        add(2, 5, 2, false); // the same number on another volume
        add(1, 5, 3, true);
        add(2, 9, 4, false);
        let mut found = Vec::new();
        names.several(|places| {
            let mut p: Vec<_> = places.iter().map(|p| (p.node, p.by_link())).collect();
            p.sort_unstable();
            found.push(p);
        });
        assert_eq!(found, [[(0, false), (3, true)]]);
    }

    #[test]
    fn what_a_name_shares() {
        assert_eq!(Shared::default().file(), None);
        assert!(!Shared::default().again());
        let s = Shared::new(3, true, true);
        assert_eq!((s.file(), s.by_link(), s.again()), (Some(3), true, true));
        assert_eq!(s.counted(true), Shared::new(3, true, false));
        assert_eq!(s.counted(true).counted(false), s);
        assert_eq!(Shared::from_bits(s.bits()), s);
    }
}

#[cfg(test)]
mod hang {
    #[test]
    fn hangs_on_purpose() {
        loop {
            std::thread::park();
        }
    }
}
