//! Looped clips as the engine plays them (plan §2m). An audio clip stays one
//! engine clip whose reader goes round the loop inside it, so there is no
//! join to hear. (One engine clip per time round had a hole of three samples
//! at each: Tracktion reads a clip through a resampler that starts empty.)
//! Files are at the song's rate, so the loop is a whole number of samples
//! and never drifts. A MIDI clip has its notes written out for every pass.

use super::ffi::{BridgeClip, BridgeNote};
use bl_model::{Clip, TICKS_PER_QUARTER};

/// Most notes one looped MIDI clip is written out to.
pub(super) const MAX_LOOPED_NOTES: usize = 200_000;

/// `b` plays part of looped clip `c`: send its reader round the loop. From
/// here its offset counts from the loop's start, as the engine's does.
pub(super) fn go_round(c: &Clip, b: &mut BridgeClip) {
    b.loop_start = c.repeat.from;
    b.loop_length = c.repeat.length;
    b.offset = c.source_at(b.start - c.start) - c.repeat.from;
}

/// A looped MIDI clip's notes, written out for every pass, counted from the
/// clip's own start. A note still sounding when the loop comes round ends
/// there, so nothing hangs over the next pass. `tps` is ticks per sample.
pub(super) fn looped_notes(c: &Clip, tps: f64) -> Vec<BridgeNote> {
    if !(tps.is_finite() && tps > 0.0) {
        return Vec::new();
    }
    let beats = |ticks: f64| ticks / TICKS_PER_QUARTER as f64;
    let end = c.repeat.from + c.repeat.length;
    // Within half a sample of the seam counts as on it.
    let at = |ticks: i64| (ticks as f64 / tps + 0.5).floor() as i64;
    let inside: Vec<_> = c
        .notes
        .iter()
        .filter(|n| (c.repeat.from..end).contains(&at(n.start)))
        .collect();
    let mut out = Vec::new();
    for p in c.passes(0, c.length) {
        let shift = (p.at - p.offset) as f64 * tps;
        for n in &inside {
            let source = at(n.start);
            if source < p.offset || source >= p.offset + p.length {
                continue;
            }
            if out.len() >= MAX_LOOPED_NOTES {
                return out;
            }
            let left = (end as f64 * tps - n.start as f64).max(1.0);
            out.push(BridgeNote {
                pitch: n.pitch,
                velocity: n.velocity,
                start_beats: beats((n.start as f64 + shift).max(0.0)),
                length_beats: beats((n.length as f64).min(left)),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::xfade::engine_clips;
    use bl_model::{Clip, NodeKind, Note, Project, TICKS_PER_QUARTER};
    use proptest::prelude::*;

    fn looped(start: i64, length: i64, offset: i64, end: i64) -> Clip {
        let mut c = Clip {
            id: bl_model::ClipId("c".into()),
            asset: "a".into(),
            start,
            length,
            offset,
            ..Default::default()
        };
        c.loop_to(end).unwrap();
        c
    }

    fn play(clips: &[Clip]) -> Vec<super::BridgeClip> {
        engine_clips(0, clips, 48_000, 120.0)
    }

    #[test]
    fn a_loop_is_one_engine_clip_with_the_whole_clips_fades() {
        let mut c = looped(1_000, 24_000, 300, 61_000);
        c.fade_in.length = 480;
        c.fade_out.length = 30_000;
        let out = play(&[c]);
        assert_eq!(out.len(), 1);
        let b = &out[0];
        assert_eq!((b.start, b.length, b.offset), (1_000, 60_000, 0));
        assert_eq!((b.loop_start, b.loop_length), (300, 24_000));
        assert_eq!((b.fade_in, b.fade_out), (480, 30_000));
        // A clip that plays once goes to the engine as it always did.
        let once = &play(&[looped(1_000, 24_000, 300, 0)])[0];
        assert_eq!(
            (once.offset, once.loop_start, once.loop_length),
            (300, 0, 0)
        );
    }

    fn midi(end: i64) -> Clip {
        // One bar of 4/4 at 120: 96,000 samples, four quarter notes; the
        // last one hangs over the end.
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        let q = TICKS_PER_QUARTER;
        let notes = (0..4)
            .map(|k| Note {
                pitch: 60 + k as u8,
                start: k * q,
                length: if k == 3 { q * 2 } else { q / 2 },
                velocity: 100,
                id: Default::default(),
            })
            .collect();
        let id = p
            .add_clip(
                t,
                &Clip {
                    length: 96_000,
                    notes,
                    ..Default::default()
                },
            )
            .unwrap();
        p.loop_clip(&id, end).unwrap();
        p.clip(&id).unwrap().1
    }

    #[test]
    fn a_looped_midi_clip_writes_its_notes_out_for_every_pass() {
        let out = play(&[midi(96_000 * 2 + 48_000)]);
        assert_eq!(out.len(), 1);
        let c = &out[0];
        assert_eq!((c.offset, c.length), (0, 240_000));
        let at: Vec<f64> = c.notes.iter().map(|n| n.start_beats).collect();
        assert_eq!(at, (0..10).map(f64::from).collect::<Vec<_>>());
        // The note over the seam stops at it.
        assert!((c.notes[3].length_beats - 1.0).abs() < 1e-3);
    }

    /// What an engine clip reads, sample by sample.
    fn reads(b: &super::BridgeClip) -> impl Iterator<Item = (i64, i64)> + '_ {
        (0..b.length).map(|k| {
            let src = if b.loop_length > 0 {
                b.loop_start + (b.offset + k) % b.loop_length
            } else {
                b.offset + k
            };
            (b.start + k, src)
        })
    }

    proptest! {
        /// Whatever a loop's place, length and trim, and wherever another
        /// clip lies over it: the engine reads exactly the samples the model
        /// says, and nothing outside the loop.
        #[test]
        fn the_engine_reads_what_the_model_plays(
            start in 0i64..100_000, length in 1i64..5_000, offset in 0i64..5_000,
            times in 1.0f64..12.0, trim in 0i64..20_000,
            over in proptest::option::of((0i64..60_000, 1i64..20_000)),
        ) {
            let mut c = looped(start, length, offset, start + (length as f64 * times) as i64);
            let _ = c.trim(bl_model::Edge::Start, start + trim);
            let mut clips = vec![c.clone()];
            if let Some((at, len)) = over {
                let mut top = looped(start + at, len, 0, 0);
                top.id = bl_model::ClipId("top".into());
                top.asset = "b".into();
                top.layer = 1;
                clips.push(top);
            }
            let out = play(&clips);
            for b in out.iter().filter(|b| b.asset == "a") {
                for (at, src) in reads(b) {
                    prop_assert_eq!(src, c.source_at(at - c.start));
                    prop_assert!((offset..offset + length).contains(&src));
                }
            }
            if over.is_none() {
                prop_assert_eq!(out.len(), 1);
                prop_assert_eq!((out[0].start, out[0].length), (c.start, c.length));
            }
        }
    }
}
