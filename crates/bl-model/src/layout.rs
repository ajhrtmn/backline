//! What plays on one track's audio clips (§2p): the top one where they
//! overlap, and a crossfade where they meet. The pieces of a clip that was
//! cut, as long as they lie where they lay, count as the one it was: a cut
//! inside a crossfade changes nothing you hear.

use crate::{Clip, ClipId, Fade, FadeShape};
use std::collections::HashMap;

/// A crossfade at a join between overlapping clips on one track (§2p): over
/// `[start, start + length)` the `out_clip` fades out and the `in_clip`
/// fades in, in `shape`. It sits on the top clip's side of the join, where
/// the clip underneath still has audio.
#[derive(Debug, Clone, PartialEq)]
pub struct Crossfade {
    pub out_clip: ClipId,
    pub in_clip: ClipId,
    pub start: i64,
    pub length: i64,
    pub shape: FadeShape,
}

/// How long a join's crossfade is unless the top clip's own fade at that
/// edge says longer (§2p; a preference in M5).
pub const JOIN_CROSSFADE_MS: f64 = 10.0;

/// A stretch of one clip that plays: where clips overlap, the top one.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub clip: ClipId,
    pub start: i64,
    pub end: i64,
}

/// What plays on one track's audio clips (§2p): the later-placed clip on
/// top, the clips under it hidden there (not cut: move the top one and
/// they come back), and a short crossfade at each join. MIDI clips and
/// clips without audio aren't in it; they play as they are.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    /// In time order, not overlapping.
    pub pieces: Vec<Piece>,
    /// `crossfades[k]` is at the join between `pieces[k]` and
    /// `pieces[k + 1]`, when they touch and one has audio under the other.
    pub crossfades: Vec<Option<Crossfade>>,
}

/// Clips that play on from one to the next, as one that was cut does: their
/// places in the list, in time order, and what they are together.
pub(crate) struct Run {
    pub clips: Vec<usize>,
    pub start: i64,
    pub end: i64,
    pub fade_in: Fade,
    pub fade_out: Fade,
}

/// A run's stretch that plays, and the crossfades it has at its ends.
pub(crate) struct Laid {
    pub runs: Vec<Run>,
    /// In time order: which run, from where to where.
    pub spans: Vec<(usize, i64, i64)>,
    /// `(start, length, shape)` between a span and the next.
    pub joins: Vec<Option<(i64, i64, FadeShape)>>,
}

/// Which of the clips that end where one starts to look at: no more than a
/// few do in a song, and a hostile pile stays quick.
const LOOK_AT: usize = 8;

/// `b` is what follows `a` in the same recording, played the same way, with
/// no fade of its own between them: one that a cut goes through goes on.
fn plays_on(a: &Clip, b: &Clip) -> bool {
    let next = a.source_at(a.length);
    let same = b.offset.abs_diff(next) <= 1
        || (a.is_looped() && b.offset.abs_diff(next).abs_diff(a.repeat.length as u64) <= 1);
    // From its quiet end on: `f` is in the clip that has that end.
    let goes_on = |f: &Fade, length: i64, next: &Fade| {
        let open = f.length == length && f.length > 0 && f.span()[1] < 1.0;
        match next.length > 0 {
            true => open && (f.span()[1] - next.span()[0]).abs() < 1e-9,
            false => !open,
        }
    };
    same && a.stretch == b.stretch
        && a.repeat == b.repeat
        && a.own_time == b.own_time
        && goes_on(&a.fade_in, a.length, &b.fade_in)
        && goes_on(&b.fade_out, b.length, &a.fade_out)
}

/// The clips of a track that have sound, put together into runs.
fn runs(clips: &[Clip]) -> Vec<Run> {
    let mut audio: Vec<usize> = (0..clips.len())
        .filter(|&k| {
            let c = &clips[k];
            c.notes.is_empty() && !c.asset.is_empty() && c.length > 0
        })
        .collect();
    audio.sort_by_key(|&k| (clips[k].start, k));
    let mut runs: Vec<Run> = Vec::with_capacity(audio.len());
    let mut ending: HashMap<(i64, i64, &str), Vec<usize>> = HashMap::with_capacity(audio.len());
    for k in audio {
        let c = &clips[k];
        // The first of them: clips are kept in the order they were cut in.
        let before = ending
            .get_mut(&(c.start, c.layer, c.asset.as_str()))
            .and_then(|there| {
                let last = |r: usize| runs[r].clips.last().map(|&k| &clips[k]);
                let mut some = there.iter().take(LOOK_AT);
                let i = some.position(|&r| last(r).is_some_and(|a| plays_on(a, c)))?;
                Some(there.remove(i))
            });
        let r = match before {
            Some(r) => {
                let run = &mut runs[r];
                // A fade cut in two is as long as both.
                if c.fade_in.length > 0 && run.fade_in.length == run.end - run.start {
                    run.fade_in.length += c.fade_in.length;
                }
                let before = run.fade_out.length;
                run.fade_out = c.fade_out;
                if c.fade_out.length == c.length {
                    run.fade_out.length += before;
                }
                run.end = c.end();
                run.clips.push(k);
                r
            }
            None => {
                runs.push(Run {
                    clips: vec![k],
                    start: c.start,
                    end: c.end(),
                    fade_in: c.fade_in,
                    fade_out: c.fade_out,
                });
                runs.len() - 1
            }
        };
        let end = (c.end(), c.layer, c.asset.as_str());
        ending.entry(end).or_default().push(r);
    }
    runs
}

/// What plays of a track's runs at `rate` (for the default crossfade
/// length). O(n log n) in the clips, so a hostile pile stays quick.
pub(crate) fn lay_out(clips: &[Clip], rate: u32) -> Laid {
    let runs = runs(clips);
    // Bottom to top: layer, then the later start, then the id.
    let mut order: Vec<usize> = (0..runs.len()).collect();
    order.sort_by(|&a, &b| {
        let (x, y) = (&clips[runs[a].clips[0]], &clips[runs[b].clips[0]]);
        (x.layer, x.start, &x.id).cmp(&(y.layer, y.start, &y.id))
    });
    let mut rank = vec![0usize; runs.len()];
    for (r, &i) in order.iter().enumerate() {
        rank[i] = r;
    }
    // Sweep the edges; the top clip at each moment plays.
    let mut edges: Vec<(i64, bool, usize)> = Vec::with_capacity(runs.len() * 2);
    for (i, c) in runs.iter().enumerate() {
        edges.push((c.start, true, i));
        edges.push((c.end, false, i));
    }
    edges.sort_unstable_by_key(|&(t, starts, i)| (t, starts, i));
    let mut on = std::collections::BTreeSet::new();
    let mut spans: Vec<(usize, i64, i64)> = Vec::new();
    let mut k = 0;
    let mut prev = 0i64;
    while k < edges.len() {
        let t = edges[k].0;
        if let Some(&(_, top)) = on.last() {
            if t > prev {
                match spans.last_mut() {
                    Some((c, _, end)) if *c == top && *end == prev => *end = t,
                    _ => spans.push((top, prev, t)),
                }
            }
        }
        while k < edges.len() && edges[k].0 == t {
            let (_, starts, i) = edges[k];
            if starts {
                on.insert((rank[i], i));
            } else {
                on.remove(&(rank[i], i));
            }
            k += 1;
        }
        prev = t;
    }
    // A crossfade at each join where one clip has audio under the other.
    let default_len = ((f64::from(rate.max(1)) * JOIN_CROSSFADE_MS / 1000.0).round() as i64).max(1);
    // (length, after the join?) per join
    let mut joins: Vec<Option<(i64, bool, FadeShape)>> = Vec::with_capacity(spans.len());
    for w in spans.windows(2) {
        let ((pi, ps, pe), (qi, qs, qe)) = (w[0], w[1]);
        if pe != qs || pi == qi {
            joins.push(None);
            continue;
        }
        let (p, q, t) = (&runs[pi], &runs[qi], pe);
        let q_top = rank[qi] > rank[pi];
        let (want, shape) = if q_top && t == q.start && q.fade_in.length > 0 {
            (q.fade_in.length, q.fade_in.shape)
        } else if !q_top && t == p.end && p.fade_out.length > 0 {
            (p.fade_out.length, p.fade_out.shape)
        } else {
            (default_len, FadeShape::Convex)
        };
        // After the join, P plays on under Q; before it, Q under P.
        let after = (p.end - t).min(qe - qs).max(0);
        let before = (t - q.start).min(pe - ps).max(0);
        let pick = if q_top {
            if after > 0 {
                Some((want.min(after), true))
            } else if before > 0 {
                Some((want.min(before), false))
            } else {
                None
            }
        } else if before > 0 {
            Some((want.min(before), false))
        } else if after > 0 {
            Some((want.min(after), true))
        } else {
            None
        };
        joins.push(pick.map(|(x, a)| (x, a, shape)));
    }
    // A piece shorter than the crossfades inside it shares itself out.
    for (k, &(_, s, e)) in spans.iter().enumerate() {
        let len = e - s;
        let into_start = k
            .checked_sub(1)
            .and_then(|j| joins[j])
            .filter(|j| j.1)
            .map_or(0, |j| j.0);
        let into_end = joins
            .get(k)
            .copied()
            .flatten()
            .filter(|j| !j.1)
            .map_or(0, |j| j.0);
        let used = into_start + into_end;
        if used > len && used > 0 {
            if let Some(Some(j)) = k.checked_sub(1).map(|j| &mut joins[j]) {
                if j.1 {
                    j.0 = (j.0 as i128 * len as i128 / used as i128) as i64;
                }
            }
            if let Some(Some(j)) = joins.get_mut(k) {
                if !j.1 {
                    j.0 = (j.0 as i128 * len as i128 / used as i128) as i64;
                }
            }
        }
    }
    let joins = spans
        .windows(2)
        .zip(&joins)
        .map(|(w, j)| {
            let (x, after, shape) = (*j)?;
            (x > 0).then(|| (if after { w[0].2 } else { w[0].2 - x }, x, shape))
        })
        .collect();
    Laid { runs, spans, joins }
}

/// Work out a track's layout at `rate`, clip by clip.
pub fn layout(clips: &[Clip], rate: u32) -> Layout {
    let laid = lay_out(clips, rate);
    let mut out = Layout::default();
    for (k, &(r, start, end)) in laid.spans.iter().enumerate() {
        let mut first = true;
        for c in laid.runs[r].clips.iter().map(|&c| &clips[c]) {
            let (start, end) = (start.max(c.start), end.min(c.end()));
            if start >= end {
                continue;
            }
            if let Some(before) = out.pieces.last() {
                let met = k
                    .checked_sub(1)
                    .filter(|_| first)
                    .and_then(|j| laid.joins[j]);
                out.crossfades
                    .push(met.map(|(start, length, shape)| Crossfade {
                        out_clip: before.clip.clone(),
                        in_clip: c.id.clone(),
                        start,
                        length,
                        shape,
                    }));
            }
            first = false;
            out.pieces.push(Piece {
                clip: c.id.clone(),
                start,
                end,
            });
        }
    }
    out
}

/// The crossfades on one track's clips (as read from a snapshot).
pub fn crossfades(clips: &[Clip], rate: u32) -> Vec<Crossfade> {
    layout(clips, rate)
        .crossfades
        .into_iter()
        .flatten()
        .collect()
}
