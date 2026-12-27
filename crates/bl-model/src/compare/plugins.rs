//! What's different about a strip's plugins.

use super::{matched, order, Both, Comparison, Owner, PluginChange, PluginPart, Rack, What};
use crate::Insert;
use std::collections::HashMap;

type Slotted<'a> = Both<Option<(usize, &'a Insert)>>;

/// The plugins of two racks that are one and the same: by lasting id, then,
/// for those from before plugins had one or put in anew by a preset, the
/// next of the same kind.
fn pairs<'a>(a: &'a [Insert], b: &'a [Insert]) -> Vec<Slotted<'a>> {
    let mut out = Vec::new();
    let (mut old, mut new) = (Vec::new(), Vec::new());
    for p in matched(a, b, |i| i.uid.clone()).pairs {
        match (p.a, p.b) {
            (Some(x), Some(y)) if x.1.kind == y.1.kind => out.push(p),
            (x, y) => {
                old.extend(x);
                new.extend(y);
            }
        }
    }
    old.sort_by_key(|x| x.0);
    new.sort_by_key(|x| x.0);
    let mut left: HashMap<&str, std::collections::VecDeque<(usize, &Insert)>> = HashMap::new();
    for x in old {
        left.entry(&x.1.kind).or_default().push_back(x);
    }
    for y in new {
        let x = left.get_mut(&*y.1.kind).and_then(|l| l.pop_front());
        out.push(Both::new(x, Some(y)));
    }
    let gone = left.into_values().flatten();
    out.extend(gone.map(|x| Both::new(Some(x), None)));
    // By slot; one that's gone where it was.
    out.sort_by_key(|p| match (p.a, p.b) {
        (_, Some((j, _))) => (j, 1),
        (Some((i, _)), None) => (i, 0),
        _ => (0, 0),
    });
    out
}

fn parts(a: &Insert, b: &Insert) -> Vec<PluginPart> {
    let Insert {
        kind: _, // the same, or they'd not be a pair
        bypass,
        gain_match,
        delta,
        mix,
        params,
        state,
        uid: _, // which one it is; nothing about it
        sidechain,
        modulators,
    } = a;
    let mut out = Vec::new();
    let mut add = |differs: bool, part| {
        if differs {
            out.push(part);
        }
    };
    add(*bypass != b.bypass, PluginPart::Bypass);
    add(*mix != b.mix, PluginPart::Mix);
    add(*gain_match != b.gain_match, PluginPart::GainMatch);
    add(*delta != b.delta, PluginPart::Delta);
    for (id, v) in params {
        add(b.param(id) != Some(*v), PluginPart::Param(id.clone()));
    }
    for (id, _) in &b.params {
        add(a.param(id).is_none(), PluginPart::Param(id.clone()));
    }
    add(*state != b.state, PluginPart::State);
    add(*sidechain != b.sidechain, PluginPart::Sidechain);
    add(*modulators != b.modulators, PluginPart::Modulators);
    out
}

pub(super) fn rack(on: Owner, rack: Rack, a: &[Insert], b: &[Insert], out: &mut Comparison) {
    if a == b {
        return;
    }
    let all = pairs(a, b);
    // Named by what reads the same from either song.
    let place = |p: &Slotted| {
        let ((i, x), (j, y)) = (p.a?, p.b?);
        let (one, other) = (x.uid.clone(), y.uid.clone());
        let name = (one.clone().min(other.clone()), one.max(other));
        Some((i, j, (name, x.kind.clone())))
    };
    let places: Vec<_> = all.iter().filter_map(place).collect();
    let mut stay = order::steady(&places).into_iter();
    for p in all {
        let mut how = Vec::new();
        if let (Some((_, x)), Some((_, y))) = (p.a, p.b) {
            if !stay.next().unwrap_or(true) {
                how.push(PluginPart::Slot);
            }
            how.extend(parts(x, y));
            if how.is_empty() && x == y {
                continue;
            }
        }
        let own = |x: Option<(usize, &Insert)>| x.map(|(i, x)| (i, x.clone()));
        let nothing = how.is_empty() && p.a.is_some() && p.b.is_some();
        let change = What::Plugin(Box::new(PluginChange {
            rack,
            both: Both::new(own(p.a), own(p.b)),
            how,
        }));
        if nothing {
            out.hush(on, change);
        } else {
            out.add(on, change);
        }
    }
}
