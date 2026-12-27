//! What plays while a sound is being stretched (ADR-0012). An engine clip
//! asks for its good copy by name. Until that's there it is cut into the
//! quick copies there are, joined by short crossfades, and where there is
//! none yet nothing plays. Once the good copy comes it's one clip again.

use super::ffi::BridgeClip;
use bl_model::{Fade, FadeShape};
use bl_project::copies::{piece_id, quick_margin, Have};

/// The gain line's step where a clip has none of its own, in samples.
const STEP: i64 = 64;
/// The shortest crossfade at a join reaches this far each way, in samples.
const LEAST: i64 = 16;
/// The finest step of a gain line made here. Where its clip is cut, a fade
/// under two and a half of these (0.4 ms) loses its shape until the good copy
/// is there; a finer line would take more memory than that is worth.
const FINE: i64 = 8;
/// Most entries a gain line made here has.
const MOST: i64 = 1 << 20;

/// `b` with its fades worked into its gain line, for a clip that is cut
/// where it fades.
fn fades_in_line(b: &BridgeClip) -> BridgeClip {
    let mut b = b.clone();
    if b.gain_line.is_empty() {
        b.gain_line_origin = b.start;
        let fades = [b.fade_in, b.fade_out].into_iter().filter(|f| *f > 0);
        let fine = (fades.min().unwrap_or(0) / 16).clamp(FINE, STEP);
        b.gain_line_step = fine.max(b.length / MOST + 1);
        let n = b.length / b.gain_line_step + 2;
        b.gain_line = vec![1.0; n as usize];
    }
    let fade = |shape: &str, part| Fade {
        length: 0,
        shape: FadeShape::parse(shape).unwrap_or_default(),
        part: Some(part),
    };
    let up = fade(&b.fade_in_shape, b.fade_in_part);
    let down = fade(&b.fade_out_shape, b.fade_out_part);
    for (k, g) in b.gain_line.iter_mut().enumerate() {
        let at = b.gain_line_origin + k as i64 * b.gain_line_step - b.start;
        if b.fade_in > 0 && at < b.fade_in {
            *g *= up.gain(at as f64 / b.fade_in as f64) as f32;
        }
        let left = b.length - at;
        if b.fade_out > 0 && left < b.fade_out {
            *g *= down.gain(left as f64 / b.fade_out as f64) as f32;
        }
    }
    no_fade_in(&mut b);
    no_fade_out(&mut b);
    b
}

/// All of a fade's shape.
pub(super) const WHOLE: [f64; 2] = [0.0, 1.0];

/// Without a fade-in, and ready for a whole one.
fn no_fade_in(b: &mut BridgeClip) {
    (b.fade_in, b.fade_in_part) = (0, WHOLE);
}

fn no_fade_out(b: &mut BridgeClip) {
    (b.fade_out, b.fade_out_part) = (0, WHOLE);
}

/// The clips that play `b` with what there is of its sound.
pub(super) fn dress(b: &BridgeClip, have: &Have, rate: u32, out: &mut Vec<BridgeClip>) {
    let pieces = match have {
        Have::Whole => return out.push(b.clone()),
        Have::Pieces(p) => p,
    };
    let margin = quick_margin(rate);
    // Where a piece's file starts.
    let file = |from: i64| from.saturating_sub(margin).max(0);
    if b.loop_length > 0 {
        let end = b.loop_start + b.loop_length;
        let whole = pieces.iter().find(|p| p.0 <= b.loop_start && p.1 >= end);
        if let Some(&(from, _)) = whole {
            let mut c = b.clone();
            c.asset = piece_id(&b.asset, from);
            c.loop_start -= file(from);
            out.push(c);
        }
        return;
    }
    let (from, to) = (b.offset, b.offset + b.length);
    let mine: Vec<(i64, i64, i64)> = pieces
        .iter()
        .map(|&(f, t)| (f, f.max(from), t.min(to)))
        .filter(|(_, a, z)| a < z)
        .collect();
    let joined = |k: usize| k + 1 < mine.len() && mine[k].2 == mine[k + 1].1;
    // Joins stay out of the clip's own fades. Where one can't, the fades go
    // into the gain line, which carries on across it.
    let (up, down) = (from + b.fade_in, to - b.fade_out);
    let cut_in_fade = mine.iter().enumerate().any(|(k, &(_, a, z))| {
        let starts = a > from && !(k > 0 && joined(k - 1)) && a < up;
        let ends = z < to && !joined(k) && z > down;
        let crossed = joined(k) && join(z, (up, down), margin).is_none();
        starts || ends || crossed || a > down || z < up
    });
    let faded;
    let (b, inside) = if cut_in_fade {
        faded = fades_in_line(b);
        (&faded, (from, to))
    } else {
        (b, (up, down))
    };
    // The middle of the join after clip `k`, and how far it reaches.
    let after = |k: usize| {
        let at = mine[k].2;
        join(at, inside, margin).unwrap_or((at, (at - from).min(to - at).min(margin / 2)))
    };
    let own = margin.min((to - from) / 4);
    for (k, &(first, a, z)) in mine.iter().enumerate() {
        let mut c = b.clone();
        c.asset = piece_id(&b.asset, first);
        // Into the next with a crossfade in the middle; where there's
        // nothing beside it, a short fade of its own.
        let (mut a, mut z) = (a, z);
        if a > from {
            no_fade_in(&mut c);
            c.fade_in_shape = FadeShape::Linear.as_str().into();
            c.fade_in = own;
            if k > 0 && joined(k - 1) {
                let (at, half) = after(k - 1);
                (a, c.fade_in) = (at - half, 2 * half);
            }
        }
        if z < to {
            no_fade_out(&mut c);
            c.fade_out_shape = FadeShape::Linear.as_str().into();
            c.fade_out = own;
            if joined(k) {
                let (at, half) = after(k);
                (z, c.fade_out) = (at + half, 2 * half);
            }
        }
        if a >= z {
            continue;
        }
        c.start = b.start + (a - from);
        c.length = z - a;
        c.offset = a - file(first);
        c.fade_out = c.fade_out.clamp(0, c.length);
        c.fade_in = c.fade_in.clamp(0, c.length - c.fade_out);
        out.push(c);
    }
}

/// Where in its sound an engine clip starts, whichever copy it reads. A
/// loop's offset counts from the loop, which is the same in both.
pub(super) fn offset_in_sound(c: &BridgeClip, rate: u32) -> i64 {
    let piece = c.asset.split_once('~').and_then(|p| p.1.parse().ok());
    match piece {
        Some(from) if c.loop_length == 0 => {
            c.offset + i64::max(0, i64::saturating_sub(from, quick_margin(rate)))
        }
        _ => c.offset,
    }
}

/// The good copy has come while quick ones play: they go on to a little past
/// `at`, and there it takes over with a crossfade. `playing` is what plays
/// `b` now. None if it can simply take over, as when nothing of it is heard.
/// Gives where the quick copies are done with.
pub(super) fn hand_over(
    b: &BridgeClip,
    playing: &[&BridgeClip],
    at: i64,
    rate: u32,
    out: &mut Vec<BridgeClip>,
) -> Option<i64> {
    let half = quick_margin(rate) / 2;
    // Under way already: it stays where it was put.
    let put = playing.iter().find(|c| c.asset == b.asset);
    let here = match put {
        Some(c) => c.start + half,
        // Time enough for the engine to have it ready.
        None => at + i64::from(rate) / 4,
    };
    // Someone went back meanwhile: the quick copies may not cover it.
    if here - at > i64::from(rate) / 4 {
        return None;
    }
    if here + half <= at || here - half <= b.start || here + half >= b.start + b.length {
        return None;
    }
    let from = out.len();
    for q in playing.iter().filter(|c| c.asset != b.asset) {
        if q.start >= here - half {
            continue;
        }
        let end = q.start + q.length;
        let mut q = (*q).clone();
        if end >= here + half {
            q = cut(&q, q.start, here + half);
            (q.fade_out, q.fade_out_shape) = (2 * half, FadeShape::Linear.as_str().into());
            q.fade_in = q.fade_in.min(q.length - q.fade_out);
        } else if q.start <= at && at < end {
            // The one heard now stops before the good copy could be ready.
            out.truncate(from);
            return None;
        }
        out.push(q);
    }
    if out.len() == from {
        return None;
    }
    let mut c = cut(b, here - half, b.start + b.length);
    (c.fade_in, c.fade_in_shape) = (2 * half, FadeShape::Linear.as_str().into());
    c.fade_out = c.fade_out.min(c.length - c.fade_in);
    out.push(c);
    Some(here + half)
}

/// Only `from..to` of a clip. A fade it cuts goes into the gain line.
fn cut(b: &BridgeClip, from: i64, to: i64) -> BridgeClip {
    let end = b.start + b.length;
    let mut c = if from > b.start && from < b.start + b.fade_in || to < end && to > end - b.fade_out
    {
        fades_in_line(b)
    } else {
        b.clone()
    };
    if from > b.start {
        no_fade_in(&mut c);
    }
    if to < end {
        no_fade_out(&mut c);
    }
    c.offset += from - b.start;
    (c.start, c.length) = (from, to - from);
    c
}

/// Where a join near `at` goes, and how far its crossfade reaches each way,
/// to stay between `lo` and `hi`. Both files have `margin` more around
/// `at`, so it can move a little. None if that isn't enough.
fn join(at: i64, (lo, hi): (i64, i64), margin: i64) -> Option<(i64, i64)> {
    let half = (margin / 2).min((hi - lo) / 2);
    // A shorter one can move further.
    [half, half / 4].into_iter().find_map(|h| {
        let to = at.clamp(lo + h, (hi - h).max(lo + h));
        (h >= LEAST && (to - at).abs() + h <= margin).then_some((to, h))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const RATE: u32 = 48_000;

    fn clip(start: i64, length: i64, offset: i64) -> BridgeClip {
        super::super::bridge_clip(
            0,
            &bl_model::Clip {
                asset: "a@x".into(),
                start,
                length,
                offset,
                ..Default::default()
            },
        )
    }

    fn dressed(b: &BridgeClip, pieces: &[(i64, i64)]) -> Vec<BridgeClip> {
        let mut out = Vec::new();
        dress(b, &Have::Pieces(pieces.to_vec()), RATE, &mut out);
        out
    }

    /// The gain with which song sample `at` is heard, and that each clip
    /// plays the sound's right sample there.
    fn heard(clips: &[BridgeClip], at: i64, sample: i64) -> f64 {
        let mut sum = 0.0;
        for c in clips {
            let into = at - c.start;
            if into < 0 || into >= c.length {
                continue;
            }
            let first: i64 = c.asset.split_once('~').unwrap().1.parse().unwrap();
            assert_eq!(c.offset + into + (first - 480).max(0), sample);
            let shape = |s: &str| FadeShape::parse(s).unwrap();
            let mut g = 1.0;
            if into < c.fade_in {
                g *= shape(&c.fade_in_shape).gain((into as f64 + 0.5) / c.fade_in as f64);
            }
            if c.length - into <= c.fade_out {
                let left = (c.length - into) as f64 - 0.5;
                g *= shape(&c.fade_out_shape).gain(left / c.fade_out as f64);
            }
            if !c.gain_line.is_empty() {
                let k = (at - c.gain_line_origin) as f64 / c.gain_line_step as f64;
                let i = k as usize;
                let (x, y) = (c.gain_line[i], c.gain_line[i + 1]);
                g *= f64::from(x) + f64::from(y - x) * k.fract();
            }
            sum += g;
        }
        sum
    }

    #[test]
    fn the_good_copy_is_one_clip_and_no_copy_is_none() {
        let b = clip(100, 48_000, 0);
        let mut out = Vec::new();
        dress(&b, &Have::Whole, RATE, &mut out);
        assert_eq!((out.len(), out[0].asset.as_str()), (1, "a@x"));
        assert!(dressed(&b, &[]).is_empty());
        assert!(dressed(&b, &[(48_000, 90_000)]).is_empty());
    }

    #[test]
    fn the_good_copy_takes_over_a_little_ahead_with_a_crossfade() {
        let b = clip(1_000, 900_000, 5_000);
        let quick = dressed(&b, &[(0, 100_000), (100_000, 300_000)]);
        let playing: Vec<&BridgeClip> = quick.iter().collect();
        let mut out = Vec::new();
        let done = hand_over(&b, &playing, 50_000, RATE, &mut out).unwrap();
        assert_eq!(done, 50_000 + 12_000 + 240);
        assert_eq!(out.len(), 2, "what comes later is the good copy's");
        assert_eq!(out[1].asset, "a@x");
        for at in [
            1_000, 30_000, 61_700, 61_761, 62_000, 62_239, 62_300, 890_000,
        ] {
            let g: f64 = out
                .iter()
                .filter(|c| c.start <= at && at < c.start + c.length)
                .map(|c| {
                    let into = at - c.start;
                    let left = c.length - into;
                    let mut g = 1.0f64;
                    if into < c.fade_in {
                        g *= (into as f64 + 0.5) / c.fade_in as f64;
                    }
                    if left <= c.fade_out {
                        g *= (left as f64 - 0.5) / c.fade_out as f64;
                    }
                    g
                })
                .sum();
            assert!((g - 1.0).abs() < 0.01, "{g} at {at}");
        }
        // Looked at again before it's done, nothing moves; after, one clip.
        let now: Vec<&BridgeClip> = out.iter().collect();
        let mut again = Vec::new();
        assert_eq!(hand_over(&b, &now, 60_000, RATE, &mut again), Some(done));
        assert_eq!(format!("{again:?}"), format!("{out:?}"));
        assert_eq!(hand_over(&b, &now, done, RATE, &mut Vec::new()), None);
        // Back to the start meanwhile: all of the good copy, from there.
        assert_eq!(hand_over(&b, &now, 1_000, RATE, &mut Vec::new()), None);
        // Nothing of it heard, or the quick copy ends too soon: at once.
        for at in [950_000, 299_000 - 4_000] {
            assert_eq!(hand_over(&b, &playing, at, RATE, &mut Vec::new()), None);
        }
    }

    #[test]
    fn a_loop_plays_from_a_piece_that_has_all_of_it() {
        let mut b = clip(0, 96_000, 5);
        (b.loop_start, b.loop_length) = (10_000, 20_000);
        assert!(dressed(&b, &[(10_000, 29_999)]).is_empty());
        let c = &dressed(&b, &[(10_000, 30_000)])[0];
        assert_eq!((c.loop_start, c.loop_length, c.offset), (480, 20_000, 5));
        assert_eq!(c.asset, "a@x~10000");
    }

    /// The shortest fade a gain line keeps the shape of, by the test below.
    const SHAPED: i64 = 20;

    #[test]
    fn a_gain_line_keeps_a_fades_shape_wherever_its_steps_fall() {
        let line = |c: &BridgeClip, at: i64| {
            let k = (at - c.gain_line_origin) as f64 / c.gain_line_step as f64;
            let (x, y) = (c.gain_line[k as usize], c.gain_line[k as usize + 1]);
            f64::from(x) + f64::from(y - x) * k.fract()
        };
        for fade in (SHAPED..300).chain([1_000, 1_024, 5_000]) {
            for more in 0..STEP {
                let mut b = clip(0, 20_000 + more, 0);
                (b.fade_in, b.fade_out) = (fade, fade);
                b.fade_in_shape = "convex".into();
                b.fade_out_shape = "s-curve".into();
                let c = fades_in_line(&b);
                for n in 0..fade + STEP {
                    let x = ((n as f64 + 0.5) / fade as f64).min(1.0);
                    let (up, down) = (line(&c, n), line(&c, b.length - 1 - n));
                    let (up, down) = (
                        up - FadeShape::Convex.gain(x),
                        down - FadeShape::SCurve.gain(x),
                    );
                    assert!(
                        up.abs() < 0.12 && down.abs() < 0.12,
                        "{fade}, {more}, {n}: {up} {down}"
                    );
                }
            }
        }
    }

    proptest! {
        /// Cut anywhere, a clip with its fades sounds as it does whole.
        #[test]
        fn cut_into_pieces_a_clip_is_as_loud_as_whole(
            cuts in prop::collection::btree_set(2_000i64..300_000, 1..6),
            (start, length, offset) in (0i64..90_000, 5_000i64..200_000, 0i64..50_000),
            (fade_in, fade_out) in (0.0f64..0.5, 0.0f64..0.5),
        ) {
            let mut b = clip(start, length, offset);
            b.fade_in = (length as f64 * fade_in) as i64;
            b.fade_out = (length as f64 * fade_out) as i64;
            b.fade_in_shape = "convex".into();
            b.fade_out_shape = "s-curve".into();
            let mut at: Vec<i64> = cuts.into_iter().collect();
            at.dedup_by(|a, b| *a - *b < 1_000);
            let mut ends = vec![0];
            ends.extend(at);
            ends.push(400_000);
            let pieces: Vec<(i64, i64)> = ends.windows(2).map(|w| (w[0], w[1])).collect();
            let got = dressed(&b, &pieces);
            for into in (0..length).step_by(331) {
                let short = |fade: i64, near: i64| (1..SHAPED).contains(&fade) && near <= fade + FINE;
                if short(b.fade_in, into) || short(b.fade_out, length - into) {
                    continue;
                }
                let mut want = 1.0;
                if into < b.fade_in {
                    want *= FadeShape::Convex.gain((into as f64 + 0.5) / b.fade_in as f64);
                }
                if length - into <= b.fade_out {
                    let left = (length - into) as f64 - 0.5;
                    want *= FadeShape::SCurve.gain(left / b.fade_out as f64);
                }
                let g = heard(&got, start + into, offset + into);
                prop_assert!((g - want).abs() < 0.12, "at {into}: {g}, not {want}");
            }
        }
    }
}
