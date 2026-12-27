//! What a solo leaves to be heard: one rule, for the song as it plays and
//! for what's bounced or frozen from it.

use crate::{can_go, NodeId, NodeSnapshot, Output, ProjectSnapshot};
use std::collections::HashMap;

/// Whether each track and stack, in tree order, is silenced because
/// something else is soloed. Empty when nothing is.
///
/// Heard are what's soloed, what's in it, what plays into it, and whatever
/// all of that goes through on its way out. An aux that's only sent to is
/// silent, as other tracks are.
pub fn silenced(s: &ProjectSnapshot) -> Vec<bool> {
    let walk = s.walk();
    let mut above: Vec<usize> = Vec::new();
    let mut parents: Vec<Option<usize>> = Vec::with_capacity(walk.len());
    let mut on: Vec<bool> = Vec::with_capacity(walk.len());
    // Soloed itself, or inside something that is.
    let mut soloed: Vec<bool> = Vec::with_capacity(walk.len());
    for (i, (depth, n)) in walk.iter().enumerate() {
        above.truncate(*depth);
        let parent = above.last().copied();
        let plays = n.on(parent.is_none_or(|p| on[p]));
        soloed.push(plays && (n.solo || parent.is_some_and(|p| soloed[p])));
        on.push(plays);
        parents.push(parent);
        above.push(i);
    }
    if !soloed.contains(&true) {
        return Vec::new();
    }
    let ids: HashMap<NodeId, usize> = walk.iter().enumerate().map(|(i, w)| (w.1.id, i)).collect();
    let next = |i: usize| way_out(walk[i].1, &ids, |k| walk[k].1).or(parents[i]);
    let mut heard = soloed.clone();
    for i in 0..walk.len() {
        // What it goes through, from here on. No song goes in circles, but
        // two merged ones might.
        let way = || std::iter::successors(Some(i), |&k| next(k)).take(walk.len());
        if soloed[i] {
            way().for_each(|k| heard[k] = true);
        } else if on[i] && way().any(|k| soloed[k]) {
            heard[i] = true;
        }
    }
    // Silence on a stack is silence on all that's in it.
    for i in (0..walk.len()).rev().filter(|&i| on[i]) {
        if let (true, Some(p)) = (heard[i], parents[i]) {
            heard[p] = true;
        }
    }
    heard.into_iter().map(|h| !h).collect()
}

/// The bus a node's output is set to, if it goes there.
fn way_out<'a>(
    n: &NodeSnapshot,
    ids: &HashMap<NodeId, usize>,
    node: impl Fn(usize) -> &'a NodeSnapshot,
) -> Option<usize> {
    let Output::Bus(b) = n.output else {
        return None;
    };
    let to = ids.get(&b).copied()?;
    (node(to).id != n.id && can_go(n.kind, node(to).kind)).then_some(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NodeKind::*, Project};

    /// Who's heard, by name, in tree order.
    fn heard(p: &Project) -> String {
        let s = p.snapshot();
        let quiet = silenced(&s);
        let names = s.walk().into_iter().enumerate();
        let names = names.filter(|(i, _)| !quiet.get(*i).copied().unwrap_or(false));
        names
            .map(|(_, (_, n))| n.name.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Band [Kick, Amps [Gtr]], Bus, Vox, Verb
    fn song() -> (Project, [NodeId; 7]) {
        let mut p = Project::new(Some(1)).unwrap();
        let band = p.add_node(None, SummingStack, "Band").unwrap();
        let kick = p.add_node(Some(band), AudioTrack, "Kick").unwrap();
        let amps = p.add_node(Some(band), FolderStack, "Amps").unwrap();
        let gtr = p.add_node(Some(amps), AudioTrack, "Gtr").unwrap();
        let bus = p.add_node(None, AuxTrack, "Bus").unwrap();
        let vox = p.add_node(None, AudioTrack, "Vox").unwrap();
        let verb = p.add_node(None, AuxTrack, "Verb").unwrap();
        p.set_send(vox, verb, -6.0, false).unwrap();
        (p, [band, kick, amps, gtr, bus, vox, verb])
    }

    #[test]
    fn a_solo_brings_what_is_in_it_and_the_stacks_it_is_in() {
        let (mut p, [band, kick, amps, _, _, vox, _]) = song();
        assert!(silenced(&p.snapshot()).is_empty());
        p.set_solo(kick, true).unwrap();
        assert_eq!(heard(&p), "Band Kick");
        p.set_solo(vox, true).unwrap();
        assert_eq!(heard(&p), "Band Kick Vox");
        p.set_solo(kick, false).unwrap();
        p.set_solo(vox, false).unwrap();
        p.set_solo(amps, true).unwrap();
        assert_eq!(heard(&p), "Band Amps Gtr");
        p.set_solo(amps, false).unwrap();
        p.set_solo(band, true).unwrap();
        assert_eq!(heard(&p), "Band Kick Amps Gtr");
    }

    #[test]
    fn a_solo_brings_what_plays_into_it_and_what_it_plays_through() {
        let (mut p, [band, kick, _, _, bus, _, _]) = song();
        p.set_output(band, Output::Bus(bus)).unwrap();
        p.set_solo(bus, true).unwrap();
        assert_eq!(heard(&p), "Band Kick Amps Gtr Bus");
        p.set_solo(bus, false).unwrap();
        p.set_solo(kick, true).unwrap();
        assert_eq!(heard(&p), "Band Kick Bus");
    }

    #[test]
    fn a_solo_on_what_is_switched_off_counts_for_nothing() {
        let (mut p, [band, kick, ..]) = song();
        p.set_solo(kick, true).unwrap();
        p.set_active(band, false).unwrap();
        assert!(silenced(&p.snapshot()).is_empty());
    }
}
