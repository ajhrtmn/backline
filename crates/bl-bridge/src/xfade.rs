//! Overlapping clips reach the engine (plan §2p). bl-model's layout says
//! which clip plays where (the one placed or moved last, on top) and where
//! the short crossfades at the joins sit. Here each piece of a clip that
//! plays becomes an engine clip, reaching into the hidden clip's audio for
//! its crossfade, so a join never clicks and the clip underneath never
//! plays at full level under the top one. MIDI clips play as they are.
//! A looped clip goes round inside its piece (loops.rs). What a piece reads,
//! the recording or a stretched copy of it, bl-model's courses say.

use super::bridge_clip;
use super::ffi::BridgeClip;
use super::loops::{go_round, heard_notes};
use bl_model::{courses, layout, Clip, TempoMap};
use bl_project::copies::{copy_id, Use, Want};

/// One track's clips as the engine plays them, in the song's time, and the
/// stretched copies they need.
pub(super) fn engine_clips(
    node: u32,
    clips: &[Clip],
    map: &TempoMap,
) -> (Vec<BridgeClip>, Vec<Want>) {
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
    let l = layout(clips, map.rate());
    let heard = courses(clips, map);
    let by_id: std::collections::HashMap<&bl_model::ClipId, _> =
        clips.iter().zip(&heard).map(|c| (&c.0.id, c)).collect();
    let mut wants = Vec::new();
    for (k, piece) in l.pieces.iter().enumerate() {
        let Some(&(c, course)) = by_id.get(&piece.clip) else {
            continue;
        };
        let (mut start, mut end) = (piece.start, piece.end);
        let mut b = bridge_clip(node, c);
        b.fade_in = 0;
        b.fade_out = 0;
        // Its start: a crossfade, or the clip's own fade-in.
        match k.checked_sub(1).and_then(|j| l.crossfades[j].as_ref()) {
            Some(x) => {
                // Before the join, this clip reaches back under the other.
                start = start.min(x.start);
                b.fade_in = x.length;
                b.fade_in_shape = x.shape.as_str().into();
            }
            None if start == c.start => {
                b.fade_in = c.fade_in.length;
                b.fade_in_shape = c.fade_in.shape.as_str().into();
            }
            None => {}
        }
        // Its end: a crossfade, or the clip's own fade-out.
        match l.crossfades.get(k).and_then(|x| x.as_ref()) {
            Some(x) => {
                // After the join, this clip plays on under the other.
                end = end.max(x.start.saturating_add(x.length));
                b.fade_out = x.length;
                b.fade_out_shape = x.shape.as_str().into();
            }
            None if end == c.end() => {
                b.fade_out = c.fade_out.length;
                b.fade_out_shape = c.fade_out.shape.as_str().into();
            }
            None => {}
        }
        // Never outside the clip's own audio (the layout keeps it inside).
        start = start.max(c.start);
        end = end.min(c.end());
        if end <= start {
            continue;
        }
        b.start = start;
        b.length = end - start;
        let into = start - c.start;
        b.offset = course.offset.saturating_add(into);
        b.asset = copy_id(&c.asset, &course.sound, c.stretch.transpose, map.rate());
        if b.asset != c.asset {
            wants.push(Want {
                id: b.asset.clone(),
                asset: c.asset.clone(),
                sound: course.sound.clone(),
                transpose: c.stretch.transpose,
                uses: vec![Use {
                    start,
                    end,
                    offset: b.offset,
                    repeat: course.repeat,
                }],
            });
        }
        b.fade_out = b.fade_out.clamp(0, b.length);
        b.fade_in = b.fade_in.clamp(0, b.length - b.fade_out);
        if course.repeat.length > 0 {
            go_round(course, into, &mut b);
        }
        out.push(b);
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
        assert_eq!((b.gain_line_step, b.gain_line_origin), (64, 1000));
        assert_eq!(b.gain_line.len() as i64, 10_000 / 64 + 2);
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
        let long: Vec<_> = out.iter().filter(|p| p.gain_line_origin == 1000).collect();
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
