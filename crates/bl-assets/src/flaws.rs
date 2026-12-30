//! Where a recording isn't what was played: it was too loud, or a piece of
//! it never arrived. Kept with the recording (`assets.json`), counted in its
//! own frames, so every clip cut from it shows them where they are.

use serde::{Deserialize, Serialize};

/// As many as one recording keeps. After that it's plain what's wrong.
pub const MOST_FLAWS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    /// Louder than the input can say.
    Clipped,
    /// The disk was too slow: it's silent here.
    Gap,
    /// The computer or the device was late: something may be missing here.
    Dropout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Flaw {
    pub what: Fault,
    pub from: i64,
    pub frames: i64,
}

/// The flaws of one recording, and the rate its frames are counted at.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flaws {
    pub rate: u32,
    pub places: Vec<Flaw>,
}

impl Flaws {
    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// Made safe; see [`sane`].
    pub(crate) fn made_safe(&mut self) {
        self.places = match self.rate {
            0 => Vec::new(),
            _ => sane(std::mem::take(&mut self.places)),
        };
    }
}

impl Flaw {
    pub fn end(&self) -> i64 {
        self.from.saturating_add(self.frames)
    }

    /// Whether any of it is in these frames.
    pub fn is_in(&self, from: i64, to: i64) -> bool {
        self.from < to && self.end() > from
    }
}

/// Another flaw, joined to the last of its kind when they're closer than
/// `near` frames: one shout is one place, however often it touches the top.
/// False when there was no room for it.
pub fn add(all: &mut Vec<Flaw>, new: Flaw, near: i64) -> bool {
    let last = all.iter_mut().rev().find(|f| f.what == new.what);
    if let Some(l) = last.filter(|l| new.from.saturating_sub(l.end()) <= near) {
        l.frames = l.frames.max(new.end().saturating_sub(l.from));
        return true;
    }
    if all.len() >= MOST_FLAWS {
        return false;
    }
    all.push(new);
    true
}

/// What a file says about flaws, made safe: it may have been written by
/// anybody.
pub fn sane(mut all: Vec<Flaw>) -> Vec<Flaw> {
    all.retain(|f| f.from >= 0 && f.frames > 0);
    all.truncate(MOST_FLAWS);
    all.sort_by_key(|f| f.from);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(from: i64, frames: i64) -> Flaw {
        let what = Fault::Clipped;
        Flaw { what, from, frames }
    }

    #[test]
    fn one_shout_is_one_place() {
        let mut all = Vec::new();
        for k in 0..50 {
            assert!(add(&mut all, clip(1_000 + k * 100, 4), 2_400));
        }
        assert!(add(&mut all, clip(48_000, 4), 2_400));
        assert_eq!(all, [clip(1_000, 4_904), clip(48_000, 4)]);
        // A gap in the middle of it is something else.
        let gap = Flaw {
            what: Fault::Gap,
            ..clip(48_002, 10)
        };
        assert!(add(&mut all, gap, 2_400));
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn an_hour_of_shouting_keeps_a_list_that_ends() {
        let mut all = Vec::new();
        let kept = (0..10_000).filter(|k| add(&mut all, clip(k * 48_000, 9), 100));
        assert_eq!(kept.count(), MOST_FLAWS);
        assert_eq!(all.len(), MOST_FLAWS);
    }

    #[test]
    fn what_a_file_says_is_made_safe() {
        let mut bad = vec![
            clip(9, 1),
            clip(-5, 10),
            clip(3, 0),
            clip(3, -7),
            clip(2, i64::MAX),
        ];
        assert_eq!(sane(bad.clone()), [clip(2, i64::MAX), clip(9, 1)]);
        assert!(clip(2, i64::MAX).is_in(5, 6)); // and doesn't overflow
        bad.resize(1_000_000, clip(1, 1));
        assert_eq!(sane(bad).len(), MOST_FLAWS);
    }
}
