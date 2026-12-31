//! The way through the mixer: which strips there are and in which order they
//! play, who is heard where, and how late everything arrives. Worked out
//! from the song alone, before any of it is made.
//!
//! A plugin that looks ahead makes its strip late. Wherever strips meet, the
//! early ones wait for the latest, so what was together stays together. Those
//! that are silent count too: a mute never moves the rest.

use bl_play::{EngineSong, Way};

/// A slot that runs, as far as the way goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Runs {
    /// Its place among the strip's inserts.
    pub slot: usize,
    pub latency: usize,
    /// The row that keys it.
    pub key: Option<usize>,
}

/// What a wire is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Wire {
    Out,
    /// The nth of its row's sends.
    Send(usize),
    /// Into the nth of the strip's slots that run.
    Key(usize),
}

/// A way from one strip into another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Lead {
    pub from: usize,
    pub to: usize,
    pub wire: Wire,
    /// Whether anything is heard through it.
    pub sounds: bool,
    /// How long it holds sound back.
    pub delay: usize,
}

/// A strip on the way. The last one is the master.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Stop {
    /// Its sound is heard somewhere: else it's left out.
    pub plays: bool,
    /// How late what it's fed arrives, and with it its own clips.
    pub late: usize,
    pub slots: Vec<Runs>,
    /// For each of those: how long the strip waits for its key first, and
    /// how late the sound is after it.
    pub around: Vec<(usize, usize)>,
    /// How late it leaves.
    pub leaves: usize,
}

#[derive(Debug, Default)]
pub(crate) struct Route {
    /// By row, and the master after them.
    pub stops: Vec<Stop>,
    pub leads: Vec<Lead>,
    /// The strips, each after all that lead into it.
    pub order: Vec<usize>,
    /// By strip: its leads that sound.
    out: Vec<Vec<usize>>,
}

impl Route {
    /// `slots` gives the slots that run on a row, or (none) the master.
    pub fn of(song: &EngineSong, slots: impl Fn(Option<usize>) -> Vec<Runs>) -> Route {
        let ways = song.ways();
        let master = ways.len();
        let mut stops: Vec<Stop> = Vec::with_capacity(master + 1);
        for row in 0..=master {
            let own = Some(row).filter(|r| *r < master);
            let carries = own.is_none_or(|r| ways[r].carries);
            stops.push(Stop {
                slots: if carries { slots(own) } else { Vec::new() },
                ..Default::default()
            });
        }
        let mut route = Route {
            leads: leads(song, &ways, &stops),
            stops,
            order: Vec::new(),
            out: vec![Vec::new(); master + 1],
        };
        let mut into: Vec<Vec<usize>> = vec![Vec::new(); master + 1];
        for (k, l) in route.leads.iter().enumerate() {
            into[l.to].push(k);
        }
        route.put_in_order(&mut into);
        route.line_up(&into);
        route.leave_out_the_silent(&into);
        route.read_later_instead_of_waiting(&into);
        for k in 0..route.leads.len() {
            let l = route.leads[k];
            if l.sounds {
                let leaves = route.stops[l.from].leaves;
                route.leads[k].delay = route.due(&l).saturating_sub(leaves);
                route.out[l.from].push(k);
            }
        }
        route
    }

    /// How late sound has to be where it's led, of a lead that sounds.
    fn due(&self, l: &Lead) -> usize {
        let to = &self.stops[l.to];
        match l.wire {
            Wire::Key(slot) => to.around[slot].1 - to.slots[slot].latency,
            _ => to.late,
        }
    }

    /// Where a strip's sound is heard.
    pub fn out_of(&self, at: usize) -> impl Iterator<Item = &Lead> {
        self.out[at].iter().map(|l| &self.leads[*l])
    }

    pub fn master(&self) -> usize {
        self.stops.len() - 1
    }

    /// Sources first, siblings as in the song. A way that would come round
    /// to where it started is cut: the model refuses those, but two merged
    /// songs might have one.
    fn put_in_order(&mut self, into: &mut [Vec<usize>]) {
        #[derive(Clone, Copy, PartialEq)]
        enum Been {
            Not,
            Here,
            Done,
        }
        let mut been = vec![Been::Not; self.stops.len()];
        let mut cut = Vec::new();
        let mut path = vec![(self.master(), 0)];
        been[self.master()] = Been::Here;
        while let Some((at, next)) = path.last_mut() {
            let Some(&lead) = into[*at].get(*next) else {
                been[*at] = Been::Done;
                self.order.push(*at);
                path.pop();
                continue;
            };
            *next += 1;
            let from = self.leads[lead].from;
            match been[from] {
                Been::Not => {
                    been[from] = Been::Here;
                    path.push((from, 0));
                }
                Been::Here => cut.push(lead),
                Been::Done => {}
            }
        }
        // What leads nowhere, or only round in circles, isn't played.
        for list in into.iter_mut() {
            list.retain(|l| !cut.contains(l) && been[self.leads[*l].from] == Been::Done);
        }
        for (k, l) in self.leads.iter_mut().enumerate() {
            l.sounds &= !cut.contains(&k) && been[l.from] == Been::Done && been[l.to] == Been::Done;
        }
    }

    /// How late everything is.
    fn line_up(&mut self, into: &[Vec<usize>]) {
        for &at in &self.order {
            let leaves = |l: &usize| self.stops[self.leads[*l].from].leaves;
            let fed = into[at].iter();
            let fed = fed.filter(|l| !matches!(self.leads[**l].wire, Wire::Key(_)));
            let late = fed.map(leaves).max().unwrap_or(0);
            let keyed = |slot: usize| {
                let mut keys = into[at].iter();
                keys.find(|l| self.leads[**l].wire == Wire::Key(slot))
                    .map(leaves)
            };
            let mut now = late;
            let around = self.stops[at].slots.iter().enumerate().map(|(k, s)| {
                let wait = keyed(k).unwrap_or(0).saturating_sub(now);
                now += wait + s.latency;
                (wait, now)
            });
            let around = around.collect();
            let stop = &mut self.stops[at];
            (stop.late, stop.around, stop.leaves) = (late, around, now);
        }
    }

    fn leave_out_the_silent(&mut self, into: &[Vec<usize>]) {
        let master = self.master();
        self.stops[master].plays = true;
        for &at in self.order.iter().rev() {
            for &l in &into[at] {
                let lead = &mut self.leads[l];
                lead.sounds &= self.stops[at].plays;
                self.stops[lead.from].plays |= lead.sounds;
            }
        }
    }

    /// A strip that only plays clips doesn't need its sound held back: it
    /// reads them that much later.
    fn read_later_instead_of_waiting(&mut self, into: &[Vec<usize>]) {
        let mut soonest = vec![usize::MAX; self.stops.len()];
        for l in self.leads.iter().filter(|l| l.sounds) {
            soonest[l.from] = soonest[l.from].min(self.due(l));
        }
        for (at, due) in soonest.into_iter().enumerate() {
            let fed = into[at].iter().any(|l| self.leads[*l].sounds);
            let stop = &mut self.stops[at];
            if stop.plays && !fed && stop.slots.is_empty() && due != usize::MAX {
                (stop.late, stop.leaves) = (due, due);
            }
        }
    }
}

/// What a plugin costs, where a strip without any costs 1.
const PLUGIN: usize = 20;

impl Route {
    fn cost(&self, at: usize) -> usize {
        1 + PLUGIN * self.stops[at].slots.len()
    }

    /// The strips that play, shared out: a list of rounds, one after the
    /// other, each with shares that can be done at the same time, none
    /// needing another's of its round. `most` shares a round, and fewer where
    /// there's too little to do. The same for everyone, however many hands
    /// they have, so a render is the same everywhere.
    pub fn shares(&self, most: usize) -> Vec<Vec<Vec<usize>>> {
        let playing = self.order.iter().copied();
        let playing: Vec<usize> = playing.filter(|at| self.stops[*at].plays).collect();
        let worth: usize = playing.iter().map(|at| self.cost(*at)).sum();
        if most <= 1 || worth < 2 * PLUGIN {
            return vec![vec![playing]];
        }
        let mut into: Vec<Vec<usize>> = vec![Vec::new(); self.stops.len()];
        for l in self.leads.iter().filter(|l| l.sounds) {
            into[l.to].push(l.from);
        }
        // A strip comes the round after the last of those that lead into it.
        let mut round = vec![0; self.stops.len()];
        let mut rounds: Vec<Vec<usize>> = Vec::new();
        for at in playing {
            round[at] = into[at].iter().map(|f| round[*f] + 1).max().unwrap_or(0);
            if rounds.len() <= round[at] {
                rounds.resize(round[at] + 1, Vec::new());
            }
            rounds[round[at]].push(at);
        }
        let share = |strips: Vec<usize>| {
            let all: usize = strips.iter().map(|at| self.cost(*at)).sum();
            let shares = (all / PLUGIN).clamp(1, most);
            let mut out = vec![Vec::new(); shares];
            let mut done = 0;
            for at in strips {
                // Neighbours stay together: they mostly lead to one place.
                out[(done * shares / all).min(shares - 1)].push(at);
                done += self.cost(at);
            }
            out.retain(|s| !s.is_empty());
            out
        };
        rounds.into_iter().map(share).collect()
    }
}

/// Every way there is, in the order of the song.
fn leads(song: &EngineSong, ways: &[Way], stops: &[Stop]) -> Vec<Lead> {
    let master = ways.len();
    let mut leads = Vec::new();
    for (row, way) in ways.iter().enumerate().filter(|(_, w)| w.carries) {
        let mut lead = |to, wire, sounds| {
            leads.push(Lead {
                from: row,
                to,
                wire,
                sounds,
                delay: 0,
            });
        };
        lead(way.to.unwrap_or(master), Wire::Out, way.heard);
        let node = &song.rows()[row];
        for (n, (send, bus)) in node.sends.iter().zip(song.send_busses(row)).enumerate() {
            // Past the last bus there is none (`bl-play`'s tree.rs).
            let to = usize::try_from(send.to).ok().filter(|t| *t != row);
            if let Some(to) = to.filter(|_| node.active && *bus >= 0) {
                lead(to, Wire::Send(n), way.sends && send.on);
            }
        }
    }
    for (row, stop) in stops.iter().enumerate() {
        for (k, slot) in stop.slots.iter().enumerate() {
            if let Some(from) = slot.key.filter(|k| *k != row && ways[*k].carries) {
                leads.push(Lead {
                    from,
                    to: row,
                    wire: Wire::Key(k),
                    sounds: true,
                    delay: 0,
                });
            }
        }
    }
    leads
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_commands::{CommandLog, Context};
    use bl_model::Project;

    /// Kick and Snare in Drums, Vox, and a bus; and what's done to them.
    /// A limiter is 10 frames late here.
    fn route(lines: &[&str]) -> (Route, Vec<String>) {
        let mut p = Project::new(Some(1)).unwrap();
        let mut log = CommandLog::default();
        let band = [
            "track.add stack Drums",
            "track.add audio Kick --in Drums",
            "track.add audio Snare --in Drums",
            "track.add audio Vox",
            "track.add aux Verb",
        ];
        for line in band.iter().chain(lines) {
            let done = log.run(&mut p, line, &Context { now_ms: 0 });
            done.unwrap_or_else(|e| panic!("{line}: {e}"));
        }
        let none = Default::default();
        let blank = EngineSong::blank();
        let song = bl_play::song_from(&p.snapshot(), &[], (0, 0), &none, &blank);
        let slots = |row: Option<usize>| {
            let Some(row) = row else { return Vec::new() };
            let inserts = bl_play::inserts_of(&song.rows()[row]).iter().enumerate();
            let runs = |(slot, i): (usize, &bl_play::EnginePlugin)| Runs {
                slot,
                latency: if i.kind == "limiter" { 10 } else { 0 },
                key: song.key_row(row, slot),
            };
            inserts.map(runs).collect()
        };
        let names = song.rows().iter().map(|n| n.name.clone());
        (
            Route::of(&song, slots),
            names.chain(["master".into()]).collect(),
        )
    }

    /// How late a strip is, as it's fed and as it leaves.
    fn late((r, names): &(Route, Vec<String>), name: &str) -> (usize, usize) {
        let s = &r.stops[names.iter().position(|n| n == name).unwrap()];
        (s.late, s.leaves)
    }

    fn waits((r, names): &(Route, Vec<String>)) -> Vec<String> {
        let held = r.leads.iter().filter(|l| l.sounds && l.delay > 0);
        held.map(|l| format!("{} to {} by {}", names[l.from], names[l.to], l.delay))
            .collect()
    }

    #[test]
    fn everyone_waits_for_the_latest_and_a_strip_with_only_clips_reads_them_later() {
        let r = route(&["insert.add Kick limiter", "insert.add Vox compressor"]);
        assert_eq!(late(&r, "Kick"), (0, 10));
        // Snare has nothing to hold back; Vox's compressor hears it on time.
        assert_eq!((late(&r, "Snare"), late(&r, "Vox")), ((10, 10), (0, 0)));
        assert_eq!(late(&r, "master"), (10, 10));
        assert_eq!(waits(&r), ["Vox to master by 10"]);
        // Two on the way add up.
        let r = route(&["insert.add Kick limiter", "insert.add Drums limiter"]);
        assert_eq!((late(&r, "master").0, late(&r, "Vox")), (20, (20, 20)));
        assert!(waits(&r).is_empty());
    }

    #[test]
    fn a_mute_moves_nothing_and_leaves_what_is_not_heard_out() {
        let r = route(&["insert.add Kick limiter", "mute Kick"]);
        assert_eq!(late(&r, "Vox"), (10, 10));
        let playing = |(r, names): &(Route, Vec<String>)| -> Vec<String> {
            let plays = r.order.iter().filter(|at| r.stops[**at].plays);
            plays.map(|at| names[*at].clone()).collect()
        };
        assert_eq!(playing(&r), ["Snare", "Drums", "Vox", "Verb", "master"]);
        // Heard through a send alone, or because it keys something.
        let r = route(&["mute Drums", "mute Verb", "send.set Vox Verb -6"]);
        assert_eq!(playing(&r), ["Vox", "master"]);
        let r = route(&[
            "mute Kick",
            "insert.add Vox gate",
            "insert.sidechain Vox 1 Kick",
        ]);
        assert_eq!(
            playing(&r),
            ["Kick", "Snare", "Drums", "Vox", "Verb", "master"]
        );
    }

    #[test]
    fn a_strip_waits_for_a_key_that_is_late_and_a_key_for_the_strip() {
        let key = "insert.sidechain Vox 1 Kick";
        let r = route(&["insert.add Vox compressor", key, "insert.add Kick limiter"]);
        let (all, names) = &r;
        let vox = &all.stops[names.iter().position(|n| n == "Vox").unwrap()];
        assert_eq!(
            (vox.late, &vox.around[..], vox.leaves),
            (0, &[(10, 10)][..], 10)
        );
        assert!(waits(&r).is_empty());
        // The slot that listens is late itself: the key waits.
        let r = route(&[
            "insert.add Vox limiter",
            "insert.add Vox gate",
            "insert.sidechain Vox 2 Kick",
        ]);
        assert_eq!(waits(&r), ["Drums to master by 10", "Kick to Vox by 10"]);
    }

    #[test]
    fn shares_hold_every_strip_once_and_none_needs_another_of_its_round() {
        let (r, _) = route(&[
            "send.set Kick Verb -3",
            "send.set Drums Verb -3",
            "insert.add Kick compressor",
            "insert.add Snare compressor",
            "insert.add Vox compressor",
            "insert.add Drums compressor",
            "insert.add Verb compressor",
        ]);
        assert_eq!(r.shares(1), [[r.order.clone()]]);
        let rounds = r.shares(8);
        assert_eq!(
            rounds.iter().map(Vec::len).collect::<Vec<_>>(),
            [3, 1, 1, 1]
        );
        let mut done: Vec<usize> = Vec::new();
        for round in &rounds {
            for (k, share) in round.iter().enumerate() {
                for l in r.leads.iter().filter(|l| l.sounds && share.contains(&l.to)) {
                    let mut others = round.iter().enumerate();
                    assert!(!others.any(|(o, s)| o != k && s.contains(&l.from)));
                    assert!(done.contains(&l.from) || share.contains(&l.from));
                }
            }
            done.extend(round.iter().flatten());
        }
        done.sort_unstable();
        assert_eq!(done, (0..r.stops.len()).collect::<Vec<_>>());
        // Too little to share.
        assert_eq!(route(&[]).0.shares(8).len(), 1);
    }
}
