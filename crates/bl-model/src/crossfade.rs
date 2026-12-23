//! Setting the crossfade where two clips meet. It has no object of its own:
//! it's where one clip runs on under the other (`layout`), so making it
//! longer pulls both clips open around the middle of the join, and nothing
//! is split or made.

use crate::clips::{read_clips, Crossfade, Layout};
use crate::{layout, Clip, ClipId, Edge, Fade, FadeShape, ModelError, Project, Result};

const NOTHING: &str = "no clip meets that end, so there's nothing to crossfade with";
const NO_MORE: &str =
    "there's no more recording past that edge to fade with: trim the clips back a little first";

/// The two pieces that meet at one end of a clip, by their place in the
/// layout: the one that goes out, and after it the one that comes in.
fn meeting(l: &Layout, id: &ClipId, edge: Edge) -> Option<usize> {
    let own = |p: &crate::Piece| p.clip == *id;
    let k = match edge {
        Edge::Start => l.pieces.iter().position(own)?.checked_sub(1)?,
        Edge::End => l.pieces.iter().rposition(own)?,
    };
    let (a, b) = (l.pieces.get(k)?, l.pieces.get(k + 1)?);
    (a.end == b.start).then_some(k)
}

impl Project {
    /// Make the crossfade at one end of a clip `length` samples long, about
    /// the middle of the join, as far as both recordings go: `frames` says
    /// how long a file is at the song's rate, when that's known. 0 cuts
    /// straight from one to the other. Gives the length it got. One undo
    /// step.
    pub fn set_crossfade(
        &mut self,
        id: &ClipId,
        edge: Edge,
        length: i64,
        shape: Option<FadeShape>,
        frames: impl Fn(&str) -> Option<i64>,
    ) -> Result<i64> {
        let refused = |why: &'static str| ModelError::Invalid(why.into());
        if length < 0 {
            return Err(refused("a crossfade can't be negative"));
        }
        let (track, _) = self.clip(id)?;
        let map = self.tempo_map();
        let mut clips = read_clips(&self.clip_list(track, false)?, &self.song_time());
        clips.retain(|c| !c.muted);
        let l = layout(&clips, map.rate());
        let k = meeting(&l, id, edge).ok_or_else(|| refused(NOTHING))?;
        let (gone, come) = (&l.pieces[k], &l.pieces[k + 1]);
        let find = |id: &ClipId| clips.iter().find(|c| c.id == *id).cloned();
        let (Some(mut p), Some(mut q)) = (find(&gone.clip), find(&come.clip)) else {
            return Err(refused(NOTHING));
        };
        let now: Option<&Crossfade> = l.crossfades[k].as_ref();
        let middle = now.map_or(gone.end, |x| x.start + x.length / 2);
        let on_top = (q.layer, q.start, &q.id) > (p.layer, p.start, &p.id);
        let shape = shape.or(now.map(|x| x.shape)).unwrap_or_default();

        // As long as the pieces either side have room for (and a sample of
        // each is left, or it would be hidden), half each way;
        // where one recording has too little, more of the other.
        let room = ((middle - gone.start).min(come.end - middle) - 1).max(0);
        let length = length.min(room.saturating_mul(2));
        let before = middle - earliest(&q);
        let after = latest(&p, &map, frames(&p.asset)) - middle;
        let half = (length / 2).min(before).max(0);
        let right = (length - half).min(after).min(room).max(0);
        let left = (length - right).min(before).min(room).max(0);
        if length > 0 && left + right == 0 {
            return Err(refused(NO_MORE));
        }
        let (from, to) = (middle - left, middle + right);
        let fade = Fade {
            length: to - from,
            shape,
        };
        // The one on top ends the crossfade, so it goes exactly there; the
        // other only has to reach that far under it.
        let straight = fade.length == 0;
        let open = |c: &mut Clip, edge, at| c.trim_at(edge, at, &map).map_err(refused);
        if on_top || straight || q.start > from {
            open(&mut q, Edge::Start, from)?;
        }
        if !on_top || straight || p.end() < to {
            open(&mut p, Edge::End, to)?;
        }
        if straight {
            (p.fade_out, q.fade_in) = (fade, fade);
        } else if on_top {
            q.fade_in = fade;
        } else {
            p.fade_out = fade;
        }
        self.together(|s| {
            s.replace_clip(&p)?;
            s.replace_clip(&q)
        })?;
        Ok(fade.length)
    }
}

/// The first place in the song a clip could be pulled open to.
fn earliest(c: &Clip) -> i64 {
    match c.is_looped() {
        true => 0,
        false => c.start.saturating_sub(c.offset).max(0),
    }
}

/// The last one, in a file `frames` long. Unknown, it's as far as the clip
/// goes now.
fn latest(c: &Clip, map: &crate::TempoMap, frames: Option<i64>) -> i64 {
    if c.is_looped() {
        return i64::MAX / 4;
    }
    let left = frames.map_or(0, |f| f.saturating_sub(c.recording_window(map).1).max(0));
    let speed = c.speeds(map).1.max(1e-3);
    c.end().saturating_add((left as f64 / speed) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeId, NodeKind};
    use proptest::prelude::*;

    fn clip(asset: &str, start: i64, length: i64, offset: i64) -> Clip {
        Clip {
            asset: asset.into(),
            start,
            length,
            offset,
            ..Default::default()
        }
    }

    /// Two recordings ten seconds long that meet at 100,000.
    fn meeting_clips(offset: i64) -> (Project, NodeId, ClipId, ClipId) {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        let a = p.add_clip(t, &clip("a", 0, 100_000, 0)).unwrap();
        let b = p.add_clip(t, &clip("b", 100_000, 100_000, offset)).unwrap();
        (p, t, a, b)
    }

    fn long(_: &str) -> Option<i64> {
        Some(480_000)
    }

    fn fades(p: &Project) -> Vec<Crossfade> {
        crate::crossfades(&p.snapshot().roots[0].clips, 48_000)
    }

    #[test]
    fn a_join_is_pulled_open_about_its_middle_and_shut_again() {
        let (mut p, _, a, b) = meeting_clips(50_000);
        let before = p.snapshot();
        assert_eq!(fades(&p), vec![], "clips that only touch cut straight over");
        // From either clip's side it's the same join.
        for (id, edge) in [(&a, Edge::End), (&b, Edge::Start)] {
            for length in [9_600, 480, 20_000] {
                let shape = Some(FadeShape::Linear);
                assert_eq!(
                    p.set_crossfade(id, edge, length, shape, long).unwrap(),
                    length
                );
                let x = &fades(&p)[0];
                assert_eq!((x.start, x.length), (100_000 - length / 2, length));
                assert_eq!(x.shape, FadeShape::Linear);
            }
        }
        assert_eq!(p.snapshot().roots[0].clips.len(), 2, "nothing was made");
        assert_eq!(p.set_crossfade(&b, Edge::Start, 0, None, long).unwrap(), 0);
        assert_eq!(fades(&p), vec![]);
        let clips = p.snapshot().roots[0].clips.clone();
        assert_eq!((clips[0].end(), clips[1].start), (100_000, 100_000));
        for _ in 0..7 {
            p.undo().unwrap();
        }
        assert_eq!(p.snapshot(), before);
    }

    #[test]
    fn it_goes_no_further_than_the_recordings_do() {
        // b has nothing before its start: all of it comes from a.
        let (mut p, _, a, b) = meeting_clips(0);
        assert_eq!(
            p.set_crossfade(&a, Edge::End, 9_600, None, long).unwrap(),
            9_600
        );
        assert_eq!(fades(&p)[0].start, 100_000);
        // Neither has any.
        let (mut p, _, _, _) = meeting_clips(0);
        let clips = p.snapshot().roots[0].clips.clone();
        let short = |_: &str| Some(100_000);
        let at = clips[1].id.clone();
        assert!(p
            .set_crossfade(&at, Edge::Start, 9_600, None, short)
            .is_err());
        assert_eq!(p.snapshot().roots[0].clips, clips);
        // Ends that meet nothing, and nonsense.
        assert!(p.set_crossfade(&b, Edge::End, 480, None, long).is_err());
        assert!(p.set_crossfade(&a, Edge::Start, 480, None, long).is_err());
        assert!(p.set_crossfade(&a, Edge::End, -1, None, long).is_err());
        assert!(p
            .set_crossfade(&"no".into(), Edge::End, 1, None, long)
            .is_err());
        // As long as there's room for.
        let got = p
            .set_crossfade(&a, Edge::End, i64::MAX, None, long)
            .unwrap();
        assert!((90_000..=200_000).contains(&got), "{got}");
    }

    proptest! {
        /// Wherever two clips meet, whichever is on top, a crossfade gets
        /// the length it says and each clip still plays its own sound in
        /// its own place.
        #[test]
        fn a_crossfade_never_moves_a_sound(
            over in -30_000i64..30_000, offset in 0i64..60_000, first_on_top: bool,
            lengths in proptest::collection::vec(0i64..150_000, 1..5), tempo: bool,
        ) {
            let (mut p, t, a, b) = meeting_clips(offset);
            if tempo {
                p.add_tempo(48_000, 90.0, true).unwrap();
            }
            let origin = |p: &Project, id: &ClipId| {
                let c = p.clip(id).unwrap().1;
                c.start - c.offset
            };
            if first_on_top {
                p.move_clip(&a, 0, Some(t)).unwrap();
            }
            let end = p.clip(&a).unwrap().1.end();
            let _ = p.trim_clip(&a, Edge::End, end + over.max(0));
            let was = (origin(&p, &a), origin(&p, &b));
            for n in lengths {
                let Ok(got) = p.set_crossfade(&b, Edge::Start, n, None, long) else { continue };
                prop_assert!(got <= n);
                let x = fades(&p);
                prop_assert_eq!(x.first().map_or(0, |x| x.length).abs_diff(got) <= 1, true, "{:?} {}", x, got);
                prop_assert!(origin(&p, &a).abs_diff(was.0) <= 1);
                prop_assert!(origin(&p, &b).abs_diff(was.1) <= 1);
            }
        }
    }
}
