//! Where every track sits and leads in the engine: its folder, its busses.

use crate::steps::sends_of;
use crate::types::EngineNode;
use bl_model::NodeKind;

/// Tracktion numbers its aux busses 0 to 31; busses past that get no sends.
pub(crate) const MAX_BUSSES: usize = 32;

pub(crate) fn is_folder(kind: NodeKind) -> bool {
    kind == NodeKind::SummingStack || is_plain_folder(kind)
}

/// One that carries no audio of its own.
pub(crate) fn is_plain_folder(kind: NodeKind) -> bool {
    matches!(kind, NodeKind::FolderStack | NodeKind::VcaTrack)
}

/// Where each node sits in the engine. Tracktion plays a track inside a
/// submix folder into that folder only, and lets only top-level tracks
/// output into another audio track. So the engine tree follows the sound,
/// not the screen: a node routed to a summing stack goes inside that folder;
/// a node routed to an aux bus goes to the top level and outputs into it.
/// In a summing stack a plain folder is passed over: it adds nothing to the
/// sound, and Tracktion would lose the stacks and folders inside it. (One
/// with sends of its own sums, for Tracktion; its inserts aren't played.)
pub(crate) fn engine_parents(nodes: &[EngineNode]) -> Vec<i32> {
    let at = |i: i32| usize::try_from(i).ok().filter(|&k| k < nodes.len());
    let mut parents: Vec<i32> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| match at(n.output).filter(|&o| o != i) {
            Some(o) if nodes[o].kind == NodeKind::SummingStack => o as i32,
            Some(_) => -1,
            // A frozen stack is a track, and nothing sits inside one.
            None => at(n.parent)
                .filter(|&p| p != i && is_folder(nodes[p].kind))
                .map_or(-1, |p| p as i32),
        })
        .collect();
    // The model refuses routes that loop. If one ever arrives, it's cut
    // here: a track inside itself can't be built.
    for i in 0..parents.len() {
        let (mut k, mut hops) = (parents[i], 0);
        while k >= 0 && k as usize != i && hops <= nodes.len() {
            k = parents[k as usize];
            hops += 1;
        }
        if k >= 0 {
            parents[i] = -1;
        }
    }
    let up = |p: i32| usize::try_from(p).ok();
    let sums =
        |n: &EngineNode| n.kind == NodeKind::SummingStack || sends_of(n).iter().any(|s| s.to >= 0);
    let straight = |&p: &i32| {
        let mut above = std::iter::successors(up(p), |&k| up(parents[k]));
        let stack = above.find(|&k| sums(&nodes[k]));
        stack.map_or(p, |k| k as i32)
    };
    parents.iter().map(straight).collect()
}

/// Stacks that nothing sits in are busses: Tracktion leaves out one without
/// tracks, and with it what's sent there.
pub(crate) fn empty_stacks_are_busses(nodes: &mut [EngineNode]) {
    let parents = engine_parents(nodes);
    let mut holds = vec![false; nodes.len()];
    for &i in parents_first(&parents).iter().rev() {
        // A folder with nothing in it is nothing either.
        let counts =
            holds[i] || !is_folder(nodes[i].kind) || nodes[i].kind == NodeKind::SummingStack;
        if let Some(p) = usize::try_from(parents[i]).ok().filter(|_| counts) {
            holds[p] = true;
        }
    }
    for (n, holds) in nodes.iter_mut().zip(holds) {
        if !holds && n.kind == NodeKind::SummingStack {
            n.kind = NodeKind::AuxTrack;
        }
    }
}

/// Silence every track that sits in a plain folder that's muted: the engine
/// may not have it in there (`engine_parents`).
pub(crate) fn mute_with_folders(nodes: &mut [EngineNode]) {
    let plain = |n: &EngineNode| is_plain_folder(n.kind);
    // A parent comes before what's in it, so it knows already.
    let mut muted = vec![false; nodes.len()];
    for i in 0..nodes.len() {
        let above = usize::try_from(nodes[i].parent).ok().filter(|&p| p < i);
        let above = above.filter(|&p| nodes[i].output < 0 && plain(&nodes[p]) && muted[p]);
        nodes[i].silenced |= above.is_some();
        muted[i] = nodes[i].mute || above.is_some();
    }
}

pub(crate) fn parents_first(parents: &[i32]) -> Vec<usize> {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); parents.len()];
    let mut roots = Vec::new();
    for (i, &p) in parents.iter().enumerate() {
        match usize::try_from(p) {
            Ok(p) => children[p].push(i),
            Err(_) => roots.push(i),
        }
    }
    let mut out = Vec::with_capacity(parents.len());
    let mut todo: Vec<usize> = roots.into_iter().rev().collect();
    while let Some(i) = todo.pop() {
        out.push(i);
        todo.extend(children[i].iter().rev());
    }
    out
}

/// Aux busses are numbered in the order the song first sends to them.
pub(crate) fn number_busses(nodes: &[EngineNode]) -> (Vec<i32>, Vec<Vec<i32>>) {
    let mut returns = vec![-1; nodes.len()];
    let mut next = 0;
    let busses = nodes
        .iter()
        .map(|n| {
            n.sends
                .iter()
                .map(|s| {
                    let Some(r) = usize::try_from(s.to).ok().and_then(|k| returns.get_mut(k))
                    else {
                        return -1;
                    };
                    if *r < 0 && (next as usize) < MAX_BUSSES {
                        *r = next;
                        next += 1;
                    }
                    *r
                })
                .collect()
        })
        .collect();
    (returns, busses)
}
