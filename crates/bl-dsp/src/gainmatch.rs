//! Auto gain-match for an insert (plan §2l): measure short-term loudness
//! (BS.1770) going in and coming out, and trim the output so bypassing the
//! plugin compares at equal loudness. The trim follows slowly, never boosts
//! more than +12 dB, and holds still on silence. Delta listen plays only
//! what the plugin changed: the matched output minus the dry input.
//!
//! Real-time safe: everything is allocated in `new`.

use crate::{db_to_gain, MAX_BLOCK};
use bl_meters::Loudness;

/// The most the trim boosts or cuts, dB.
pub const MAX_BOOST_DB: f32 = 12.0;
pub const MAX_CUT_DB: f32 = -24.0;
/// Below this short-term loudness (in or out) the trim holds still.
pub const SILENCE_LUFS: f64 = -60.0;
/// How long the trim takes to settle most of the way, seconds.
const FOLLOW_S: f32 = 2.0;

pub struct GainMatch {
    rate: f32,
    pre: Loudness,
    post: Loudness,
    /// The dry input of the current block, for delta listen (L then R).
    dry: Box<[f32]>,
    trim_db: f32,
    /// The gain applied at the end of the last block (ramped from here).
    gain: f32,
}

impl GainMatch {
    pub fn new(rate: f64) -> Self {
        let rate = crate::clamp_rate(rate);
        GainMatch {
            rate,
            pre: Loudness::new(rate as f64, 2),
            post: Loudness::new(rate as f64, 2),
            dry: vec![0.0; 2 * MAX_BLOCK].into_boxed_slice(),
            trim_db: 0.0,
            gain: 1.0,
        }
    }

    /// The trim now, dB.
    pub fn trim_db(&self) -> f32 {
        self.trim_db
    }

    pub fn reset(&mut self) {
        self.pre.reset();
        self.post.reset();
        self.trim_db = 0.0;
        self.gain = 1.0;
    }

    /// Before the plugin runs: measure the input and keep it for delta.
    /// Blocks longer than `MAX_BLOCK` are measured but only their start is
    /// kept (callers split blocks to `MAX_BLOCK`).
    pub fn before(&mut self, channels: &[&mut [f32]]) {
        let views: [&[f32]; 2] = match channels {
            [l] => [l, l],
            [l, r, ..] => [l, r],
            [] => return,
        };
        self.pre.process(&views);
        for (c, src) in views.iter().enumerate() {
            let n = src.len().min(MAX_BLOCK);
            self.dry[c * MAX_BLOCK..c * MAX_BLOCK + n].copy_from_slice(&src[..n]);
        }
    }

    /// After the plugin: measure its output, move the trim, and apply it
    /// (`matching`), or ease back to unity. With `delta`, leave only the
    /// difference from the dry input.
    pub fn after(&mut self, channels: &mut [&mut [f32]], matching: bool, delta: bool) {
        let len = channels.first().map_or(0, |c| c.len());
        if len == 0 {
            return;
        }
        {
            let views: [&[f32]; 2] = match &*channels {
                [l] => [l, l],
                [l, r, ..] => [l, r],
                [] => return,
            };
            self.post.process(&views);
        }
        let target = if matching {
            let (i, o) = (self.pre.short_term(), self.post.short_term());
            if i.is_finite() && o.is_finite() && i > SILENCE_LUFS && o > SILENCE_LUFS {
                ((i - o) as f32).clamp(MAX_CUT_DB, MAX_BOOST_DB)
            } else {
                self.trim_db // silence: hold
            }
        } else {
            0.0
        };
        let k = 1.0 - (-(len as f32) / (FOLLOW_S * self.rate)).exp();
        self.trim_db += (target - self.trim_db) * k;
        if !self.trim_db.is_finite() {
            self.trim_db = 0.0;
        }
        let end = db_to_gain(self.trim_db);
        let start = self.gain;
        let step = (end - start) / len as f32;
        for (c, ch) in channels.iter_mut().enumerate() {
            let dry = &self.dry[c.min(1) * MAX_BLOCK..];
            for (i, s) in ch.iter_mut().enumerate() {
                let g = start + step * (i + 1) as f32;
                let wet = *s * g;
                *s = if delta {
                    wet - dry.get(i).copied().unwrap_or(0.0)
                } else {
                    wet
                };
            }
        }
        self.gain = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(buf: &mut [f32], amp: f32, phase: &mut f32) {
        for s in buf {
            *s = amp * phase.sin();
            *phase += 2.0 * std::f32::consts::PI * 1000.0 / 48_000.0;
        }
    }

    /// Run `secs` of a 1 kHz sine at `amp` through a plugin that applies
    /// `plugin_db`; return the trim and the last block's output peak.
    fn run(plugin_db: f32, amp: f32, secs: f32, matching: bool, delta: bool) -> (GainMatch, f32) {
        let mut gm = GainMatch::new(48_000.0);
        let mut l = vec![0.0f32; 512];
        let mut r = vec![0.0f32; 512];
        let mut ph = 0.0;
        let mut peak = 0.0f32;
        for _ in 0..(secs * 48_000.0 / 512.0) as usize {
            sine(&mut l, amp, &mut ph);
            r.copy_from_slice(&l);
            gm.before(&[&mut l, &mut r]);
            for s in l.iter_mut().chain(r.iter_mut()) {
                *s *= db_to_gain(plugin_db);
            }
            gm.after(&mut [&mut l, &mut r], matching, delta);
            peak = l.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        }
        (gm, peak)
    }

    #[test]
    fn a_louder_plugin_is_trimmed_back_to_the_dry_level() {
        let (gm, peak) = run(6.0, 0.25, 20.0, true, false);
        assert!((gm.trim_db() + 6.0).abs() < 0.3, "{}", gm.trim_db());
        assert!((peak - 0.25).abs() < 0.02, "{peak}");
    }

    #[test]
    fn boosts_stop_at_twelve_db() {
        let (gm, _) = run(-30.0, 0.5, 30.0, true, false);
        assert!(
            (gm.trim_db() - MAX_BOOST_DB).abs() < 0.3,
            "{}",
            gm.trim_db()
        );
    }

    #[test]
    fn silence_never_moves_the_trim() {
        let (gm, _) = run(6.0, 0.0, 5.0, true, false);
        assert_eq!(gm.trim_db(), 0.0);
        let (gm, _) = run(6.0, 1e-6, 5.0, true, false);
        assert_eq!(gm.trim_db(), 0.0);
    }

    #[test]
    fn off_means_unity_and_delta_of_a_plain_gain_is_near_silence() {
        let (gm, peak) = run(6.0, 0.25, 5.0, false, false);
        assert_eq!(gm.trim_db(), 0.0);
        assert!((peak - 0.5).abs() < 0.01);
        // Matched, a plugin that only changes level changes nothing.
        let (_, peak) = run(6.0, 0.25, 20.0, true, true);
        assert!(peak < 0.01, "{peak}");
    }

    #[test]
    fn hostile_audio_and_odd_blocks_stay_finite() {
        let mut gm = GainMatch::new(f64::NAN);
        for fill in [f32::NAN, f32::INFINITY, -1e30, 0.0] {
            for len in [0usize, 1, 3, MAX_BLOCK] {
                let mut l = vec![fill; len];
                let mut r = vec![fill; len];
                gm.before(&[&mut l, &mut r]);
                gm.after(&mut [&mut l, &mut r], true, true);
                let mut m = vec![fill; len];
                gm.before(&[&mut m]);
                gm.after(&mut [&mut m], true, false);
                gm.before(&[]);
                gm.after(&mut [], true, false);
            }
            assert!(gm.trim_db().is_finite());
            gm.reset();
        }
    }
}
