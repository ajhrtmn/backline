//! A block of stereo sound on its way through the mixer.

/// The most frames worked on at once. A longer block is cut up.
pub const BLOCK: usize = 512;

/// One that's `quiet` is silence, whatever is left in it: adding to it, and
/// everything after it, costs nothing until there's a sound.
pub(crate) struct Buffer {
    l: [f32; BLOCK],
    r: [f32; BLOCK],
    pub quiet: bool,
}

impl Buffer {
    pub fn new() -> Buffer {
        Buffer {
            l: [0.0; BLOCK],
            r: [0.0; BLOCK],
            quiet: true,
        }
    }

    /// Its first `n` frames, to be changed: it's not quiet from here on.
    pub fn open(&mut self, n: usize) -> [&mut [f32]; 2] {
        let sides = [&mut self.l[..n], &mut self.r[..n]];
        if !self.quiet {
            return sides;
        }
        self.quiet = false;
        sides.map(|s| {
            s.fill(0.0);
            s
        })
    }

    /// Its first `n` frames. Only of one that isn't quiet.
    pub fn sides(&self, n: usize) -> [&[f32]; 2] {
        debug_assert!(!self.quiet);
        [&self.l[..n], &self.r[..n]]
    }

    pub fn add(&mut self, from: &Buffer, n: usize) {
        if from.quiet {
            return;
        }
        let first = std::mem::replace(&mut self.quiet, false);
        for (to, from) in [(&mut self.l, &from.l), (&mut self.r, &from.r)] {
            if first {
                to[..n].copy_from_slice(&from[..n]);
            } else {
                add(&mut to[..n], &from[..n]);
            }
        }
    }

    /// Whether nothing at all is in it.
    pub fn is_silent(&self, n: usize) -> bool {
        let none = |s: &[f32]| s.iter().fold(0u32, |any, x| any | x.to_bits() << 1) == 0;
        self.quiet || (none(&self.l[..n]) && none(&self.r[..n]))
    }
}

pub(crate) fn add(to: &mut [f32], from: &[f32]) {
    for (a, b) in to.iter_mut().zip(from) {
        *a += b;
    }
}

/// Two of them at once: one to read, one to write. Never the same.
pub(crate) fn two(all: &mut [Buffer], from: usize, to: usize) -> (&Buffer, &mut Buffer) {
    debug_assert_ne!(from, to);
    if from < to {
        let (a, b) = all.split_at_mut(to);
        (&a[from], &mut b[0])
    } else {
        let (a, b) = all.split_at_mut(from);
        (&b[0], &mut a[to])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_in_a_quiet_buffer_is_never_heard() {
        let mut all = [Buffer::new(), Buffer::new()];
        all[0].open(4)[0].copy_from_slice(&[1.0, 2.0, 3.0, 4.0]);
        all[1].open(4)[1].fill(9.0);
        all[1].quiet = true;
        let (from, to) = two(&mut all, 0, 1);
        to.add(from, 4);
        assert_eq!(all[1].sides(4), [&[1.0, 2.0, 3.0, 4.0][..], &[0.0; 4]]);
        let (from, to) = two(&mut all, 1, 0);
        to.add(from, 4);
        assert_eq!(all[0].sides(2)[0], [2.0, 4.0]);
        all[1].quiet = true;
        assert_eq!(all[1].open(4)[0], [0.0; 4]);
        assert!(all[1].is_silent(4) && !all[0].is_silent(4));
        all[1].open(4)[1][3] = -0.0;
        assert!(all[1].is_silent(4));
    }
}
