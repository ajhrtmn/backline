//! Time-stretch and transpose, worked out ahead of time (ADR-0009): a loop
//! follows the song's tempo and key with it, in the preview and as a clip.
//! Not for the audio thread.
//!
//! Between hits it is WSOLA: short overlapping pieces, each taken from where
//! it carries on best from the last. Hits themselves are found first and
//! copied as they are to exactly where they belong, so drums keep their
//! punch and stay on the beat. Pitch is a stretch followed by a resample.

use crate::time_map::TimeMap;

/// Slowest and fastest a sound plays.
pub const SPEED_MIN: f64 = 0.25;
pub const SPEED_MAX: f64 = 4.0;
/// Furthest it's transposed, semitones.
pub const TRANSPOSE_MAX: i32 = 24;

/// Play `channels` (equal lengths, at `rate`) at `speed` (1 = as it is),
/// `semitones` up or down. The result is exactly `frames / speed` long,
/// rounded. Bad numbers are kept inside the limits above; samples that
/// aren't finite count as silence.
pub fn stretch(channels: &[Vec<f32>], rate: u32, speed: f64, semitones: i32) -> Vec<Vec<f32>> {
    stretch_while(channels, rate, speed, semitones, &|| true).unwrap_or_default()
}

/// [`stretch`], given up (`None`) soon after `go` says no: somebody
/// clicking through a list of loops only wants the last one.
pub fn stretch_while(
    channels: &[Vec<f32>],
    rate: u32,
    speed: f64,
    semitones: i32,
    go: &dyn Fn() -> bool,
) -> Option<Vec<Vec<f32>>> {
    let len = channels.iter().map(Vec::len).min().unwrap_or(0);
    let speed = if speed.is_finite() {
        speed.clamp(SPEED_MIN, SPEED_MAX)
    } else {
        1.0
    };
    let Some(map) = TimeMap::even(len as u64, (len as f64 / speed).round() as u64) else {
        return Some(vec![Vec::new(); channels.len()]);
    };
    stretch_along(channels, rate, &map, semitones, go)
}

/// Play `channels` as `map` says, `semitones` up or down. The result is
/// exactly as long as the map; channels shorter than it end in silence.
pub fn stretch_along(
    channels: &[Vec<f32>],
    rate: u32,
    map: &TimeMap,
    semitones: i32,
    go: &dyn Fn() -> bool,
) -> Option<Vec<Vec<f32>>> {
    let (len, out_len) = (map.frames_in() as usize, map.frames_out() as usize);
    if channels.is_empty() {
        return Some(Vec::new());
    }
    let semitones = semitones.clamp(-TRANSPOSE_MAX, TRANSPOSE_MAX);
    let clean: Vec<Vec<f32>> = channels
        .iter()
        .map(|c| {
            let mut c: Vec<f32> = c
                .iter()
                .take(len)
                .map(|v| if v.is_finite() { *v } else { 0.0 })
                .collect();
            c.resize(len, 0.0);
            c
        })
        .collect();
    let pitch = 2f64.powf(f64::from(semitones) / 12.0);
    // Long enough that reading it `pitch` times as fast fills `out_len`.
    let mid_len = (out_len as f64 * pitch).round().max(1.0) as usize;
    let longer = if semitones == 0 && map.is_plain() {
        clean
    } else {
        lengthen(&clean, rate, map, mid_len, go)?
    };
    if semitones == 0 {
        return Some(longer);
    }
    longer
        .iter()
        .map(|c| resample(c, mid_len as f64 / out_len as f64, out_len, go))
        .collect()
}

/// Sizes in samples, from the rate.
struct Sizes {
    /// Half a piece: pieces overlap by this much.
    hop: usize,
    /// How far from its ideal place a piece may be taken.
    reach: usize,
    /// The join in front of a hit.
    join: usize,
}

impl Sizes {
    fn at(rate: u32) -> Sizes {
        let s = |ms: f64| ((f64::from(rate.clamp(1_000, 768_000)) * ms / 1000.0) as usize).max(4);
        Sizes {
            hop: s(23.0),
            reach: s(14.0),
            join: s(2.0),
        }
    }
}

/// Where a moment of the recording goes in a result `scale` times as long
/// as its map says (the extra is taken back when the pitch is changed).
struct Course<'a> {
    map: &'a TimeMap,
    scale: f64,
}

impl Course<'_> {
    fn out_of(&self, x: usize) -> usize {
        (self.map.out_of(x as f64) * self.scale).round() as usize
    }
    fn source_of(&self, y: usize) -> usize {
        self.map.source_of(y as f64 / self.scale).max(0.0) as usize
    }
}

/// The same sound over `out_len` samples, at the same pitch.
fn lengthen(
    x: &[Vec<f32>],
    rate: u32,
    map: &TimeMap,
    out_len: usize,
    go: &dyn Fn() -> bool,
) -> Option<Vec<Vec<f32>>> {
    let len = x[0].len();
    let z = Sizes::at(rate);
    let mono = mix(x);
    let course = Course {
        map,
        scale: out_len as f64 / map.frames_out() as f64,
    };
    // Sections start on the hits, each landing exactly where it should.
    let mut starts = vec![0usize];
    for h in hits(&mono, rate) {
        let last = starts[starts.len() - 1];
        if h >= last + 2 * z.hop && h + 2 * z.hop <= len {
            starts.push(h);
        }
    }
    let mut out = vec![vec![0f32; out_len]; x.len()];
    for (k, &a) in starts.iter().enumerate() {
        let b = starts.get(k + 1).copied().unwrap_or(len);
        let from = course.out_of(a).min(out_len);
        let to = if b == len { out_len } else { course.out_of(b) };
        let to = to.min(out_len);
        section(x, &mono, (a, b), (from, to), &course, &z, &mut out, go);
        if !go() {
            return None;
        }
        if k > 0 {
            lead_in(x, a, from, &z, &mut out);
        }
    }
    Some(out)
}

fn mix(x: &[Vec<f32>]) -> Vec<f32> {
    let mut m = x[0].clone();
    for c in &x[1..] {
        for (a, b) in m.iter_mut().zip(c) {
            *a += b;
        }
    }
    m
}

/// Fill `out[from..to]` from `x[a..b]`, starting on `a` exactly. Stops
/// early when `go` says no.
#[allow(clippy::too_many_arguments)] // all of it is what one section needs
fn section(
    x: &[Vec<f32>],
    mono: &[f32],
    (a, b): (usize, usize),
    (from, to): (usize, usize),
    course: &Course,
    z: &Sizes,
    out: &mut [Vec<f32>],
    go: &dyn Fn() -> bool,
) {
    if to <= from {
        return;
    }
    // Where the last piece that still ends inside the section begins.
    let last = b.saturating_sub(2 * z.hop).max(a);
    let mut at = a; // where the current piece is taken from
    let mut o = from; // where it goes
    let mut first = true;
    loop {
        // The piece's first half: faded in over the last one's second half
        // (the section's very first starts at full level).
        let n = z.hop.min(to - o);
        for (c, y) in x.iter().zip(out.iter_mut()) {
            for i in 0..n {
                let g = if first { 1.0 } else { fade(i, z.hop) };
                y[o + i] += c.get(at + i).copied().unwrap_or(0.0) * g;
            }
        }
        first = false;
        o += n;
        if o >= to || !go() {
            return;
        }
        // Its second half fades out under the next piece.
        let carry = at + z.hop;
        let n = z.hop.min(to - o);
        for (c, y) in x.iter().zip(out.iter_mut()) {
            for i in 0..n {
                let g = 1.0 - fade(i, z.hop);
                y[o + i] += c.get(carry + i).copied().unwrap_or(0.0) * g;
            }
        }
        let ideal = course.source_of(o).clamp(a, last);
        at = best(mono, carry, ideal, (a, last), z);
    }
}

/// Raised cosine from 0 to 1 over `n`; it and its mirror always add to 1.
fn fade(i: usize, n: usize) -> f32 {
    let t = (i as f32 + 0.5) / n as f32;
    0.5 - 0.5 * (std::f32::consts::PI * t).cos()
}

/// Near `ideal`, the place whose sound is most like what comes at `carry`,
/// so the overlap adds up instead of cancelling. Inside `lo..=hi`.
fn best(x: &[f32], carry: usize, ideal: usize, (lo, hi): (usize, usize), z: &Sizes) -> usize {
    let n = z.hop.min(x.len().saturating_sub(carry));
    if n == 0 {
        return ideal;
    }
    let want = &x[carry..carry + n];
    let alike = |p: usize, step: usize| -> f32 {
        let Some(c) = x.get(p..p + n) else {
            return f32::MIN;
        };
        let (mut top, mut own) = (0f32, 1e-9f32);
        for (a, b) in want.iter().step_by(step).zip(c.iter().step_by(step)) {
            top += a * b;
            own += b * b;
        }
        top / own.sqrt()
    };
    let (from, to) = (
        ideal.saturating_sub(z.reach).max(lo),
        (ideal + z.reach).min(hi),
    );
    // Coarse first, then every sample around the winner.
    let coarse = (z.hop / 256).max(1);
    let mut top = (f32::MIN, ideal);
    let mut p = from;
    while p <= to {
        let s = alike(p, coarse);
        if s > top.0 {
            top = (s, p);
        }
        p += coarse;
    }
    let mut fine = (f32::MIN, top.1);
    for p in top.1.saturating_sub(coarse).max(from)..=(top.1 + coarse).min(to) {
        let s = alike(p, 1);
        if s > fine.0 {
            fine = (s, p);
        }
    }
    fine.1
}

/// Bring the moment before a hit in under the end of the section before,
/// so the join is smooth and the hit itself untouched.
fn lead_in(x: &[Vec<f32>], a: usize, from: usize, z: &Sizes, out: &mut [Vec<f32>]) {
    let n = z.join.min(a).min(from);
    for (c, y) in x.iter().zip(out.iter_mut()) {
        for i in 0..n {
            let g = fade(i, n);
            let (p, q) = (from - n + i, a - n + i);
            y[p] = y[p] * (1.0 - g) + c[q] * g;
        }
    }
}

/// Where something is struck: a sudden rise in level, a little before its
/// peak. In order, at least 60 ms apart.
fn hits(x: &[f32], rate: u32) -> Vec<usize> {
    let step = (rate as usize / 400).max(8); // 2.5 ms
                                             // The difference signal favours the attack over the body.
    let levels: Vec<f32> = x
        .chunks(step)
        .map(|c| {
            let e: f32 = c.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
            (e / c.len() as f32).sqrt()
        })
        .collect();
    let top = levels.iter().fold(0f32, |a, v| a.max(*v));
    if top <= 1e-6 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut free = 0;
    for i in 1..levels.len() {
        let before = &levels[i.saturating_sub(8)..i];
        let was = before.iter().sum::<f32>() / before.len() as f32;
        if i >= free && levels[i] > top * 0.08 && levels[i] > was * 3.0 {
            // From the start of the step before: the attack is whole.
            out.push((i - 1) * step);
            free = i + 24;
        }
    }
    out
}

/// Read `x` `step` times as fast into `n` samples, with a windowed sinc
/// that keeps out what would fold back. `None` once `go` says no.
fn resample(x: &[f32], step: f64, n: usize, go: &dyn Fn() -> bool) -> Option<Vec<f32>> {
    const HALF: isize = 16;
    let cut = (1.0 / step).min(1.0) * 0.97;
    let half = (HALF as f64 / cut).ceil() as isize;
    // The filter, finely sampled: straight lines between its points.
    const FINE: usize = 256;
    let table: Vec<f32> = (0..=(half as usize + 1) * FINE)
        .map(|i| {
            let t = i as f64 / FINE as f64;
            if t >= half as f64 {
                return 0.0;
            }
            let s = if t == 0.0 {
                cut
            } else {
                (std::f64::consts::PI * t * cut).sin() / (std::f64::consts::PI * t)
            };
            let w = (std::f64::consts::FRAC_PI_2 * t / half as f64)
                .cos()
                .powi(2);
            (s * w) as f32
        })
        .collect();
    let at = |t: f64| -> f32 {
        let p = t.abs() * FINE as f64;
        let i = p as usize;
        match (table.get(i), table.get(i + 1)) {
            (Some(a), Some(b)) => a + (b - a) * (p - i as f64) as f32,
            _ => 0.0,
        }
    };
    (0..n)
        .map(|i| {
            if i % 4_096 == 0 && !go() {
                return None;
            }
            let pos = i as f64 * step;
            let mid = pos.floor() as isize;
            let (from, to) = (
                (mid - half + 1).max(0),
                (mid + half).min(x.len() as isize - 1),
            );
            Some(
                (from..=to)
                    .map(|k| x[k as usize] * at(pos - k as f64))
                    .sum(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    #[test]
    fn a_stretch_nobody_wants_any_more_stops_early() {
        let x = vec![sine(220.0, 3.0)];
        let asked = std::cell::Cell::new(0);
        let count = |most: usize| {
            asked.set(0);
            stretch_while(&x, RATE, 0.8, 3, &|| {
                asked.set(asked.get() + 1);
                asked.get() < most
            })
        };
        assert_eq!(count(usize::MAX).unwrap(), stretch(&x, RATE, 0.8, 3));
        let all = asked.get();
        assert!(all > 50, "asked often enough: {all}");
        // Wherever it's told to stop, it does no more than finish its piece.
        for most in [1, 2, all / 2, all - 1] {
            assert!(count(most).is_none());
            assert!(asked.get() <= most + 1, "{} of {most}", asked.get());
        }
    }

    fn sine(hz: f64, seconds: f64) -> Vec<f32> {
        (0..(seconds * f64::from(RATE)) as usize)
            .map(|i| (0.5 * (std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin()) as f32)
            .collect()
    }
    /// Pitch by counting upward zero crossings away from the ends.
    fn pitch(x: &[f32]) -> f64 {
        let mid = &x[x.len() / 8..x.len() * 7 / 8];
        let mut at = Vec::new();
        for (i, w) in mid.windows(2).enumerate() {
            if w[0] <= 0.0 && w[1] > 0.0 {
                at.push(i as f64 + f64::from(-w[0] / (w[1] - w[0])));
            }
        }
        f64::from(RATE) * (at.len() - 1) as f64 / (at[at.len() - 1] - at[0])
    }
    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }
    fn clicks(every: usize, n: usize) -> Vec<f32> {
        let mut v = vec![0f32; every * n];
        for k in 0..n {
            for i in 0..2_000 {
                let t = i as f32 / 48.0;
                v[k * every + i] = (-t / 6.0).exp() * (i as f32 * 0.9).sin() * 0.8;
            }
        }
        v
    }

    #[test]
    fn as_it_is_changes_nothing() {
        let x = vec![sine(220.0, 0.5), clicks(6_000, 4)];
        assert_eq!(stretch(&x, RATE, 1.0, 0), x);
    }

    #[test]
    fn speed_changes_the_length_and_not_the_pitch() {
        for speed in [0.5, 0.8, 1.1, 1.25, 2.0] {
            for hz in [55.0, 220.0, 1_000.0] {
                let y = stretch(&[sine(hz, 2.0)], RATE, speed, 0);
                assert_eq!(y[0].len(), (2.0 * f64::from(RATE) / speed).round() as usize);
                let cents = 1200.0 * (pitch(&y[0]) / hz).log2();
                assert!(
                    cents.abs() < 5.0,
                    "{hz} Hz at {speed}: {cents:.1} cents out"
                );
                let mid = &y[0][y[0].len() / 8..y[0].len() * 7 / 8];
                let db = 20.0 * (rms(mid) / (0.5 / 2f64.sqrt())).log10();
                assert!(db.abs() < 0.5, "{hz} Hz at {speed}: {db:.2} dB out");
            }
        }
    }

    #[test]
    fn transpose_changes_the_pitch_and_not_the_length() {
        for st in [-12, -5, -1, 1, 3, 6, 12] {
            let y = stretch(&[sine(330.0, 2.0)], RATE, 1.0, st);
            assert_eq!(y[0].len(), 2 * RATE as usize);
            let want = 330.0 * 2f64.powf(f64::from(st) / 12.0);
            let cents = 1200.0 * (pitch(&y[0]) / want).log2();
            assert!(cents.abs() < 5.0, "{st} st: {cents:.1} cents out");
        }
    }

    #[test]
    fn hits_land_on_the_beat_with_their_attack() {
        let every = 24_000;
        let x = clicks(every, 8);
        for speed in [0.75, 0.9, 1.2, 1.5] {
            let y = &stretch(std::slice::from_ref(&x), RATE, speed, 0)[0];
            let gap = every as f64 / speed;
            for k in 0..8 {
                let want = (k as f64 * gap) as usize;
                let near = &y[want.saturating_sub(480)..(want + 1_000).min(y.len())];
                let peak = near.iter().fold(0f32, |a, v| a.max(v.abs()));
                let on = near.iter().position(|v| v.abs() > peak * 0.5).unwrap();
                let from = want.saturating_sub(480);
                let late = (from + on) as f64 - want as f64;
                assert!(late.abs() < 48.0, "hit {k} at {speed}: {late} samples off");
                assert!(peak > 0.7, "hit {k} at {speed} lost its attack: {peak}");
            }
            // And only the hits that were there.
            assert_eq!(hits(y, RATE).len() + 1, 8, "at {speed}");
        }
    }

    #[test]
    fn channels_stay_together() {
        let l = sine(200.0, 1.0);
        let r: Vec<f32> = l.iter().map(|v| v * 0.25).collect();
        let y = stretch(&[l, r], RATE, 1.3, 4);
        for (a, b) in y[0].iter().zip(&y[1]) {
            assert!((a * 0.25 - b).abs() < 1e-4);
        }
    }

    #[test]
    fn hostile_sounds_and_numbers_are_calm() {
        assert!(stretch(&[], RATE, 1.2, 1).is_empty());
        assert_eq!(stretch(&[vec![]], RATE, 1.2, 1), vec![Vec::<f32>::new()]);
        for n in [1, 2, 7, 100, 3_000] {
            for (speed, st) in [
                (0.25, 24),
                (4.0, -24),
                (f64::NAN, 99),
                (-1.0, i32::MIN),
                (1e300, 0),
            ] {
                for rate in [0, 8_000, 48_000, u32::MAX] {
                    let x = vec![vec![0.5f32; n], vec![f32::NAN; n + 3]];
                    let y = stretch(&x, rate, speed, st);
                    assert_eq!(y.len(), 2);
                    assert!(y.iter().flatten().all(|v| v.is_finite()));
                }
            }
        }
    }
}
