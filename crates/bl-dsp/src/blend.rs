//! Blend (plan §2v): how much of a plugin is heard beside the sound that
//! went into it. The dry side is as late as the plugin says it makes the wet
//! one, so the two line up.
//!
//! [`DryLine`] keeps the sound going in; [`Fade`] is where a crossfade
//! between dry and wet stands. All wet, the sound isn't touched at all.
//!
//! Real-time safe: everything is allocated in `new`.

use crate::{p, Law, ParamSpec};

/// The blend as a setting of any insert, in percent wet. A lane, a hand or a
/// modulator finds it by this id, which no plugin gives a setting of its own;
/// its number comes right after the plugin's own settings.
pub const BLEND: ParamSpec = p("insert:mix", "Blend", 0.0, 100.0, 100.0, "%", Law::Linear);

/// An insert's setting by number: one of the plugin's own, or its blend.
pub fn insert_setting(params: &'static [ParamSpec], index: usize) -> Option<&'static ParamSpec> {
    params
        .get(index)
        .or((index == params.len()).then_some(&BLEND))
}

/// The latest a dry side is kept, in seconds. A plugin that says it's later
/// than this is wrong, or can't be blended.
pub const LATEST_S: f64 = 10.0;

/// How long a fade from all dry to all wet takes at least, in seconds.
const FADE_S: f64 = 0.005;

/// The sound that went into a plugin, for as long as the plugin is late.
pub struct DryLine {
    /// A power of two long.
    ring: Box<[[f32; 2]]>,
    /// Frames heard so far, wrapping.
    at: usize,
    late: usize,
    /// The longest block it takes.
    block: usize,
    /// Frames heard since it was empty, up to the ring's length.
    has: usize,
}

impl DryLine {
    /// For a plugin `late` frames late that gets at most `block` at once.
    pub fn new(late: usize, block: usize, rate: f64) -> DryLine {
        let late = late.min(latest(rate));
        let block = block.clamp(1, crate::MAX_BLOCK);
        DryLine {
            ring: vec![[0.0; 2]; (late + block).next_power_of_two()].into_boxed_slice(),
            at: 0,
            late,
            block,
            has: 0,
        }
    }

    /// The longest block it takes.
    pub fn block(&self) -> usize {
        self.block
    }

    /// Whether the plugin can be this late without another line.
    pub fn fits(&self, late: usize, rate: f64) -> bool {
        late.min(latest(rate)) + self.block <= self.ring.len()
    }

    /// The plugin is this late from now on. What it heard stays, so the dry
    /// side is right at once.
    pub fn set_late(&mut self, late: usize) {
        self.late = late.min(self.ring.len() - self.block);
    }

    pub fn late(&self) -> usize {
        self.late
    }

    /// Whether it has heard enough for the dry side of the next block to be
    /// whole.
    pub fn is_whole(&self) -> bool {
        self.has >= self.late
    }

    pub fn reset(&mut self) {
        self.ring.fill([0.0; 2]);
        self.has = 0;
    }

    /// The sound that goes into the plugin: one channel or two. One that's
    /// longer than [`block`](Self::block) is kept too, but only the last of
    /// it can be crossed with.
    pub fn hear(&mut self, ch: &[&mut [f32]]) {
        let (left, right): (&[f32], &[f32]) = match ch {
            [] => return,
            [l] => (l, l),
            [l, r, ..] => (l, r),
        };
        let mask = self.ring.len() - 1;
        let mut n = 0;
        for (l, r) in left.iter().zip(right) {
            // Not a number stays out: it would be heard for as long as the
            // plugin is late.
            self.ring[self.at.wrapping_add(n) & mask] = [number(*l), number(*r)];
            n += 1;
        }
        self.at = self.at.wrapping_add(n);
        self.has = (self.has + n).min(self.ring.len());
    }

    /// Go from what `fade` had to `wet` (0 all dry, 1 all wet) of what the
    /// plugin made of the block just heard, or of a part of it: `after` more
    /// frames of the block come after this.
    pub fn cross(&self, ch: &mut [&mut [f32]], after: usize, fade: &mut Fade, wet: f32) {
        let mut mix = fade.now.unwrap_or(wet);
        if mix >= 1.0 && wet >= 1.0 {
            fade.now = Some(1.0);
            return;
        }
        let mask = self.ring.len() - 1;
        let len = ch.iter().map(|c| c.len()).min().unwrap_or(0);
        let len = len.min(self.block.saturating_sub(after));
        let from = self.at.wrapping_sub(self.late + after + len);
        for i in 0..len {
            let step = (wet - mix).clamp(-fade.step, fade.step);
            // Exactly there at the end, whatever the sums say.
            mix = if (wet - mix).abs() <= fade.step {
                wet
            } else {
                mix + step
            };
            if mix >= 1.0 {
                continue;
            }
            let dry = self.ring[from.wrapping_add(i) & mask];
            for (c, d) in ch.iter_mut().zip(dry) {
                c[i] = if mix <= 0.0 {
                    d
                } else {
                    d + (number(c[i]) - d) * mix
                };
            }
        }
        fade.now = Some(mix);
    }
}

fn latest(rate: f64) -> usize {
    (LATEST_S * f64::from(crate::clamp_rate(rate))) as usize
}

fn number(x: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        0.0
    }
}

/// Where a crossfade stands. It moves over a few ms at least, so a switch is
/// never a click, at the same speed whatever the block size.
pub struct Fade {
    /// 0 all dry, 1 all wet; `None` until the first block, which starts where
    /// it should be.
    now: Option<f32>,
    step: f32,
}

impl Fade {
    pub fn new(rate: f64) -> Fade {
        Fade {
            now: None,
            step: (1.0 / (FADE_S * f64::from(crate::clamp_rate(rate)))) as f32,
        }
    }

    /// Start from here.
    pub fn at(&mut self, wet: f32) {
        self.now = Some(wet);
    }

    /// Nothing to do for a sound that's to be this wet.
    pub fn rests_at(&self, wet: f32) -> bool {
        wet >= 1.0 && self.now.is_none_or(|n| n >= 1.0)
    }
}

/// How wet a blend in percent is, 0 to 1. What isn't a number is all wet.
pub fn wetness(percent: f32) -> f32 {
    if percent.is_nan() {
        return 1.0;
    }
    (percent / 100.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Through a "plugin" that's `late` frames late and does `f`, in blocks
    /// of these lengths over and over; `wet` by the frame a block starts at.
    fn through(
        x: &[f32],
        (says, late): (usize, usize),
        blocks: &[usize],
        f: impl Fn(f32) -> f32,
        wet: impl Fn(usize) -> f32,
    ) -> Vec<f32> {
        let mut line = DryLine::new(says, 1_024, 48_000.0);
        let mut fade = Fade::new(48_000.0);
        let (mut out, mut at) = (x.to_vec(), 0);
        for b in blocks.iter().cycle() {
            if at >= x.len() {
                break;
            }
            let end = (at + b).min(x.len());
            line.hear(&[&mut out[at..end]]);
            for (i, y) in (at..end).zip(&mut out[at..end]) {
                *y = f(i.checked_sub(late).map_or(0.0, |k| x[k]));
            }
            // In one go, or in two.
            let half = at + (end - at) / 3;
            let to = wet(at);
            line.cross(&mut [&mut out[at..half]], end - half, &mut fade, to);
            line.cross(&mut [&mut out[half..end]], 0, &mut fade, to);
            at = end;
        }
        out
    }

    fn noise(n: usize) -> Vec<f32> {
        let mut x = 0x9E37_79B9u32;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as f32 / u32::MAX as f32 - 0.5
            })
            .collect()
    }

    #[test]
    fn all_wet_is_the_plugin_to_the_bit_and_all_dry_is_what_went_in() {
        let x = noise(9_000);
        for late in [0, 1, 63, 1_000, 4_800] {
            let f = |v: f32| (v * 3.0).tanh();
            let wet = through(&x, (late, late), &[64, 1, 333], f, |_| 1.0);
            let dry = through(&x, (late, late), &[64, 1, 333], f, |_| 0.0);
            for i in 0..x.len() {
                let there = i.checked_sub(late).map_or(0.0, |k| x[k]);
                assert_eq!(wet[i].to_bits(), f(there).to_bits());
                assert_eq!(dry[i].to_bits(), there.to_bits());
            }
        }
    }

    #[test]
    fn halfway_lines_up_with_a_plugin_that_is_late() {
        let x = noise(9_000);
        // Turned over, half and half is silence, if they line up.
        let half = through(&x, (777, 777), &[128], |v| -v, |_| 0.5);
        assert!(half.iter().all(|v| v.abs() < 1e-7));
        // Said wrong, it isn't, but nothing worse happens.
        let off = through(&x, (700, 777), &[128], |v| -v, |_| 0.5);
        assert!(off.iter().any(|v| v.abs() > 0.1) && off.iter().all(|v| v.abs() < 1.0));
    }

    #[test]
    fn a_moving_blend_sounds_the_same_at_any_block_size_and_never_jumps() {
        let x = vec![1.0; 12_000];
        // As a lane says it: anew every 32 frames.
        let wet = |at: usize| match at - at % 32 {
            0..3_200 => 1.0,
            3_200..6_400 => 0.25,
            at => 1.0 - (at % 640) as f32 / 640.0,
        };
        let play = |b: usize| through(&x, (100, 100), &[b], |v| -v, wet);
        let small = play(32);
        assert!(small == play(16));
        let jump = small[200..].windows(2).map(|w| (w[1] - w[0]).abs());
        let most = jump.fold(0.0, f32::max);
        assert!(most <= 2.0 / 240.0 + 1e-6, "{most}");
    }

    #[test]
    fn what_is_not_a_number_is_silence_and_soon_over() {
        let mut x = noise(2_000);
        x[500] = f32::NAN;
        x[600] = f32::INFINITY;
        let out = through(&x, (50, 50), &[100], |v| v, |_| 0.5);
        assert!(out.iter().all(|v| v.is_finite()));
        assert_eq!(out[1_999], x[1_949]);
        let out = through(&noise(500), (0, 0), &[100], |_| f32::NAN, |_| 0.5);
        assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 0.25));
        assert_eq!(
            [wetness(f32::NAN), wetness(-4.0), wetness(1e9)],
            [1.0, 0.0, 1.0]
        );
    }

    #[test]
    fn a_plugin_can_be_late_by_anything_and_change_it() {
        let huge = DryLine::new(usize::MAX, 512, 48_000.0);
        assert_eq!(huge.late(), 480_000);
        assert!(huge.fits(usize::MAX, 48_000.0));
        let mut line = DryLine::new(100, 256, 48_000.0);
        assert!(line.fits(200, 48_000.0) && !line.fits(5_000, 48_000.0));
        let mut fade = Fade::new(48_000.0);
        let x = noise(1_024);
        let mut got = Vec::new();
        for (k, b) in x.chunks(256).enumerate() {
            let mut b = b.to_vec();
            if k == 2 {
                line.set_late(200);
            }
            line.hear(&[&mut b]);
            line.cross(&mut [&mut b], 0, &mut fade, 0.0);
            got.extend(b);
        }
        assert_eq!(got[512..], x[312..824], "what it heard before counts");
        // Asked for more than there is room for, it's as late as it can be.
        line.set_late(usize::MAX);
        let mut b = [0.5; 256];
        line.hear(&[&mut b]);
        line.cross(&mut [&mut b], 0, &mut fade, 0.5);
        assert!(line.is_whole() && b.iter().all(|v| v.is_finite()));
        line.reset();
        assert!(!line.is_whole());
        // Longer than it takes, or nothing at all.
        let mut long = [0.5; 400];
        line.hear(&[&mut long]);
        line.cross(&mut [&mut long], 0, &mut fade, 0.0);
        assert_eq!(long[256..], [0.5; 144]);
        line.hear(&[]);
        line.cross(&mut [], 0, &mut fade, 0.5);
    }
}
