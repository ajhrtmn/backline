//! Where something is struck in a recording: a drum, a plucked string, a
//! consonant. The stretchers keep these moments whole and on the beat.

/// One of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// A little before it (up to 5 ms): all of the attack comes after.
    pub start: usize,
    /// The attack itself.
    pub attack: usize,
}

/// Finds them in a sound given a piece at a time, so a long recording never
/// has to be in memory: it keeps some 12 bytes for each 2.5 ms.
#[derive(Debug, Clone)]
pub struct Hits {
    step: usize,
    /// The part of the current step still to be measured.
    rest: Vec<f32>,
    /// For each step: how much it moves, and where it first moves a lot.
    levels: Vec<(f32, u32)>,
}

impl Hits {
    pub fn new(rate: u32) -> Self {
        let step = (rate as usize / 400).max(8);
        Hits {
            step,
            rest: Vec::with_capacity(step),
            levels: Vec::new(),
        }
    }

    /// The next piece of the sound, its channels mixed to one.
    pub fn hear(&mut self, mut x: &[f32]) {
        while !x.is_empty() {
            let (a, b) = x.split_at(x.len().min(self.step - self.rest.len()));
            self.rest.extend_from_slice(a);
            x = b;
            if self.rest.len() == self.step {
                self.measure();
            }
        }
    }

    fn measure(&mut self) {
        // The difference signal favours the attack over the body.
        let moves = self.rest.windows(2).map(|w| w[1] - w[0]);
        let e: f32 = moves.clone().map(|d| d * d).sum();
        let most = moves.clone().fold(0f32, |a, d| a.max(d.abs()));
        let first = moves.clone().position(|d| d.abs() * 2.0 >= most);
        let level = (e / self.rest.len() as f32).sqrt();
        self.levels.push((level, first.unwrap_or(0) as u32));
        self.rest.clear();
    }

    /// All the hits, in order, at least 60 ms apart: each a sudden rise in
    /// level.
    pub fn all(mut self) -> Vec<Hit> {
        if !self.rest.is_empty() {
            self.measure();
        }
        let top = self.levels.iter().fold(0f32, |a, v| a.max(v.0));
        let mut out = Vec::new();
        if top <= 1e-6 {
            return out;
        }
        let mut free = 0;
        for i in 1..self.levels.len() {
            let before = &self.levels[i.saturating_sub(8)..i];
            let was = before.iter().map(|l| l.0).sum::<f32>() / before.len() as f32;
            let (level, first) = self.levels[i];
            if i >= free && level > top * 0.08 && level > was * 3.0 {
                out.push(Hit {
                    start: (i - 1) * self.step,
                    attack: i * self.step + first as usize,
                });
                free = i + 24;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_finds_each_hit_whatever_size_the_pieces_are() {
        let mut x = vec![0f32; 96_000];
        let at = [5_003, 20_000, 48_077, 90_001];
        for a in at {
            for i in 0..2_000 {
                x[a + i] = 0.7 * (-(i as f32) / 400.0).exp() * (i as f32 * 0.3).cos();
            }
        }
        for piece in [1, 119, 120, 4_096, 96_000] {
            let mut h = Hits::new(48_000);
            x.chunks(piece).for_each(|c| h.hear(c));
            let found = h.all();
            assert_eq!(found.len(), at.len(), "in pieces of {piece}");
            for (h, a) in found.iter().zip(at) {
                assert!(h.start < a && h.start + 240 >= a, "{h:?} for {a}");
                assert!(h.attack.abs_diff(a) <= 2, "{h:?} for {a}");
            }
        }
    }

    #[test]
    fn silence_and_broken_sound_have_none() {
        for v in [0.0, f32::NAN, f32::INFINITY] {
            let mut h = Hits::new(48_000);
            h.hear(&vec![v; 10_000]);
            assert_eq!(h.all(), []);
        }
        assert_eq!(Hits::new(0).all(), []);
    }
}
