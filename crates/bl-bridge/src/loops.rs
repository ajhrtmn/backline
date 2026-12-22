//! Looped clips as the engine plays them (plan §2m). An audio clip stays one
//! engine clip whose reader goes round the loop inside it, so there is no
//! join to hear. (One engine clip per time round had a hole of three samples
//! at each: Tracktion reads a clip through a resampler that starts empty.)
//! Files are at the song's rate, so the loop is a whole number of samples
//! and never drifts. A MIDI clip has its notes written out for every pass.

use super::ffi::{BridgeClip, BridgeNote};
use bl_model::{Clip, Course, TempoMap, TICKS_PER_QUARTER};

/// Most notes one looped MIDI clip is written out to.
pub(super) const MAX_LOOPED_NOTES: usize = 200_000;

/// `b` plays `into` samples into a clip whose sound goes round: send its
/// reader round the loop. From here its offset counts from the loop's
/// start, as the engine's does.
pub(super) fn go_round(c: &Course, into: i64, b: &mut BridgeClip) {
    let r = c.repeat;
    b.loop_start = r.from;
    b.loop_length = r.length;
    b.offset = (c.offset - r.from + into).rem_euclid(r.length.max(1));
}

/// A MIDI clip's notes as they're heard, counted from the clip's own start:
/// every pass of a loop written out, on the song's tempo map or in the
/// clip's own time. A note still sounding when a loop comes round ends
/// there, so nothing hangs over the next pass; one already sounding where
/// the clip starts begins with it. In Tracktion's beats, which are the
/// meter's.
///
/// `None` when the notes can go as they're kept, counted in quarter notes
/// from the clip's content: it plays once, in a song of one tempo whose
/// beats are quarter notes, as every song was before there was a map.
pub(super) fn heard_notes(c: &Clip, map: &TempoMap) -> Option<Vec<BridgeNote>> {
    let quarters = map.one_tempo() && map.meters().iter().all(|m| m.meter.unit == 4);
    let as_kept = quarters && c.place.is_none() && c.own_time.is_none();
    if as_kept && !c.is_looped() {
        return None;
    }
    let clock = c.note_clock(map);
    let heard = clock.heard(&c.notes, c.start, c.end(), MAX_LOOPED_NOTES);
    let from = clock.window().0;
    let beat = |frame: f64| map.meter_beats(map.quarter(frame));
    let start = beat(c.start as f64);
    let notes = heard.iter().map(|h| {
        let n = &c.notes[h.note];
        let (at, end) = if as_kept {
            let beats = |tick: f64| (tick - from) / TICKS_PER_QUARTER as f64;
            (beats(h.start).max(0.0), beats(h.end))
        } else {
            // On whole samples, as the grid is.
            let on = |tick: f64| (clock.frame(tick) + 0.5 + 1e-6).floor();
            let first = on(h.start).max(c.start as f64);
            (
                beat(first) - start,
                beat(on(h.end).max(first + 1.0)) - start,
            )
        };
        BridgeNote {
            pitch: n.pitch,
            velocity: n.velocity,
            start_beats: at.max(0.0),
            length_beats: (end - at).max(0.0),
        }
    });
    Some(notes.collect())
}

#[cfg(test)]
mod tests {
    use crate::xfade::engine_clips;
    use bl_model::{Clip, Meter, NodeKind, Note, Project, TempoMap, TICKS_PER_QUARTER};
    use proptest::prelude::*;

    fn at_120() -> TempoMap {
        TempoMap::steady(120.0, Default::default(), 48_000)
    }

    fn looped(start: i64, length: i64, offset: i64, end: i64) -> Clip {
        let mut c = Clip {
            id: bl_model::ClipId("c".into()),
            asset: "a".into(),
            start,
            length,
            offset,
            ..Default::default()
        };
        c.loop_at(end, &at_120()).unwrap();
        c
    }

    fn play(clips: &[Clip]) -> Vec<super::BridgeClip> {
        engine_clips(
            0,
            clips,
            &TempoMap::steady(120.0, Default::default(), 48_000),
        )
        .0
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
            .collect::<Vec<_>>()
            .into();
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

    /// Where the engine puts a clip's notes, in song samples.
    fn sounding(c: &Clip, map: &TempoMap) -> Vec<(i64, i64)> {
        let b = &engine_clips(0, std::slice::from_ref(c), map).0[0];
        let origin = map.meter_beats(map.quarter((b.start - b.offset) as f64));
        // The other way from beats to quarters: walk the meters.
        let frame = |beat: f64| {
            let (mut lo, mut hi) = (0.0, 1e6);
            for _ in 0..200 {
                let mid = (lo + hi) / 2.0;
                if map.meter_beats(mid) < beat {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            map.frame(hi).round() as i64
        };
        let of = |n: &super::BridgeNote| {
            let at = origin + n.start_beats;
            (frame(at), frame(at + n.length_beats))
        };
        b.notes.iter().map(of).collect()
    }

    #[test]
    fn notes_keep_their_length_when_a_beat_is_an_eighth() {
        // Quarter notes in 6/8 at 120 are half a second, as in 4/4.
        let map = TempoMap::steady(120.0, Meter { beats: 6, unit: 8 }, 48_000);
        let at = sounding(&midi(0), &map);
        assert_eq!(at[1], (24_000, 36_000));
        assert_eq!(at[3].0, 72_000);
    }

    #[test]
    fn notes_across_a_tempo_and_a_meter_change_are_on_their_beats() {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        let q = TICKS_PER_QUARTER;
        let notes: Vec<Note> = (0..8)
            .map(|k| Note {
                pitch: 60,
                start: k * q,
                length: q,
                velocity: 100,
                id: Default::default(),
            })
            .collect();
        let clip = Clip {
            length: 192_000,
            notes: notes.into(),
            ..Default::default()
        };
        p.add_clip(t, &clip).unwrap();
        p.add_tempo(2 * q, 60.0, false).unwrap();
        p.add_meter(2, Meter { beats: 6, unit: 8 }).unwrap();
        let s = p.snapshot();
        let at = sounding(&s.roots[0].clips[0], &s.tempo);
        let starts: Vec<i64> = at.iter().map(|n| n.0).collect();
        let want = [0, 24, 48, 96, 144, 192, 240, 288].map(|k| k * 1_000);
        assert_eq!(starts, want);
        assert_eq!(at[7].1, 336_000, "to the end of the clip");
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
            let _ = c.trim_at(bl_model::Edge::Start, start + trim, &at_120());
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
