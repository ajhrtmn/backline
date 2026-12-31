//! What a track's input brought: how loud it got, and where it was too loud.
//! On the recorder's own thread, or over a file a crash left behind; never on
//! the audio thread.

use bl_assets::flaws::{add, Fault, Flaw};
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// The top of what a converter can say, a hair under for 16-bit ones.
const TOP: f32 = 0.9999;
/// As many samples in a row there are no longer a peak that just fits.
const FLAT: u32 = 3;

/// So many to a second are drawn while recording.
pub(crate) const GRAINS: u32 = 100;
/// A day of them: past it nothing more is drawn.
const MOST_GRAINS: usize = 24 * 3_600 * GRAINS as usize;

/// Frames to one of a shape's values.
pub(crate) fn grain(rate: u32) -> usize {
    (rate / GRAINS).max(1) as usize
}

#[derive(Debug, Default)]
pub(crate) struct Listener {
    /// The loudest sample so far.
    pub loudest: f32,
    /// Where it was too loud, in frames as they're counted in [`Self::hear`].
    pub flaws: Vec<Flaw>,
    /// How often, also past what the list keeps.
    pub clipped: u32,
    /// For each channel, how many samples in a row were at the top.
    flat: Vec<u32>,
    /// Closer than this it's the same place.
    near: i64,
    /// The loudest of each [`GRAINS`]th of a second, for drawing it as it's
    /// recorded. What was lost is silent.
    pub shape: Vec<f32>,
    /// Frames to one of them.
    grain: usize,
}

impl Listener {
    pub fn new(channels: u16, rate: u32) -> Listener {
        Listener {
            flat: vec![0; usize::from(channels)],
            near: i64::from(rate / 20),
            grain: grain(rate),
            ..Listener::default()
        }
    }

    /// Whole frames of `of` channels, of which these are ours: from `first`.
    /// `at` is the first one's place.
    pub fn hear(&mut self, sound: &[f32], of: usize, first: usize, at: i64) {
        let n = self.flat.len();
        self.draw(sound, of, first, at);
        for (i, frame) in sound.chunks_exact(of.max(1)).enumerate() {
            let ours = frame.get(first..first + n).unwrap_or(&[]);
            let mut over = 0;
            for (flat, s) in self.flat.iter_mut().zip(ours) {
                let s = s.abs();
                self.loudest = self.loudest.max(s);
                if s < TOP || s.is_nan() {
                    *flat = 0;
                    continue;
                }
                *flat += 1;
                // Past the top at all is cut off in the file.
                if s > 1.0 {
                    over = over.max(1);
                }
                if *flat >= FLAT {
                    over = over.max(*flat);
                }
            }
            if over > 0 {
                self.too_loud(at + i as i64 + 1 - i64::from(over), i64::from(over));
            }
        }
    }

    fn draw(&mut self, sound: &[f32], of: usize, first: usize, at: i64) {
        let (grain, n) = (self.grain.max(1), self.flat.len());
        let mut at = usize::try_from(at).unwrap_or(0);
        let mut rest = sound;
        while !rest.is_empty() {
            let (frames, k) = (grain - at % grain, at / grain);
            let (now, then) = rest.split_at((frames * of.max(1)).min(rest.len()));
            if k >= MOST_GRAINS {
                return;
            }
            if self.shape.len() <= k {
                self.shape.resize(k + 1, 0.0);
            }
            let ours = now
                .chunks_exact(of.max(1))
                .flat_map(|f| f.get(first..first + n).unwrap_or(&[]));
            let loudest = ours.fold(0.0f32, |m, s| m.max(s.abs()));
            if let Some(v) = self.shape.get_mut(k) {
                *v = v.max(loudest);
            }
            at += frames;
            rest = then;
        }
    }

    fn too_loud(&mut self, from: i64, frames: i64) {
        let what = Fault::Clipped;
        let before = self.flaws.len();
        let room = add(&mut self.flaws, Flaw { what, from, frames }, self.near);
        if self.flaws.len() > before || !room {
            self.clipped = self.clipped.saturating_add(1);
        }
    }
}

/// What a whole file of ours holds, after a crash.
pub(crate) fn scan(path: &Path, rate: u32, channels: u16) -> io::Result<Listener> {
    let mut f = File::open(path)?;
    f.seek(SeekFrom::Start(crate::wav::DATA_AT))?;
    let mut f = BufReader::with_capacity(1 << 18, f);
    let of = usize::from(channels.max(1));
    let mut l = Listener::new(channels.max(1), rate);
    let mut bytes = vec![0u8; of * 3 * 8_192];
    let mut sound = Vec::with_capacity(of * 8_192);
    let mut at = 0;
    loop {
        let mut n = 0;
        while n < bytes.len() {
            match f.read(&mut bytes[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        sound.clear();
        sound.extend(bytes[..n].as_chunks::<3>().0.iter().map(|b| {
            let v = i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8;
            v as f32 / 8_388_608.0
        }));
        l.hear(&sound, of, 0, at);
        at += (sound.len() / of) as i64;
        if n < bytes.len() {
            return Ok(l);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(sound: &[f32], channels: u16) -> Listener {
        let mut l = Listener::new(channels, 48_000);
        l.hear(sound, usize::from(channels), 0, 100);
        l
    }

    #[test]
    fn a_peak_that_just_fits_isnt_clipping_and_a_flat_top_is() {
        assert_eq!(heard(&[0.5, 1.0, -1.0, 0.5], 1).clipped, 0);
        let l = heard(&[0.5, 1.0, 1.0, 1.0, 1.0, 0.2], 1);
        assert_eq!(l.clipped, 1);
        assert_eq!((l.flaws[0].from, l.flaws[0].frames), (101, 4));
        // A device that hands over more than fits: the file can't have it.
        assert_eq!(heard(&[0.0, 1.2, 0.0], 1).clipped, 1);
    }

    #[test]
    fn a_top_that_runs_over_two_blocks_is_one_and_the_sides_are_apart() {
        let mut l = Listener::new(1, 48_000);
        l.hear(&[0.0, 1.0, 1.0], 1, 0, 0);
        l.hear(&[1.0, 1.0, 0.0], 1, 0, 3);
        assert_eq!(l.clipped, 1);
        assert_eq!((l.flaws[0].from, l.flaws[0].frames), (1, 4));
        // Three in a row, but on alternate sides: nothing is flat.
        assert_eq!(heard(&[1.0, 0.0, 0.0, 1.0, 1.0, 0.0], 2).clipped, 0);
    }

    #[test]
    fn what_isnt_a_number_does_no_harm() {
        let l = heard(&[f32::NAN, f32::NEG_INFINITY, 0.25, f32::NAN], 1);
        assert_eq!(l.clipped, 1);
        assert!(!l.loudest.is_nan());
    }
}
