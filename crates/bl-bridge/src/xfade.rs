//! Crossfades reach the engine (plan §2p). bl-model works out where clips
//! on a track overlap; here each overlap becomes a fade-out on the earlier
//! clip and a fade-in on the later one, in the crossfade's shape, so the
//! engine never plays both at full level. A clip placed entirely inside a
//! longer one hides only that stretch: the longer clip is split, fades out
//! under the shorter one, and plays again after it (the model keeps it
//! whole; this is only what the engine is given).

use super::bridge_clip;
use super::ffi::BridgeClip;
use bl_model::{crossfades, Clip};

/// Crossfades looked at per track; past this, clips play as they are (a
/// hostile song can't make this slow).
const MAX_CROSSFADES: usize = 20_000;

/// One track's clips as the engine plays them.
pub(super) fn engine_clips(node: u32, clips: &[Clip]) -> Vec<BridgeClip> {
    // (which clip, the piece of it the engine gets)
    let mut pieces: Vec<(usize, BridgeClip)> = clips
        .iter()
        .enumerate()
        .map(|(i, c)| (i, bridge_clip(node, c)))
        .collect();
    let index: std::collections::HashMap<&bl_model::ClipId, usize> =
        clips.iter().enumerate().map(|(i, c)| (&c.id, i)).collect();
    for x in crossfades(clips).iter().take(MAX_CROSSFADES) {
        let (Some(&a), Some(&b)) = (index.get(&x.out_clip), index.get(&x.in_clip)) else {
            continue;
        };
        if x.length <= 0 {
            continue;
        }
        let shape = x.shape.as_str();
        let end = x.start.saturating_add(x.length);
        // The later clip fades in over the crossfade.
        if let Some((_, p)) = pieces
            .iter_mut()
            .find(|(i, p)| *i == b && p.start == clips[b].start)
        {
            if x.length > p.fade_in {
                p.fade_in = x.length;
                p.fade_in_shape = shape.into();
            }
        }
        // The earlier clip: the piece of it playing where the crossfade starts.
        let Some(k) = pieces.iter().position(|(i, p)| {
            *i == a && p.start <= x.start && x.start < p.start.saturating_add(p.length)
        }) else {
            continue;
        };
        let piece_end = pieces[k].1.start.saturating_add(pieces[k].1.length);
        if piece_end > end {
            // Nested: what's left after the later clip plays again.
            let p = &mut pieces[k].1;
            let cut = end - p.start;
            let mut rest = p.clone();
            rest.start = end;
            rest.length = piece_end - end;
            rest.offset = p.offset.saturating_add(cut);
            rest.fade_in = 0;
            p.length = cut;
            p.fade_out = 0;
            pieces.push((a, rest));
        }
        let p = &mut pieces[k].1;
        if x.length > p.fade_out {
            p.fade_out = x.length;
            p.fade_out_shape = shape.into();
        }
    }
    // Fades fit inside each piece; the crossfade's end wins over a fade-in.
    pieces
        .into_iter()
        .map(|(_, mut p)| {
            p.length = p.length.max(0);
            p.fade_out = p.fade_out.clamp(0, p.length);
            p.fade_in = p.fade_in.clamp(0, p.length - p.fade_out);
            p
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::{NodeKind, Project};

    /// Clips on one track, from (start, length) pairs, all of one asset.
    fn track(spans: &[(i64, i64)]) -> Vec<Clip> {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "T").unwrap();
        for &(s, l) in spans {
            let c = Clip {
                asset: "a".into(),
                start: s,
                length: l,
                ..Default::default()
            };
            p.add_clip(t, &c).unwrap();
        }
        p.snapshot().roots[0].clips.clone()
    }

    #[test]
    fn an_overlap_fades_one_out_and_the_other_in() {
        let out = engine_clips(0, &track(&[(0, 100), (50, 100)]));
        assert_eq!(out.len(), 2);
        let a = out.iter().find(|c| c.start == 0).unwrap();
        let b = out.iter().find(|c| c.start == 50).unwrap();
        assert_eq!((a.length, a.fade_out), (100, 50));
        assert_eq!((b.length, b.fade_in), (100, 50));
        assert_eq!(a.fade_out_shape, b.fade_in_shape);
    }

    #[test]
    fn a_clip_inside_another_hides_only_its_stretch() {
        let out = engine_clips(0, &track(&[(0, 300), (100, 100)]));
        assert_eq!(out.len(), 3);
        let first = out.iter().find(|c| c.start == 0).unwrap();
        let inner = out.iter().find(|c| c.start == 100).unwrap();
        let rest = out.iter().find(|c| c.start == 200).unwrap();
        assert_eq!((first.length, first.fade_out), (200, 100));
        assert_eq!(inner.fade_in, 100);
        assert_eq!((rest.length, rest.offset, rest.fade_in), (100, 200, 0));
    }

    #[test]
    fn butting_and_apart_clips_are_untouched() {
        let out = engine_clips(0, &track(&[(0, 100), (100, 100), (500, 10)]));
        assert!(out.iter().all(|c| c.fade_in == 0 && c.fade_out == 0));
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn piles_of_overlaps_stay_sane() {
        // A deterministic jumble: same starts, nesting, chains, tiny clips.
        let mut seed = 0x2545_f491u64;
        let mut next = |m: i64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % m as u64) as i64
        };
        for _ in 0..40 {
            let spans: Vec<(i64, i64)> = (0..30).map(|_| (next(2_000), 1 + next(600))).collect();
            let clips = track(&spans);
            for c in engine_clips(0, &clips) {
                assert!(c.length >= 0 && c.start >= 0 && c.offset >= 0);
                assert!(c.fade_in >= 0 && c.fade_out >= 0);
                assert!(c.fade_in + c.fade_out <= c.length, "{c:?}");
            }
        }
    }

    #[test]
    fn two_thousand_overlapping_clips_map_quickly() {
        let spans: Vec<(i64, i64)> = (0..2_000).map(|i| (i * 1_000, 1_500)).collect();
        let clips = track(&spans);
        let t = std::time::Instant::now();
        let out = engine_clips(0, &clips);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        assert_eq!(out.len(), 2_000);
        if !cfg!(debug_assertions) {
            assert!(ms < 50.0, "{ms:.1} ms");
        }
    }
}
