//! Overlapping clips reach the engine (plan §2p). bl-model's layout says
//! which clip plays where (the one placed or moved last, on top) and where
//! the short crossfades at the joins sit (parts.rs). Here each part that
//! plays becomes an engine clip, reaching into the hidden clip's audio for
//! its crossfade, so a join never clicks and the clip underneath never
//! plays at full level under the top one. MIDI clips play as they are.
//! A looped clip goes round inside its piece (loops.rs). What a piece reads,
//! the recording or a stretched copy of it, bl-model's courses say.

use super::bridge_clip;
use super::ffi::BridgeClip;
use super::loops::{go_round, heard_notes};
use super::patching::patched;
use bl_model::{courses, parts, Clip, Sound, TempoMap};
use bl_project::copies::{self, copy_id, Use, Want};

/// One track's clips as the engine plays them, in the song's time, and the
/// stretched copies they need. Muted ones stay in the song and don't play,
/// but count for what the others read: muting a piece of a cut clip leaves
/// the stretched sound of the rest as it was.
pub(super) fn engine_clips(
    node: u32,
    all: &[Clip],
    map: &TempoMap,
) -> (Vec<BridgeClip>, Vec<Want>) {
    let heard = courses(all, map);
    let plays = |c: &Clip| !c.muted;
    let heard: Vec<_> = heard.into_iter().zip(all).filter(|x| plays(x.1)).collect();
    let playing: Vec<Clip> = all.iter().filter(|c| plays(c)).cloned().collect();
    let clips = &playing[..];
    let mut out: Vec<BridgeClip> = clips
        .iter()
        .filter(|c| !c.notes.is_empty() || c.asset.is_empty())
        .map(|c| {
            let mut b = bridge_clip(node, c);
            if let Some(notes) = heard_notes(c, map) {
                b.notes = notes;
                b.offset = 0;
            }
            b
        })
        .collect();
    let mut wants = Vec::new();
    for p in parts(clips, map.rate()) {
        let c = &clips[p.clip];
        let (course, patches) = &copies::heard(c, &heard[p.clip].0);
        let (start, end) = (p.start, p.end);
        let mut b = bridge_clip(node, c);
        b.fade_in = p.fade_in.length;
        b.fade_in_shape = p.fade_in.shape.as_str().into();
        b.fade_in_part = p.fade_in.span();
        b.fade_out = p.fade_out.length;
        b.fade_out_shape = p.fade_out.shape.as_str().into();
        b.fade_out_part = p.fade_out.span();
        b.start = start;
        b.length = end - start;
        let into = start - c.start;
        b.offset = course.offset.saturating_add(into);
        b.asset = copy_id(
            &c.asset,
            &course.sound,
            c.stretch.transpose,
            patches,
            map.rate(),
        );
        if b.asset != c.asset {
            wants.push(Want {
                id: b.asset.clone(),
                asset: c.asset.clone(),
                sound: course.sound.clone(),
                transpose: c.stretch.transpose,
                patches: patches.clone(),
                uses: vec![Use {
                    start,
                    end,
                    offset: b.offset,
                    repeat: course.repeat,
                }],
            });
        }
        if course.repeat.length > 0 {
            go_round(course, into, &mut b);
        }
        match course.sound {
            Sound::Recording => patched(b, patches, &mut out),
            _ => out.push(b),
        }
    }
    (out, wants)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::{NodeKind, Project};

    fn at(rate: u32) -> TempoMap {
        TempoMap::steady(120.0, Default::default(), rate)
    }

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
        p.snapshot().roots[0].clips.to_vec()
    }

    // At 8 kHz a join's crossfade is 80 samples.
    const RATE: u32 = 8000;

    #[test]
    fn the_top_clip_plays_and_the_join_crossfades_briefly() {
        // B placed last, on top from 400: A plays on under it for 80.
        let out = engine_clips(0, &track(&[(0, 800), (400, 800)]), &at(RATE)).0;
        assert_eq!(out.len(), 2);
        let a = out.iter().find(|c| c.start == 0).unwrap();
        let b = out.iter().find(|c| c.start == 400).unwrap();
        assert_eq!((a.length, a.fade_out), (480, 80));
        assert_eq!((b.length, b.offset, b.fade_in), (800, 0, 80));
        assert_eq!(a.fade_out_shape, b.fade_in_shape);
    }

    #[test]
    fn a_clip_inside_another_hides_only_its_stretch() {
        let out = engine_clips(0, &track(&[(0, 2400), (800, 800)]), &at(RATE)).0;
        assert_eq!(out.len(), 3);
        let first = out.iter().find(|c| c.start == 0).unwrap();
        let inner = out.iter().find(|c| c.start == 800).unwrap();
        let rest = out.iter().find(|c| c.offset > 0).unwrap();
        // The long clip runs 80 under the short one at each end.
        assert_eq!((first.length, first.fade_out), (880, 80));
        assert_eq!((inner.length, inner.fade_in, inner.fade_out), (800, 80, 80));
        assert_eq!(
            (rest.start, rest.length, rest.offset, rest.fade_in),
            (1520, 880, 1520, 80)
        );
    }

    #[test]
    fn gain_lines_become_tables_every_piece_shares() {
        let mut c = track(&[(1000, 10_000)])[0].clone();
        assert!(
            engine_clips(0, std::slice::from_ref(&c), &at(RATE)).0[0]
                .gain_line
                .is_empty(),
            "flat: none"
        );
        c.gain_points = vec![
            bl_model::GainPoint { at: 0, db: 0.0 },
            bl_model::GainPoint {
                at: 9_999,
                db: -12.0,
            },
        ];
        let b = &engine_clips(0, std::slice::from_ref(&c), &at(RATE)).0[0];
        assert_eq!((b.gain_line_step, b.gain_line_origin), (64, 960));
        assert_eq!(b.gain_line.len() as i64, (1000 - 960 + 10_000) / 64 + 2);
        assert!((b.gain_line[0] - 1.0).abs() < 1e-6);
        assert!((b.gain_line.last().unwrap() - 0.251).abs() < 0.01);
        assert!(b
            .gain_line
            .iter()
            .all(|g| g.is_finite() && *g > 0.0 && *g <= 1.0));
        // A clip on top in the middle: both pieces of the long one share it.
        let mut over = track(&[(4000, 1000)])[0].clone();
        over.id = bl_model::ClipId("over".into());
        over.layer = c.layer + 1;
        let out = engine_clips(0, &[c.clone(), over], &at(RATE)).0;
        let long: Vec<_> = out.iter().filter(|p| p.gain_line_origin == 960).collect();
        assert_eq!(long.len(), 2);
        assert!(long.iter().all(|p| p.gain_line == b.gain_line));
        // Very long: the step grows so the table stays bounded.
        c.length = 1 << 40;
        let big = &engine_clips(0, std::slice::from_ref(&c), &at(RATE)).0[0];
        assert!(big.gain_line.len() <= (1 << 20) + 2);
    }

    #[test]
    fn butting_and_apart_clips_are_untouched() {
        let out = engine_clips(0, &track(&[(0, 100), (100, 100), (500, 10)]), &at(RATE)).0;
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
            for c in engine_clips(0, &clips, &at(48_000)).0 {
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
        let out = engine_clips(0, &clips, &at(48_000)).0;
        let ms = t.elapsed().as_secs_f64() * 1e3;
        assert_eq!(out.len(), 2_000);
        if !cfg!(debug_assertions) {
            assert!(ms < 50.0, "{ms:.1} ms");
        }
    }
}
