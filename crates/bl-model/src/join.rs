//! Joining clips into one (M6 piece 8b). Audio clips become one new file of
//! what is heard of them (bl-project writes it); MIDI clips become one clip
//! with all their notes. Nothing of the old files is touched.

use crate::notes::MAX_NOTES_PER_CLIP;
use crate::{parts, Clip, ClipId, Fade, ModelError, NodeId, Note, Part, Project, Result};

/// The longest a joined clip can be, in seconds: a float file of it is
/// 2.8 GB at 48 kHz.
const LONGEST_S: i64 = 2 * 60 * 60;

/// What joining some clips comes to, before anything is made.
#[derive(Debug, Clone, PartialEq)]
pub struct Join {
    pub track: NodeId,
    /// Song samples.
    pub start: i64,
    pub end: i64,
    /// Those that are heard, in time order. The rest was muted: silence.
    pub clips: Vec<Clip>,
    /// What's heard of audio clips, without the fades that stay fades.
    pub parts: Vec<Part>,
    /// Every clip it takes the place of.
    replaces: Vec<ClipId>,
    /// The first clip's fade-in and the last one's fade-out, still to be
    /// moved afterwards.
    fade_in: Fade,
    fade_out: Fade,
    layer: i64,
    /// The first of them, muted or not.
    base: Clip,
    own_time: Option<f64>,
}

impl Join {
    /// How many clips it takes the place of.
    pub fn count(&self) -> usize {
        self.replaces.len()
    }

    pub fn is_midi(&self) -> bool {
        self.clips.iter().any(Clip::is_midi)
    }
}

fn no(why: impl Into<String>) -> ModelError {
    ModelError::Invalid(why.into())
}

impl Project {
    /// The clip after this one on its track, to join it with.
    pub fn next_clip(&self, id: &ClipId) -> Result<ClipId> {
        let (track, c) = self.clip(id)?;
        let s = self.snapshot();
        let clips = s.find(track).map(|n| n.clips.clone()).unwrap_or_default();
        let after = |x: &&Clip| (x.start, &x.id) > (c.start, &c.id);
        let next = clips
            .iter()
            .filter(after)
            .min_by_key(|x| (x.start, x.id.clone()));
        next.map(|x| x.id.clone())
            .ok_or_else(|| no("there's no clip after it to join it with"))
    }

    /// What joining these clips of one track comes to. An error says why they
    /// can't be, in words for the person who asked.
    pub fn plan_join(&self, ids: &[ClipId]) -> Result<Join> {
        let s = self.snapshot();
        let first = ids.first().ok_or_else(|| no("say which clips to join"))?;
        let on = |n: &&crate::NodeSnapshot| n.clips.iter().any(|c| c.id == *first);
        let walk = s.walk();
        let node = walk.iter().map(|(_, n)| *n).find(on);
        let node = node.ok_or_else(|| no(format!("there's no clip {first}")))?;
        let mut all: Vec<Clip> = Vec::new();
        for id in ids {
            let c = node.clips.iter().find(|c| c.id == *id);
            let c = c.ok_or_else(|| no("clips are joined on one track at a time"))?;
            if !all.iter().any(|x| x.id == c.id) {
                all.push(c.clone());
            }
        }
        if all.len() < 2 {
            return Err(no("it takes two clips or more to join"));
        }
        if all.iter().any(|c| c.is_midi() != all[0].is_midi()) {
            return Err(no("audio and notes can't be joined into one clip"));
        }
        all.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
        let start = all[0].start;
        let last = all
            .iter()
            .max_by_key(|c| c.end())
            .cloned()
            .unwrap_or_default();
        let end = last.end();
        if end - start > LONGEST_S * i64::from(s.sample_rate) {
            return Err(no("a joined clip can be two hours long at most"));
        }
        // One that isn't joined may only reach in from outside, no further
        // than the clip at that end.
        let mut beside = (false, false);
        let joined = |c: &Clip| all.iter().any(|x| x.id == c.id);
        let midi = all[0].is_midi();
        for c in node
            .clips
            .iter()
            .filter(|c| !midi && !c.muted && !joined(c))
        {
            if c.end() <= start || c.start >= end {
                continue;
            }
            let before = c.start < start && c.end() <= all[0].end();
            let after = c.end() > end && c.start >= last.start;
            if !before && !after {
                return Err(no(
                    "another clip lies among them: join that one too, or move it",
                ));
            }
            beside = (beside.0 || before, beside.1 || after);
        }
        let layer = match beside {
            (true, false) => all[0].layer,
            (false, true) => last.layer,
            _ => all.iter().map(|c| c.layer).max().unwrap_or(0),
        };
        let clips: Vec<Clip> = all.iter().filter(|c| !c.muted).cloned().collect();
        if clips.is_empty() {
            return Err(no("they're all muted, so there's nothing to join"));
        }
        let mut heard = parts(&clips, s.sample_rate);
        // A fade nothing else plays in stays one, so it can still be moved.
        let (mut fade_in, mut fade_out) = (Fade::default(), Fade::default());
        let next = heard.iter().skip(1).map(|p| p.start).min();
        let next = next.unwrap_or(i64::MAX);
        if let Some(p) = heard.first_mut() {
            if p.start == start && start + p.fade_in.length <= next {
                fade_in = std::mem::take(&mut p.fade_in);
            }
        }
        let before = heard.iter().rev().skip(1).map(|p| p.end).max();
        let before = before.unwrap_or(i64::MIN);
        if let Some(p) = heard.last_mut() {
            if p.end == end && end - p.fade_out.length >= before {
                fade_out = std::mem::take(&mut p.fade_out);
            }
        }
        // It follows the song unless none of them did.
        let own = clips.iter().all(|c| c.own_time.is_some());
        let replaces = all.iter().map(|c| c.id.clone()).collect();
        Ok(Join {
            track: node.id,
            start,
            end,
            parts: heard,
            replaces,
            fade_in,
            fade_out,
            layer,
            base: all.swap_remove(0),
            own_time: clips[0].own_time.filter(|_| own),
            clips,
        })
    }

    /// Put one clip where those were: of `asset`, the file of what's heard of
    /// them from its first sample on, or of all their notes. One undo step.
    pub fn join(&mut self, plan: &Join, asset: Option<&str>) -> Result<ClipId> {
        let mut clip = match asset {
            Some(asset) if !plan.is_midi() => Clip {
                asset: asset.into(),
                start: plan.start,
                length: plan.end - plan.start,
                fade_in: plan.fade_in,
                fade_out: plan.fade_out,
                own_time: plan.own_time,
                ..Clip::default()
            },
            None if plan.is_midi() => self.all_notes(plan)?,
            _ => return Err(no("audio is joined into a file, notes aren't")),
        };
        clip.colour = plan.base.colour;
        self.together(|p| {
            p.delete_clips(&plan.replaces)?;
            let id = p.add_clip(plan.track, &clip)?;
            p.put_on_layer(&id, plan.layer)?;
            Ok(id)
        })
    }

    /// A MIDI clip with every note that's heard in them, where it's heard.
    fn all_notes(&self, plan: &Join) -> Result<Clip> {
        let map = self.tempo_map();
        let mut clip = plan.base.clone();
        clip.muted = false;
        clip.once_to(plan.end, &map);
        let to = clip.note_clock(&map);
        let mut notes = Vec::new();
        for c in &plan.clips {
            let from = c.note_clock(&map);
            let window = from.window();
            let room = MAX_NOTES_PER_CLIP + 1 - notes.len().min(MAX_NOTES_PER_CLIP);
            for h in from.heard(&c.notes, c.start, c.end(), room) {
                let n = &c.notes[h.note];
                let there = |tick: f64| to.tick(from.frame(tick.clamp(window.0, window.1)));
                let start = there(h.start).round() as i64;
                let end = there(h.end).round() as i64;
                notes.push(Note::new(
                    n.pitch,
                    start.max(0),
                    (end - start).max(1),
                    n.velocity,
                ));
            }
        }
        if notes.len() > MAX_NOTES_PER_CLIP {
            return Err(no(format!(
                "a clip holds at most {MAX_NOTES_PER_CLIP} notes"
            )));
        }
        notes.sort_by_key(|n| (n.start, n.pitch));
        clip.notes = notes.into();
        Ok(clip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeKind, Repeat};

    fn song(notes: &[(u8, i64, i64)], spans: &[(i64, i64)]) -> (Project, NodeId, Vec<ClipId>) {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::InstrumentTrack, "Keys").unwrap();
        let ids = spans.iter().map(|&(start, length)| {
            let notes: Vec<Note> = notes
                .iter()
                .map(|&(k, s, l)| Note::new(k, s, l, 90))
                .collect();
            let c = Clip {
                start,
                length,
                notes: notes.into(),
                ..Clip::default()
            };
            p.add_clip(t, &c).unwrap()
        });
        let ids = ids.collect();
        (p, t, ids)
    }

    fn clips(p: &Project) -> Vec<Clip> {
        p.snapshot().roots[0].clips.to_vec()
    }

    /// Pitch, start and end in song samples of all that's heard.
    fn heard(p: &Project) -> Vec<(u8, i64, i64)> {
        let map = p.tempo_map();
        let mut out = Vec::new();
        for c in clips(p).iter().filter(|c| !c.muted) {
            let k = c.note_clock(&map);
            let w = k.window();
            for h in k.heard(&c.notes, c.start, c.end(), 10_000) {
                let at = |t: f64| k.frame(t.clamp(w.0, w.1)).round() as i64;
                out.push((c.notes[h.note].pitch, at(h.start), at(h.end)));
            }
        }
        out.sort();
        out
    }

    fn near(a: &[(u8, i64, i64)], b: &[(u8, i64, i64)]) {
        assert_eq!(a.len(), b.len(), "{a:?}\n{b:?}");
        for (x, y) in a.iter().zip(b) {
            // A tick is 25 samples at 120 BPM.
            let same = x.0 == y.0 && (x.1 - y.1).abs() < 30 && (x.2 - y.2).abs() < 30;
            assert!(same, "{x:?} {y:?}");
        }
    }

    #[test]
    fn joined_notes_sound_where_they_did_loops_and_cuts_and_all() {
        let (mut p, _, ids) = song(
            &[(60, 0, 480), (64, 700, 900), (67, 3_000, 5_000)],
            &[(4_800, 48_000), (90_000, 30_000)],
        );
        p.loop_clip(&ids[0], 80_000).unwrap();
        let cut = p.split_clip(&ids[1], 100_000).unwrap();
        let was = heard(&p);
        let before = p.snapshot();
        let plan = p.plan_join(&[cut, ids[1].clone(), ids[0].clone()]).unwrap();
        let id = p.join(&plan, None).unwrap();
        let c = p.clip(&id).unwrap().1;
        assert_eq!((c.start, c.end()), (4_800, 120_000));
        assert_eq!(c.repeat, Repeat::default());
        near(&heard(&p), &was);
        p.undo().unwrap();
        assert_eq!(p.snapshot(), before, "one step");
    }

    #[test]
    fn a_muted_first_clip_leaves_silence_not_notes() {
        let (mut p, _, ids) = song(&[(60, 0, 480)], &[(0, 24_000), (48_000, 24_000)]);
        p.set_clips_muted(&ids[..1], true).unwrap();
        let was = heard(&p);
        let plan = p.plan_join(&ids).unwrap();
        p.join(&plan, None).unwrap();
        assert_eq!((clips(&p)[0].start, clips(&p)[0].length), (0, 72_000));
        near(&heard(&p), &was);
    }

    #[test]
    fn a_join_takes_no_clip_that_is_not_named_and_none_from_another_track() {
        let mut p = Project::new(Some(1)).unwrap();
        let mut ids = Vec::new();
        for (track, spans) in [
            ("A", &[(0, 100), (50, 100), (100, 100), (160, 90)][..]),
            ("B", &[(0, 9)]),
        ] {
            let t = p.add_node(None, NodeKind::AudioTrack, track).unwrap();
            for &(start, length) in spans {
                let c = Clip {
                    asset: "a".into(),
                    start,
                    length,
                    ..Clip::default()
                };
                ids.push(p.add_clip(t, &c).unwrap());
            }
        }
        let no = |which: &[usize], why: &str| {
            let some: Vec<ClipId> = which.iter().map(|&k| ids[k].clone()).collect();
            let e = p.plan_join(&some).unwrap_err().to_string();
            assert!(e.contains(why), "{which:?}: {e}");
        };
        no(&[0, 2], "another clip lies among them");
        no(&[0, 4], "one track at a time");
        no(&[0, 0], "two clips");
        no(&[], "which clips");
        // One that reaches in from outside stays where it was, on top.
        let plan = p.plan_join(&ids[..3]).unwrap();
        let id = p.join(&plan, Some("j")).unwrap();
        let c = clips(&p);
        let (joined, beside) = (
            c.iter().find(|c| c.id == id).unwrap(),
            c.iter().find(|c| c.id == ids[3]).unwrap(),
        );
        assert!(joined.layer < beside.layer);
        assert_eq!(p.next_clip(&id).unwrap(), ids[3]);
        assert!(p
            .next_clip(&ids[3])
            .unwrap_err()
            .to_string()
            .contains("no clip after"));
        assert!(p.plan_join(&[id, "gone".into()]).is_err());
    }
}
