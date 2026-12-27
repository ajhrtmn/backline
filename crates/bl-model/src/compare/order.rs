//! What moved in a list: as few as can be, and the same ones from either
//! side.

use super::{Both, Index};
use crate::NodeId;
use std::collections::{HashMap, HashSet};

/// The most of these that are in the same order on both sides, each given as
/// its place in the first list, its place in the second and something of its
/// own to choose by where there's a choice. Gives back which they are.
///
/// It's a longest chain of things that each come after the last on both
/// sides, which reads the same from either.
pub fn steady<K: Ord>(all: &[(usize, usize, K)]) -> Vec<bool> {
    let mut by_a: Vec<usize> = (0..all.len()).collect();
    by_a.sort_by_key(|i| all[*i].0);
    if by_a.windows(2).all(|w| all[w[0]].1 < all[w[1]].1) {
        return vec![true; all.len()];
    }
    // How many there are in the longest chain that ends in each, and in the
    // longest that starts there.
    let mut ends = vec![0usize; all.len()];
    let mut tails: Vec<usize> = Vec::new();
    for &i in &by_a {
        let n = tails.partition_point(|b| *b < all[i].1);
        match tails.get_mut(n) {
            Some(t) => *t = all[i].1,
            None => tails.push(all[i].1),
        }
        ends[i] = n;
    }
    let longest = tails.len();
    let mut starts = vec![0usize; all.len()];
    tails.clear();
    for &i in by_a.iter().rev() {
        let down = usize::MAX - all[i].1;
        let n = tails.partition_point(|b| *b < down);
        match tails.get_mut(n) {
            Some(t) => *t = down,
            None => tails.push(down),
        }
        starts[i] = n;
    }
    let mut steps: Vec<Vec<usize>> = vec![Vec::new(); longest];
    for i in 0..all.len() {
        if ends[i] + starts[i] + 1 == longest {
            steps[ends[i]].push(i);
        }
    }
    let mut stay = vec![false; all.len()];
    let mut last: Option<usize> = None;
    for step in steps {
        let after = |i: &usize| last.is_none_or(|l| all[l].0 < all[*i].0 && all[l].1 < all[*i].1);
        let next = step.into_iter().filter(after).min_by_key(|i| &all[*i].2);
        if let Some(i) = next {
            stay[i] = true;
            last = Some(i);
        }
    }
    stay
}

/// The nodes in both songs that haven't moved: in the same stack, and in the
/// same order among those that stayed there.
pub(super) fn kept_in_place(index: &Both<Index>) -> HashSet<NodeId> {
    // Places in the walk do as places in a stack.
    let place: HashMap<NodeId, usize> = index.a.order.iter().copied().zip(0..).collect();
    let mut stacks: HashMap<Option<NodeId>, Vec<(usize, usize, NodeId)>> = HashMap::new();
    for (j, id) in index.b.order.iter().enumerate() {
        let (Some(x), Some(y)) = (index.a.at.get(id), index.b.at.get(id)) else {
            continue;
        };
        if x.spot.parent == y.spot.parent {
            let i = place.get(id).copied().unwrap_or(0);
            stacks.entry(x.spot.parent).or_default().push((i, j, *id));
        }
    }
    let mut out = HashSet::new();
    for all in stacks.values() {
        let stay = steady(all);
        out.extend(all.iter().zip(stay).filter(|x| x.1).map(|x| x.0 .2));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The order in the second list, for things named by their place in the
    /// first.
    fn moved(b: &[usize]) -> Vec<usize> {
        let all: Vec<_> = b.iter().enumerate().map(|(j, i)| (*i, j, *i)).collect();
        let stay = steady(&all);
        let mut out: Vec<_> = all
            .iter()
            .zip(stay)
            .filter(|x| !x.1)
            .map(|x| x.0 .0)
            .collect();
        out.sort();
        out
    }

    #[test]
    fn only_what_moved_counts_as_moved() {
        assert_eq!(moved(&[0, 1, 2, 3]), [0usize; 0]);
        assert_eq!(moved(&[3, 0, 1, 2]), [3]);
        assert_eq!(moved(&[1, 2, 3, 0]), [0]);
        assert_eq!(moved(&[0, 2, 3, 1, 4]), [1]);
        assert_eq!(moved(&[]), [0usize; 0]);
        // Turned round, one stays.
        assert_eq!(moved(&[3, 2, 1, 0]).len(), 3);
    }

    #[test]
    fn it_reads_the_same_from_either_side() {
        // Every order of six.
        let mut order = [0usize, 1, 2, 3, 4, 5];
        fn each(k: usize, o: &mut [usize; 6], f: &mut impl FnMut(&[usize; 6])) {
            if k == o.len() {
                return f(o);
            }
            for i in k..o.len() {
                o.swap(k, i);
                each(k + 1, o, f);
                o.swap(k, i);
            }
        }
        each(0, &mut order, &mut |o| {
            let there: Vec<_> = o.iter().enumerate().map(|(j, i)| (*i, j, *i)).collect();
            let back: Vec<_> = there.iter().map(|(i, j, k)| (*j, *i, *k)).collect();
            assert_eq!(steady(&there), steady(&back), "{o:?}");
        });
    }
}
