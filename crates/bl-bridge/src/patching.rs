//! Clicks drawn out, as the engine plays them (M6 piece 16): a clip with
//! patches goes to it cut where they start and end, and between its
//! recording's parts the patches' own files play. The cuts are exact, as
//! those a musician makes are, so nothing is heard of them and every other
//! sample is the recording's. (A loop, or a stretched clip, reads a copy
//! that was made with the patches in it instead: `bl_project::copies`.)

use super::dress::WHOLE;
use super::ffi::BridgeClip;
use bl_model::Patches;
use bl_project::copies::{patch_id, patch_of, Copies};

/// `b`, which plays its recording as it is, with `patches` over it.
pub(super) fn patched(b: BridgeClip, patches: &Patches, out: &mut Vec<BridgeClip>) {
    let (from, to) = (b.offset, b.offset.saturating_add(b.length));
    let mut at = from;
    for (h, p) in patches.heard_in(from, to) {
        if h.from > at {
            out.push(slice(&b, at - from, h.from - from));
        }
        let mut c = slice(&b, h.from - from, h.to - from);
        c.asset = patch_id(&b.asset, p);
        c.offset = h.from - p.from;
        out.push(c);
        at = h.to;
    }
    match at {
        at if at == from => out.push(b),
        at if at < to => out.push(slice(&b, at - from, to - from)),
        _ => {}
    }
}

/// The recording in place of a patch whose file isn't there.
pub(super) fn or_recording(c: &BridgeClip, copies: &Copies) -> Option<BridgeClip> {
    let (asset, p) = patch_of(&c.asset)?;
    (!copies.has_patch(&p)).then(|| BridgeClip {
        asset: asset.into(),
        offset: c.offset + p.from,
        ..c.clone()
    })
}

/// Samples `x0..x1` of a clip, each as loud as it was: a fade that's cut
/// goes on in the next slice.
fn slice(b: &BridgeClip, x0: i64, x1: i64) -> BridgeClip {
    // Part of a fade of `long`, by how far from its quiet end.
    let part = |long: i64, span: [f64; 2], a: i64, z: i64| {
        let z = z.min(long);
        if a >= z {
            return (0, WHOLE);
        }
        let at = |x: i64| span[0] + (span[1] - span[0]) * x as f64 / long as f64;
        (z - a, [at(a), at(z)])
    };
    let up = part(b.fade_in, b.fade_in_part, x0, x1);
    let down = part(b.fade_out, b.fade_out_part, b.length - x1, b.length - x0);
    let start = b.start + x0;
    // Only its own piece of the gain line, on the same steps.
    let step = b.gain_line_step.max(1);
    let k = |at: i64| {
        let k = (at - b.gain_line_origin).div_euclid(step);
        usize::try_from(k).unwrap_or(0).min(b.gain_line.len())
    };
    let first = k(start);
    let line = &b.gain_line[first..(k(b.start + x1) + 3).min(b.gain_line.len())];
    BridgeClip {
        node: b.node,
        asset: b.asset.clone(),
        start,
        length: x1 - x0,
        offset: b.offset + x0,
        loop_start: 0,
        loop_length: 0,
        gain_db: b.gain_db,
        fade_in: up.0,
        fade_in_shape: b.fade_in_shape.clone(),
        fade_in_part: up.1,
        fade_out: down.0,
        fade_out_shape: b.fade_out_shape.clone(),
        fade_out_part: down.1,
        gain_line: line.to_vec(),
        gain_line_step: b.gain_line_step,
        gain_line_origin: b.gain_line_origin + first as i64 * step,
        notes: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use crate::ffi::BridgeClip;
    use crate::xfade::engine_clips;
    use bl_model::{Clip, Fade, FadeShape, GainPoint, Patch, Patches, Repeat, TempoMap};
    use bl_project::copies::patch_of;
    use proptest::prelude::*;

    fn map() -> TempoMap {
        TempoMap::steady(120.0, Default::default(), 48_000)
    }

    fn patches(all: &[(i64, i64)]) -> Patches {
        let one = |(k, &(from, length)): (usize, &(i64, i64))| Patch {
            from,
            length,
            file: format!("{k:064x}"),
            layer: k as i64,
        };
        Patches::new(all.iter().enumerate().map(one).collect())
    }

    fn clip(p: Patches) -> Clip {
        Clip {
            asset: "a".into(),
            start: 1_000,
            length: 5_000,
            offset: 300,
            fade_in: Fade::new(900, FadeShape::SCurve),
            fade_out: Fade::new(2_000, FadeShape::Concave),
            gain_points: vec![
                GainPoint { at: 0, db: -3.0 },
                GainPoint { at: 4_000, db: 3.0 },
            ],
            patches: p,
            ..Default::default()
        }
    }

    /// What's read at each of a clip's samples, and how loud it is there.
    fn plays(out: &[BridgeClip]) -> Vec<(i64, i64, f64)> {
        let fade = |shape: &str, part, at: f64| {
            Fade {
                length: 0,
                shape: FadeShape::parse(shape).unwrap(),
                part: Some(part),
            }
            .gain(at)
        };
        let mut all = Vec::new();
        for c in out {
            for i in 0..c.length {
                let at = c.start + i;
                let x = (at - c.gain_line_origin) as f64 / c.gain_line_step as f64;
                let (k, t) = (x.floor() as usize, x.fract());
                let line = |k: usize| f64::from(c.gain_line[k.min(c.gain_line.len() - 1)]);
                let mut g = line(k) * (1.0 - t) + line(k + 1) * t;
                if i < c.fade_in {
                    g *= fade(
                        &c.fade_in_shape,
                        c.fade_in_part,
                        i as f64 / c.fade_in as f64,
                    );
                }
                let left = c.length - i;
                if left <= c.fade_out && c.fade_out > 0 {
                    g *= fade(
                        &c.fade_out_shape,
                        c.fade_out_part,
                        left as f64 / c.fade_out as f64,
                    );
                }
                let from = patch_of(&c.asset).map_or(0, |p| p.1.from);
                all.push((at, c.offset + i + from, g));
            }
        }
        all
    }

    #[test]
    fn a_patch_plays_from_its_own_file_between_two_parts_of_the_recording() {
        let out = engine_clips(0, &[clip(patches(&[(800, 40)]))], &map()).0;
        let at: Vec<_> = out.iter().map(|c| (c.start, c.length, c.offset)).collect();
        assert_eq!(at, [(1_000, 500, 300), (1_500, 40, 0), (1_540, 4_460, 840)]);
        assert_eq!(out[1].asset, format!("a!{:064x}+800+40", 0));
        assert_eq!(patch_of(&out[1].asset).unwrap().0, "a");
    }

    #[test]
    fn a_loop_and_a_stretched_clip_ask_for_a_copy_with_the_patches_in_it() {
        let mut c = clip(patches(&[(800, 40), (9_000, 10)]));
        c.repeat = Repeat {
            from: 300,
            length: 1_000,
        };
        let (out, wants) = engine_clips(0, &[c.clone()], &map());
        assert_eq!((out.len(), wants.len()), (1, 1));
        assert_eq!(
            (out[0].offset, out[0].loop_start, out[0].loop_length),
            (0, 0, 1_000)
        );
        assert_eq!(
            wants[0].patches.all().len(),
            1,
            "the other isn't in the loop"
        );
        // One that isn't heard changes nothing.
        c.patches = patches(&[(9_000, 10)]);
        assert!(engine_clips(0, &[c.clone()], &map()).1.is_empty());
        c.repeat = Repeat::default();
        c.stretch.speed = 0.5;
        let bare = engine_clips(
            0,
            &[Clip {
                patches: Patches::default(),
                ..c.clone()
            }],
            &map(),
        )
        .0;
        let with = engine_clips(0, &[c], &map()).0;
        assert_ne!(bare[0].asset, with[0].asset);
    }

    proptest! {
        /// However it's patched, every sample is as loud as without, comes
        /// once, and is of the same place in the recording.
        #[test]
        fn patches_change_nothing_but_which_file_is_read(
            all in prop::collection::vec((0i64..6_000, 1i64..700), 0..12),
        ) {
            let bare = plays(&engine_clips(0, &[clip(Patches::default())], &map()).0);
            let set = patches(&all);
            let out = engine_clips(0, &[clip(set.clone())], &map()).0;
            let with = plays(&out);
            prop_assert_eq!(bare.len(), with.len());
            for (a, b) in bare.iter().zip(&with) {
                prop_assert_eq!((a.0, a.1), (b.0, b.1));
                prop_assert!((a.2 - b.2).abs() < 1e-6, "{a:?} {b:?}");
            }
            let read: i64 = out.iter().filter(|c| c.asset != "a").map(|c| c.length).sum();
            let heard: i64 = set.heard_in(300, 5_300).map(|(h, _)| h.to - h.from).sum();
            prop_assert_eq!(read, heard);
        }
    }
}
