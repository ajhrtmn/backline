//! What plays while a sound is being stretched (ADR-0012). An engine clip
//! asks for its good copy by name. Until that's there it is cut into the
//! quick copies there are, joined by short crossfades, and where there is
//! none yet nothing plays. Once the good copy comes it's one clip again.

use super::ffi::BridgeClip;
use bl_model::FadeShape;
use bl_project::copies::{piece_id, quick_margin, Have};

/// The gain line's step where a clip has none of its own, in samples.
const STEP: i64 = 64;
/// Most entries a gain line made here has.
const MOST: i64 = 1 << 20;

/// `b` with its fades worked into its gain line, for a clip that is cut
/// where it fades.
fn fades_in_line(b: &BridgeClip) -> BridgeClip {
    let mut b = b.clone();
    if b.gain_line.is_empty() {
        b.gain_line_origin = b.start;
        b.gain_line_step = STEP.max(b.length / MOST + 1);
        let n = b.length / b.gain_line_step + 2;
        b.gain_line = vec![1.0; n as usize];
    }
    let shape = |s: &str| FadeShape::parse(s).unwrap_or_default();
    let (up, down) = (shape(&b.fade_in_shape), shape(&b.fade_out_shape));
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
    (b.fade_in, b.fade_out) = (0, 0);
    b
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
    let cut_in_fade = mine.iter().any(|&(_, a, z)| {
        (a > from && a < from + b.fade_in)
            || (z < from + b.fade_in)
            || (z < to && z > to - b.fade_out)
            || (a > to - b.fade_out)
    });
    let faded;
    let b = if cut_in_fade {
        faded = fades_in_line(b);
        &faded
    } else {
        b
    };
    let half = margin / 2;
    for (k, &(first, a, z)) in mine.iter().enumerate() {
        let mut c = b.clone();
        c.asset = piece_id(&b.asset, first);
        let joined = |i: usize, at: i64, end: bool| {
            mine.get(i)
                .is_some_and(|p| if end { p.2 == at } else { p.1 == at })
        };
        // Into the next with a crossfade in the middle; where there's
        // nothing beside it, a short fade of its own.
        let (mut a, mut z) = (a, z);
        if a > from {
            c.fade_in_shape = FadeShape::Linear.as_str().into();
            if k > 0 && joined(k - 1, a, true) {
                a = (a - half).max(from);
            }
            c.fade_in = 2 * half;
        }
        if z < to {
            c.fade_out_shape = FadeShape::Linear.as_str().into();
            if joined(k + 1, z, false) {
                z = (z + half).min(to);
            }
            c.fade_out = 2 * half;
        }
        c.start = b.start + (a - from);
        c.length = z - a;
        c.offset = a - file(first);
        c.fade_out = c.fade_out.clamp(0, c.length);
        c.fade_in = c.fade_in.clamp(0, c.length - c.fade_out);
        out.push(c);
    }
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
    fn a_loop_plays_from_a_piece_that_has_all_of_it() {
        let mut b = clip(0, 96_000, 5);
        (b.loop_start, b.loop_length) = (10_000, 20_000);
        assert!(dressed(&b, &[(10_000, 29_999)]).is_empty());
        let c = &dressed(&b, &[(10_000, 30_000)])[0];
        assert_eq!((c.loop_start, c.loop_length, c.offset), (480, 20_000, 5));
        assert_eq!(c.asset, "a@x~10000");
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
