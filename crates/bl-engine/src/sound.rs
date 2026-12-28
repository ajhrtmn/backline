//! Sound in memory, in pieces, and the port it comes through. The audio path
//! only ever reads what's here: a piece that hasn't come yet is silence, and
//! counted.

/// Frames in a piece: a third of a second at 48 kHz.
pub const PIECE: usize = 1 << 14;

/// No song is longer: 190,000 years, and sums with it stay sums.
pub(crate) const FARTHEST: i64 = 1 << 58;

/// The loudest a sample can be, 120 dB over full scale: more than that is a
/// damaged file, and would end as something that isn't a number.
const LOUDEST: f32 = 1e6;
/// Under this it's nothing: numbers this small slow a processor down.
const FAINTEST: f32 = 1e-15;

/// Where sounds come from: files, a browser's store, a test's memory. Asked
/// before the song plays and while it does, but never by the audio path.
pub trait Sounds {
    /// How many frames a sound has, at the song's rate. None if it isn't
    /// there.
    fn frames(&mut self, name: &str) -> Option<u64>;
    /// `frames` of it from frame `at` on; fewer where it ends.
    fn read(&mut self, name: &str, at: u64, frames: usize) -> Result<Piece, String>;
}

/// A stretch of a sound, one channel or two.
#[derive(Debug, Clone, Default)]
pub struct Piece {
    left: Box<[f32]>,
    right: Option<Box<[f32]>>,
}

fn clean(mut side: Vec<f32>) -> Box<[f32]> {
    for x in &mut side {
        let size = x.abs();
        // Not a number is neither.
        *x = match size {
            s if (FAINTEST..=LOUDEST).contains(&s) => *x,
            s if s > LOUDEST && s.is_finite() => LOUDEST.copysign(*x),
            _ => 0.0,
        };
    }
    side.into()
}

impl Piece {
    /// One of one channel is heard on both sides. What isn't a number is
    /// silence.
    pub fn new(left: Vec<f32>, right: Option<Vec<f32>>) -> Piece {
        Piece {
            left: clean(left),
            right: right.map(clean),
        }
    }

    /// Both sides from frame `at` on, as far as they go, `most` at most.
    fn from(&self, at: usize, most: usize) -> [&[f32]; 2] {
        let part = |s: &'_ [f32]| -> std::ops::Range<usize> {
            let from = at.min(s.len());
            from..s.len().min(from + most)
        };
        let left = &self.left[part(&self.left)];
        let right = self.right.as_ref().map_or(left, |r| &r[part(r)]);
        [left, right]
    }
}

/// Which piece of which sound (by its number in the mix).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Which {
    pub sound: u32,
    pub piece: u32,
}

/// The pieces there are of every sound in a mix. All its room is made
/// beforehand, so a piece comes and goes without a request for memory.
#[derive(Default)]
pub(crate) struct Shelf(Vec<Box<[Option<Piece>]>>);

/// What a clip finds where it reads.
pub(crate) enum Found<'a> {
    Sound([&'a [f32]; 2]),
    /// The sound has ended, or hasn't begun.
    Nothing,
    /// It isn't here yet.
    Late,
}

impl Shelf {
    /// Room for sounds this many frames long.
    pub fn new(frames: impl Iterator<Item = u64>) -> Shelf {
        let room = |f: u64| {
            let pieces = usize::try_from(f.div_ceil(PIECE as u64)).unwrap_or(0);
            (0..pieces).map(|_| None).collect()
        };
        Shelf(frames.map(room).collect())
    }

    /// Put a piece in its place. Gives back what has no place, or what was
    /// there, to be let go of off the audio thread.
    pub fn put(&mut self, which: Which, piece: Option<Piece>) -> Option<Piece> {
        let sound = self.0.get_mut(which.sound as usize);
        match sound.and_then(|s| s.get_mut(which.piece as usize)) {
            Some(place) => std::mem::replace(place, piece),
            None => piece,
        }
    }

    /// Everything there is of a sound goes on as `sound` here.
    pub fn take(&mut self, sound: usize, from: &mut Shelf, its: usize) {
        if let (Some(a), Some(b)) = (self.0.get_mut(sound), from.0.get_mut(its)) {
            if a.len() == b.len() {
                std::mem::swap(a, b);
            }
        }
    }

    /// Frame `at` of a sound and those after it, `most` at most, and how many
    /// frames that goes for.
    pub fn read(&self, sound: usize, at: i64, most: usize) -> (Found<'_>, usize) {
        let Ok(at) = u64::try_from(at) else {
            let before = usize::try_from(at.unsigned_abs()).unwrap_or(usize::MAX);
            return (Found::Nothing, most.min(before));
        };
        let into = (at % PIECE as u64) as usize;
        let frames = most.min(PIECE - into);
        let place = usize::try_from(at / PIECE as u64).ok();
        let place = place.and_then(|p| self.0.get(sound)?.get(p));
        match place {
            None => (Found::Nothing, most),
            Some(None) => (Found::Late, frames),
            Some(Some(p)) => (Found::Sound(p.from(into, frames)), frames),
        }
    }

    /// How many bytes it holds.
    pub fn bytes(&self) -> usize {
        let one = |p: &Piece| p.left.len() + p.right.as_ref().map_or(0, |r| r.len());
        let all = self.0.iter().flat_map(|s| s.iter().flatten());
        all.map(one).sum::<usize>() * size_of::<f32>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_that_has_not_come_is_late_and_past_the_end_is_nothing() {
        let mut s = Shelf::new([PIECE as u64 + 10, 0].into_iter());
        let which = |piece| Which { sound: 0, piece };
        assert!(matches!(s.read(0, 5, 100), (Found::Late, 100)));
        assert!(matches!(s.read(0, -30, 100), (Found::Nothing, 30)));
        assert!(matches!(
            s.read(0, 2 * PIECE as i64, 100),
            (Found::Nothing, 100)
        ));
        assert!(matches!(s.read(1, 0, 100), (Found::Nothing, 100)));
        assert!(matches!(s.read(7, 0, 100), (Found::Nothing, 100)));
        assert!(s
            .put(which(1), Some(Piece::new(vec![0.5; 10], None)))
            .is_none());
        // As far as the piece goes, then as far as the sound does.
        assert!(matches!(s.read(0, PIECE as i64 - 3, 100), (Found::Late, 3)));
        let (Found::Sound([l, r]), 100) = s.read(0, PIECE as i64 + 4, 100) else {
            panic!("it's there");
        };
        assert_eq!((l, r), (&[0.5; 6][..], &[0.5; 6][..]));
        assert_eq!(s.bytes(), 40);
        // What has no place comes back, and so does what was there.
        assert!(s.put(which(9), Some(Piece::default())).is_some());
        assert!(s.put(which(1), None).is_some());
        assert!(matches!(s.read(0, i64::MIN, 9), (Found::Nothing, 9)));
        assert!(matches!(s.read(0, i64::MAX, 9), (Found::Nothing, 9)));
    }

    #[test]
    fn what_is_not_a_number_is_silence_and_nothing_is_too_loud_to_add_up() {
        let odd = vec![f32::NAN, f32::INFINITY, -1e30, 1e-40, 0.25, -0.0];
        let p = Piece::new(odd.clone(), Some(odd));
        assert_eq!(p.from(0, 9)[1], [0.0, 0.0, -LOUDEST, 0.0, 0.25, 0.0]);
    }
}
