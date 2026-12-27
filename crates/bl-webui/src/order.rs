//! Where a track lands when it's dragged by its header or strip, or moved by
//! a key (M6 piece 8a). Both windows and the keys end in `track.move`, so
//! there's one rule for all: this file finds the place, `track.move` goes
//! there.
//!
//! Over a track's near half it lands before it, over its far half after it.
//! A stack's middle takes it in. After the last track of a stack it can also
//! go out of it: towards the left in the track view, near the end in both.

use bl_commands::quote;
use bl_web::{NodeView, SongView};
use std::collections::HashSet;

/// A track or stack held by its header or strip.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Held {
    pub id: String,
    /// Where it goes if it's let go now.
    pub place: Option<Place>,
}

/// A place for the track that's held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    /// The stack it goes in (its place in the view); `None` is the top level.
    pub stack: Option<usize>,
    /// Which of that stack's it will be, itself not counted.
    pub at: usize,
    pub mark: Mark,
    /// It's there already.
    pub same: bool,
}

/// How the place is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    /// A line before or after this track, as far in as `depth`.
    Line {
        node: usize,
        after: bool,
        depth: usize,
    },
    /// This stack lights up.
    Into(usize),
}

/// A track as drawn: its place in the view, and where it starts and ends
/// along the window, its lanes with it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Row {
    pub node: usize,
    pub from: f32,
    pub to: f32,
}

fn is_stack(n: &NodeView) -> bool {
    n.kind.ends_with("_stack")
}

/// The song's tracks as a tree, by their depths.
struct Tree<'a>(&'a [NodeView]);

impl Tree<'_> {
    fn parent(&self, i: usize) -> Option<usize> {
        let d = self.0[i].depth;
        (0..i).rev().find(|&k| self.0[k].depth < d)
    }

    /// One past everything in it.
    fn end(&self, i: usize) -> usize {
        let d = self.0[i].depth;
        let more = self.0[i + 1..].iter().take_while(|n| n.depth > d);
        i + 1 + more.count()
    }

    /// The tracks right in a stack, or at the top level.
    fn kids(&self, of: Option<usize>) -> Vec<usize> {
        let (mut k, end) = match of {
            Some(p) => (p + 1, self.end(p)),
            None => (0, self.0.len()),
        };
        let mut out = Vec::new();
        while k < end {
            out.push(k);
            k = self.end(k);
        }
        out
    }

    /// How deep it's nested inside, itself counted.
    fn levels(&self, i: usize) -> usize {
        let deepest = self.0[i..self.end(i)].iter().map(|n| n.depth).max();
        deepest.unwrap_or(0) - self.0[i].depth + 1
    }

    /// Whether `moved` may go in this stack.
    fn takes(&self, stack: usize, moved: usize) -> bool {
        let own = moved..self.end(moved);
        let deep = self.0[stack].depth + 1 + self.levels(moved);
        is_stack(&self.0[stack]) && !own.contains(&stack) && deep <= bl_model::limits::MAX_DEPTH
    }

    /// The place before or after `node`, among those it's with.
    fn beside(&self, moved: usize, node: usize, after: bool) -> Option<Place> {
        let stack = self.parent(node);
        if stack.is_some_and(|s| !self.takes(s, moved)) {
            return None;
        }
        let kids = self.kids(stack);
        let was = kids.iter().position(|&k| k == moved);
        let at = kids.iter().position(|&k| k == node)? + usize::from(after);
        let at = at - usize::from(was.is_some_and(|w| w < at));
        let depth = self.0[node].depth;
        Some(Place {
            stack,
            at,
            mark: Mark::Line { node, after, depth },
            same: was == Some(at),
        })
    }

    fn within(&self, moved: usize, stack: usize) -> Option<Place> {
        if !self.takes(stack, moved) {
            return None;
        }
        let kids = self.kids(Some(stack));
        let others = kids.iter().filter(|&&k| k != moved).count();
        Some(Place {
            stack: Some(stack),
            at: others,
            mark: Mark::Into(stack),
            same: kids.last() == Some(&moved),
        })
    }
}

/// What the window's rows leave out: what's in folded stacks, and hidden
/// tracks.
#[derive(Clone, Copy)]
pub(crate) struct Seen<'a> {
    pub folded: &'a HashSet<String>,
    pub hidden_too: bool,
}

impl Seen<'_> {
    fn row(&self, n: &NodeView) -> bool {
        self.hidden_too || !n.away
    }
}

/// Where `moved` lands when it's let go `at` along the window. `out_of` is
/// how deep it may stay after a stack's last track (the pointer is left of
/// what's deeper). `None` over itself, or where it can't go.
pub(crate) fn over(
    nodes: &[NodeView],
    seen: Seen<'_>,
    rows: &[Row],
    moved: usize,
    at: f32,
    out_of: usize,
) -> Option<Place> {
    let tree = Tree(nodes);
    let own = moved..tree.end(moved);
    let last = rows.last()?;
    let shows = |k: usize| seen.row(&nodes[k]);
    let ends = |k: usize| !(tree.end(k)..nodes.len()).any(shows);
    if at >= last.to {
        // Below everything on screen: the song's end, if that's here.
        let top = tree.kids(None).into_iter().rfind(|&k| shows(k))?;
        let ends = ends(last.node);
        return ends.then(|| tree.beside(moved, top, true)).flatten();
    }
    let row = rows.iter().find(|r| at < r.to)?;
    let node = row.node;
    if own.contains(&node) {
        return None;
    }
    let share = (at - row.from) / (row.to - row.from).max(1.0);
    let n = &nodes[node];
    if is_stack(n) && share >= 0.25 {
        let shut = seen.folded.contains(&n.id) || !(node + 1..tree.end(node)).any(shows);
        if share < 0.75 {
            return tree.within(moved, node);
        }
        if !shut {
            let first = (node + 1..tree.end(node)).find(|&k| shows(k))?;
            return tree.beside(moved, first, false);
        }
        return tree.beside(moved, node, true);
    }
    if share < 0.5 {
        return tree.beside(moved, node, false);
    }
    // After it, and out of the stacks it's the last of, if that's meant.
    let ends = ends(node) && share >= 0.75;
    let depth = if ends {
        out_of.min(n.depth.saturating_sub(1))
    } else {
        out_of
    };
    let mut after = node;
    while nodes[after].depth > depth {
        let Some(p) = tree.parent(after) else { break };
        let mut rest = (tree.end(after)..tree.end(p)).filter(|k| !own.contains(k));
        if rest.any(shows) {
            break;
        }
        after = p;
    }
    if own.contains(&after) {
        return None;
    }
    let mut place = tree.beside(moved, after, true)?;
    // The line stays under the track that's pointed at.
    if let Mark::Line { depth, .. } = place.mark {
        let after = true;
        place.mark = Mark::Line { node, after, depth };
    }
    Some(place)
}

/// The command that puts it there. Everything by its id: it may have been
/// renamed since it was picked up.
pub(crate) fn command(nodes: &[NodeView], moved: usize, p: &Place) -> String {
    let to = match p.stack {
        Some(s) => format!("--in {}", quote(&nodes[s].id)),
        None => "--top".into(),
    };
    format!("track.move {} {to} --at {}", quote(&nodes[moved].id), p.at)
}

/// The selected track one place up or down, as the rows show it: into an
/// open stack it comes to, and out at the ends of its own.
pub(crate) fn step(
    view: &SongView,
    seen: Seen<'_>,
    selected: Option<&str>,
    down: bool,
) -> Result<String, &'static str> {
    let nodes = &view.nodes[..];
    let tree = Tree(nodes);
    let moved = nodes.iter().position(|n| Some(n.id.as_str()) == selected);
    let moved = moved.ok_or("select a track first")?;
    let stack = tree.parent(moved);
    let mut kids = tree.kids(stack);
    kids.retain(|&k| k == moved || seen.row(&nodes[k]));
    let at = kids.iter().position(|&k| k == moved).unwrap_or(0);
    let next = if down {
        kids.get(at + 1)
    } else {
        at.checked_sub(1).map(|k| &kids[k])
    };
    let place = match (next, stack) {
        (Some(&k), _) => {
            let open = is_stack(&nodes[k]) && !seen.folded.contains(&nodes[k].id);
            let enters = open && tree.takes(k, moved);
            match (enters, tree.end(k) > k + 1, down) {
                (true, true, true) => tree.beside(moved, k + 1, false),
                (true, ..) => tree.within(moved, k),
                (false, ..) => tree.beside(moved, k, down),
            }
        }
        (None, Some(s)) => tree.beside(moved, s, down),
        (None, None) if down => return Err("it's the last track already"),
        (None, None) => return Err("it's the first track already"),
    };
    let place = place.ok_or("it can't go there")?;
    Ok(command(nodes, moved, &place))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_web::Session;

    fn seen(folded: &HashSet<String>) -> Seen<'_> {
        let hidden_too = false;
        Seen { folded, hidden_too }
    }

    /// Drums [Kick, Snare, Toms [Hi, Lo]], Bass, Gtrs [L, R]
    fn song() -> Session {
        let mut s = Session::empty().unwrap();
        for line in [
            "track.add stack Drums",
            "track.add audio Kick --in Drums",
            "track.add audio Snare --in Drums",
            "track.add folder Toms --in Drums",
            "track.add audio Hi --in Toms",
            "track.add audio Lo --in Toms",
            "track.add audio Bass",
            "track.add stack Gtrs",
            "track.add audio L --in Gtrs",
            "track.add audio R --in Gtrs",
        ] {
            s.run(line, 0).unwrap();
        }
        s
    }

    fn told(v: &SongView) -> String {
        let row = |n: &NodeView| format!("{}{}", "-".repeat(n.depth), n.name);
        v.nodes.iter().map(row).collect::<Vec<_>>().join(" ")
    }

    fn rows(v: &SongView, folded: &HashSet<String>) -> Vec<Row> {
        let tree: Vec<(&str, usize)> = v.nodes.iter().map(|n| (n.id.as_str(), n.depth)).collect();
        let shown = crate::edit::visible_rows(&tree, folded);
        let row = |(k, node): (usize, usize)| Row {
            node,
            from: k as f32 * 100.0,
            to: k as f32 * 100.0 + 100.0,
        };
        shown.into_iter().enumerate().map(row).collect()
    }

    fn at(v: &SongView, name: &str) -> usize {
        v.nodes.iter().position(|n| n.name == name).unwrap()
    }

    /// Let `what` go this share of the way down `on`.
    fn drop_on(s: &mut Session, what: &str, on: &str, share: f32, out_of: usize) -> String {
        let v = s.view();
        let none = HashSet::new();
        let y = (at(&v, on) as f32 + share) * 100.0;
        let moved = at(&v, what);
        match over(&v.nodes, seen(&none), &rows(&v, &none), moved, y, out_of) {
            None => "nowhere".into(),
            Some(p) if p.same => "same".into(),
            Some(p) => {
                s.run(&command(&v.nodes, moved, &p), 0).unwrap();
                told(&s.view())
            }
        }
    }

    #[test]
    fn each_part_of_a_row_is_a_place() {
        let deep = usize::MAX;
        for (what, on, share, out_of, then) in [
            (
                "Bass",
                "Kick",
                0.2,
                deep,
                "Drums -Bass -Kick -Snare -Toms --Hi --Lo Gtrs -L -R",
            ),
            (
                "Bass",
                "Kick",
                0.8,
                deep,
                "Drums -Kick -Bass -Snare -Toms --Hi --Lo Gtrs -L -R",
            ),
            (
                "Bass",
                "Drums",
                0.1,
                deep,
                "Bass Drums -Kick -Snare -Toms --Hi --Lo Gtrs -L -R",
            ),
            (
                "Bass",
                "Drums",
                0.5,
                deep,
                "Drums -Kick -Snare -Toms --Hi --Lo -Bass Gtrs -L -R",
            ),
            (
                "Bass",
                "Drums",
                0.9,
                deep,
                "Drums -Bass -Kick -Snare -Toms --Hi --Lo Gtrs -L -R",
            ),
            // After the last of two stacks: in both, in one, in none.
            (
                "Kick",
                "Lo",
                0.6,
                deep,
                "Drums -Snare -Toms --Hi --Lo --Kick Bass Gtrs -L -R",
            ),
            (
                "Kick",
                "Lo",
                0.6,
                1,
                "Drums -Snare -Toms --Hi --Lo -Kick Bass Gtrs -L -R",
            ),
            (
                "Kick",
                "Lo",
                0.6,
                0,
                "Drums -Snare -Toms --Hi --Lo Kick Bass Gtrs -L -R",
            ),
            // The song's end: near it, out of the stack; past it, the top.
            (
                "Bass",
                "R",
                0.6,
                deep,
                "Drums -Kick -Snare -Toms --Hi --Lo Gtrs -L -R -Bass",
            ),
            (
                "Bass",
                "R",
                0.9,
                deep,
                "Drums -Kick -Snare -Toms --Hi --Lo Gtrs -L -R Bass",
            ),
            (
                "Bass",
                "R",
                3.0,
                deep,
                "Drums -Kick -Snare -Toms --Hi --Lo Gtrs -L -R Bass",
            ),
            (
                "Toms",
                "Bass",
                0.2,
                deep,
                "Drums -Kick -Snare Toms -Hi -Lo Bass Gtrs -L -R",
            ),
            (
                "Gtrs",
                "Drums",
                0.1,
                deep,
                "Gtrs -L -R Drums -Kick -Snare -Toms --Hi --Lo Bass",
            ),
            (
                "Gtrs",
                "Snare",
                0.6,
                deep,
                "Drums -Kick -Snare -Gtrs --L --R -Toms --Hi --Lo Bass",
            ),
            // Out of its own stack, though it's the last one in it.
            (
                "R",
                "L",
                0.6,
                0,
                "Drums -Kick -Snare -Toms --Hi --Lo Bass Gtrs -L R",
            ),
            ("R", "L", 0.6, deep, "same"),
            ("Bass", "Gtrs", 0.1, deep, "same"),
            ("Bass", "Bass", 0.6, deep, "nowhere"),
            ("Drums", "Toms", 0.5, deep, "nowhere"),
            ("Drums", "Kick", 0.1, deep, "nowhere"),
            ("Toms", "Lo", 0.6, 0, "nowhere"),
        ] {
            let mut s = song();
            assert_eq!(
                drop_on(&mut s, what, on, share, out_of),
                then,
                "{what} on {on} {share}"
            );
        }
    }

    #[test]
    fn a_folded_stack_takes_a_track_in_or_after_it() {
        let mut s = song();
        let v = s.view();
        let folded: HashSet<String> = [v.nodes[0].id.clone()].into();
        let r = rows(&v, &folded);
        let moved = at(&v, "R");
        let place = |y: f32| over(&v.nodes, seen(&folded), &r, moved, y, usize::MAX).unwrap();
        assert_eq!(place(50.0).mark, Mark::Into(0));
        let after = place(90.0);
        assert_eq!((after.stack, after.at), (None, 1));
        s.run(&command(&v.nodes, moved, &after), 0).unwrap();
        assert!(told(&s.view()).ends_with("--Lo R Bass Gtrs -L"));
    }

    #[test]
    fn steps_go_through_open_stacks_one_place_at_a_time() {
        let mut s = song();
        let none = HashSet::new();
        let first = told(&s.view());
        let bass = s.view().nodes[at(&s.view(), "Bass")].id.clone();
        let mut went = Vec::new();
        for down in [false, true] {
            while let Ok(line) = step(&s.view(), seen(&none), Some(&bass), down) {
                s.run(&line, 0).unwrap();
                went.push(told(&s.view()));
                assert!(went.len() < 40, "it never gets there");
            }
        }
        assert_eq!(
            went[0],
            "Drums -Kick -Snare -Toms --Hi --Lo -Bass Gtrs -L -R"
        );
        assert_eq!(
            went[1],
            "Drums -Kick -Snare -Toms --Hi --Lo --Bass Gtrs -L -R"
        );
        assert_eq!(
            went[2],
            "Drums -Kick -Snare -Toms --Hi --Bass --Lo Gtrs -L -R"
        );
        assert!(went.contains(&"Bass Drums -Kick -Snare -Toms --Hi --Lo Gtrs -L -R".into()));
        assert!(went.contains(&first), "and back the same way");
        assert!(went.last().unwrap().ends_with("Gtrs -L -R Bass"));
        assert_eq!(
            step(&s.view(), seen(&none), None, true),
            Err("select a track first")
        );
        // A folded stack is stepped over whole.
        let shut: HashSet<String> = s.view().nodes.iter().map(|n| n.id.clone()).collect();
        s.run(
            &step(&s.view(), seen(&shut), Some(&bass), false).unwrap(),
            0,
        )
        .unwrap();
        assert!(told(&s.view()).ends_with("--Lo Bass Gtrs -L -R"));
    }

    #[test]
    fn nothing_goes_too_deep() {
        let mut s = Session::empty().unwrap();
        s.run("track.add folder S0", 0).unwrap();
        let most = bl_model::limits::MAX_DEPTH;
        for k in 1..most {
            let line = format!("track.add folder S{k} --in S{}", k - 1);
            if s.run(&line, 0).is_err() {
                break;
            }
        }
        s.run("track.add audio Loose", 0).unwrap();
        s.run("track.add folder Pair", 0).unwrap();
        s.run("track.add audio In --in Pair", 0).unwrap();
        let v = s.view();
        let none = HashSet::new();
        let r = rows(&v, &none);
        for what in ["Loose", "Pair"] {
            let moved = at(&v, what);
            for k in 0..r.len() * 8 {
                let y = k as f32 * 12.5 + 1.0;
                if let Some(p) = over(&v.nodes, seen(&none), &r, moved, y, usize::MAX) {
                    let mut again = Session::empty().unwrap();
                    std::mem::swap(&mut again, &mut s);
                    again.run(&command(&v.nodes, moved, &p), 0).unwrap();
                    if !p.same {
                        again.run("undo", 0).unwrap();
                    }
                    s = again;
                }
            }
        }
    }
}
