//! What to make next: what will be heard soonest and has nothing to play
//! yet, then good copies, nearest to the playhead first.

use super::{Entry, Good, State, Use};

/// Quick copies are made this far ahead of the playhead, in seconds: long
/// enough for the slowest computer we test on, short enough that most of a
/// song goes straight to its good copies.
const AHEAD: i64 = 20;
/// The first is this long, so that all that's under the playhead has one
/// soon...
const FIRST: i64 = 2;
/// ...and the ones after it as long as what's there already, so they're made
/// before it runs out also on a computer that is hardly faster than the
/// music, up to this...
const LATER: i64 = 10;
/// ...and no shorter than this, in hundredths of a second.
const LEAST: i64 = 25;
/// It starts this much before the playhead, in hundredths of a second.
const BEFORE: i64 = 10;
/// What's behind the playhead comes after all that's ahead of it.
const BEHIND: i64 = 1 << 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Job {
    /// These samples of a sound, quickly.
    Quick(String, i64, i64),
    Good(String),
}

/// Where a use needs its sound, and how soon.
trait Needs {
    /// The samples of the sound it plays.
    fn window(&self) -> (i64, i64);
    /// How long until it's heard.
    fn lead(&self, at: i64) -> i64;
    /// Its sample heard at the playhead, or its first.
    fn from(&self, at: i64) -> i64;
}

impl Needs for Use {
    fn window(&self) -> (i64, i64) {
        if self.repeat.length > 0 {
            (self.repeat.from, self.repeat.end())
        } else {
            (
                self.offset,
                self.offset.saturating_add(self.end - self.start),
            )
        }
    }

    fn lead(&self, at: i64) -> i64 {
        if at >= self.end {
            BEHIND.saturating_add(at - self.end)
        } else {
            (self.start - at).max(0)
        }
    }

    fn from(&self, at: i64) -> i64 {
        if self.repeat.length > 0 {
            self.repeat.from
        } else {
            self.offset.saturating_add((at - self.start).max(0))
        }
    }
}

impl Entry {
    /// The first sample from `from` on that no quick copy has.
    fn gap(&self, from: i64) -> i64 {
        let mut at = from;
        for (&start, p) in &self.pieces {
            if start > at {
                break;
            }
            at = at.max(p.to);
        }
        at
    }

    /// The quick copy it needs soonest, and how soon.
    fn quick(&self, at: i64, rate: i64) -> Option<(i64, (i64, i64))> {
        if self.quick || self.quick_failed || self.good == Good::Ready {
            return None;
        }
        let mut best: Option<(i64, (i64, i64))> = None;
        for u in &self.want.uses {
            if u.lead(at) > AHEAD * rate {
                continue;
            }
            let (_, end) = u.window();
            let from = self.gap(u.from(at));
            if from >= end {
                continue;
            }
            let part = if u.repeat.length > 0 {
                // The engine goes round one file.
                let start = u.repeat.from;
                (u.lead(at), (start, end))
            } else {
                let lead = (u.start + (from - u.offset) - at).max(0);
                if lead > AHEAD * rate {
                    continue;
                }
                // A little early, but not over what's there.
                let early = from - BEFORE * rate / 100;
                let there = self.pieces.range(..from).next_back();
                let start = early.max(u.offset).max(there.map_or(0, |(_, p)| p.to));
                let least = if from > u.from(at) {
                    LEAST * rate / 100
                } else {
                    FIRST * rate
                };
                let long = lead.clamp(least, LATER * rate);
                let next = self.pieces.range(from..).next();
                let most = next.map_or(end, |(&k, _)| k.min(end));
                let mut to = start.saturating_add(long);
                if to.saturating_add(rate) >= most {
                    to = most; // no crumbs
                }
                (lead, (start, to))
            };
            if best.is_none_or(|b| part.0 < b.0) {
                best = Some(part);
            }
        }
        best
    }

    /// Whether the playhead has nothing to play of this, now or within
    /// `soon` samples.
    pub(super) fn lacks(&self, at: i64, soon: i64) -> bool {
        self.want.uses.iter().any(|u| {
            if u.end <= at || u.start > at.saturating_add(soon) {
                return false;
            }
            let from = u.from(at);
            let need = if u.repeat.length > 0 {
                u.window().1
            } else {
                from.saturating_add(soon).min(u.window().1)
            };
            self.gap(from) < need
        })
    }
}

impl State {
    pub(super) fn next(&self, at: i64, quick_only: bool) -> Option<Job> {
        let rate = i64::from(self.rate.max(1));
        let soonest = self
            .entries
            .values()
            .filter_map(|e| e.quick(at, rate).map(|q| (q.0, &e.want.id, q.1)))
            .min();
        if let Some((_, id, (from, to))) = soonest {
            return Some(Job::Quick(id.clone(), from, to));
        }
        if quick_only {
            return None;
        }
        self.entries
            .values()
            .filter(|e| e.good == Good::Missing)
            .map(|e| {
                let lead = e.want.uses.iter().map(|u| u.lead(at)).min();
                (!e.urgent, lead.unwrap_or(i64::MAX), &e.want.id)
            })
            .min()
            .map(|(_, _, id)| Job::Good(id.clone()))
    }
}
