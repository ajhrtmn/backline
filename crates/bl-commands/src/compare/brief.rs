//! What changed in a few words: a Version's own summary. "moved Chorus 2,
//! +3 takes on Vox Lead, EQ on Bass".

use super::words::{count, section_name, Songs, Whole};
use crate::automation::plugin_name;
use bl_model::compare::{steady, Both, Change, Comparison, Owner, Setting, What};
use bl_model::{ProjectSnapshot, Section};

/// Phrases in a summary; the rest is a number.
const MOST: usize = 4;

/// The song by itself: what a first Version has to say.
pub fn contents(s: &ProjectSnapshot) -> String {
    let all = s.walk();
    let tracks = all.iter().filter(|(_, n)| !n.kind.is_scope()).count();
    let clips = all.iter().map(|(_, n)| n.clips.len()).sum();
    match (tracks, clips) {
        (0, _) => "an empty song".into(),
        (t, 0) => count(t, "track"),
        (t, c) => format!("{}, {}", count(t, "track"), count(c, "clip")),
    }
}

pub fn summary(a: &ProjectSnapshot, b: &ProjectSnapshot, found: &Comparison) -> String {
    let songs = Songs::new(a, b);
    let all = &found.changes[..];
    let mut out = sections(all);
    let arranged = !out.is_empty();
    out.extend(tracks(&songs, all));
    // A section that goes elsewhere takes all that's in it along: that's
    // said already.
    out.extend(per_track(&songs, all, "take", |w| match w {
        What::Take(x) if x.added() => Some("+"),
        What::Take(_) if !arranged => Some(""),
        _ => None,
    }));

    if !arranged {
        out.extend(per_track(&songs, all, "clip", |w| match w {
            What::Clip(x) if x.both.added() => Some("+"),
            What::Clip(x) if x.both.removed() => Some("-"),
            What::Clip(_) => Some(""),
            _ => None,
        }));
    }
    out.extend(plugins(&songs, all));
    out.extend(on_tracks(&songs, all, "automation", |w| {
        !arranged && matches!(w, What::Lane(_))
    }));
    out.extend(on_tracks(&songs, all, "mix", |w| {
        use Setting::*;
        matches!(
            w,
            What::Send(_)
                | What::Setting(
                    Fader(_) | Pan(_) | Mute(_) | Solo(_) | Mono(_) | Active(_) | Output(_)
                )
        )
    }));
    let any = |f: fn(&What) -> bool| all.iter().any(|c| f(&c.what));
    for (is, word) in [
        (any(|w| matches!(w, What::Tempo(_))), "tempo"),
        (any(|w| matches!(w, What::Meter(_))), "meter"),
        (any(|w| matches!(w, What::Setting(Setting::Key(_)))), "key"),
        (
            any(|w| matches!(w, What::Setting(Setting::Name(_) | Setting::Title(_)))),
            "names",
        ),
        (any(|w| matches!(w, What::Order(_))), "track order"),
        (any(|w| matches!(w, What::Freeze(_))), "freezing"),
    ] {
        if is {
            out.push(word.into());
        }
    }
    if out.is_empty() {
        return (if all.is_empty() {
            "nothing changed"
        } else {
            "settings"
        })
        .into();
    }
    let more = out.len().saturating_sub(MOST);
    out.truncate(MOST);
    match more {
        0 => out.join(", "),
        n => format!("{} and {n} more", out.join(", ")),
    }
}

/// "moved Chorus 2", or "moved 5 sections".
fn named(word: &str, names: &[String], what: &str) -> Option<String> {
    match names {
        [] => None,
        [a] => Some(format!("{word} {a}")),
        [a, b] => Some(format!("{word} {a} and {b}")),
        all => Some(format!("{word} {}", count(all.len(), what))),
    }
}

fn sections(all: &[Change]) -> Vec<String> {
    let mine: Vec<&Both<Option<Section>>> = all
        .iter()
        .filter_map(|c| match &c.what {
            What::Section(x) => Some(x),
            _ => None,
        })
        .collect();
    let names = |f: &dyn Fn(&Both<Option<Section>>) -> bool| -> Vec<String> {
        let of = mine.iter().filter(|x| f(x));
        of.filter_map(|x| x.any()).map(section_name).collect()
    };
    let (added, removed) = (names(&|x| x.added()), names(&|x| x.removed()));
    // One that goes elsewhere pushes the others along: those didn't move.
    let mut both: Vec<(&Section, &Section)> = mine
        .iter()
        .filter_map(|x| Some((x.a.as_ref()?, x.b.as_ref()?)))
        .collect();
    both.sort_by_key(|x| x.0.from);
    let mut places: Vec<_> = both
        .iter()
        .enumerate()
        .map(|(i, x)| (i, x.1.from, 0, x.1))
        .collect();
    places.sort_by_key(|x| x.1);
    let pairs: Vec<_> = places
        .iter()
        .enumerate()
        .map(|(j, (i, ..))| (*i, j, std::cmp::Reverse(places[j].3.length())))
        .collect();
    let stay = steady(&pairs);
    let gone = places.iter().zip(stay).filter(|x| !x.1);
    let mut moved: Vec<String> = gone.map(|x| section_name(x.0 .3)).collect();
    let mut changed = Vec::new();
    if moved.is_empty() && added.is_empty() && removed.is_empty() {
        for (a, b) in both
            .iter()
            .filter(|(a, b)| (a.from, a.to) != (b.from, b.to))
        {
            let whole = a.length() == b.length();
            (if whole { &mut moved } else { &mut changed }).push(section_name(b));
        }
    }
    [
        named("moved", &moved, "section"),
        named("added", &added, "section"),
        named("removed", &removed, "section"),
        named("resized", &changed, "section"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn tracks(songs: &Songs, all: &[Change]) -> Vec<String> {
    let whole = Whole::of(all);
    let of = |added: bool| -> Vec<String> {
        let nodes = all.iter().filter_map(|c| match &c.what {
            What::Node(x) if x.added() == added => x.any(),
            _ => None,
        });
        let tops = nodes.filter(|p| !whole.within.contains(&p.node.id));
        tops.map(|p| songs.name(p.node.id)).collect()
    };
    [
        named("added", &of(true), "track"),
        named("removed", &of(false), "track"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// "+3 takes on Vox Lead", "5 clips on Bass", "clips on 4 tracks".
fn per_track(
    songs: &Songs,
    all: &[Change],
    noun: &str,
    sign: impl Fn(&What) -> Option<&'static str>,
) -> Vec<String> {
    let mut on: Vec<(Owner, usize, Option<&'static str>)> = Vec::new();
    for c in all {
        let Some(s) = sign(&c.what) else { continue };
        match on.last_mut().filter(|x| x.0 == c.on) {
            Some(x) => {
                x.1 += 1;
                x.2 = x.2.filter(|t| *t == s);
            }
            None => on.push((c.on, 1, Some(s))),
        }
    }
    if on.len() > 2 {
        return vec![format!("{noun}s on {} tracks", on.len())];
    }
    let say = |(on, n, s): &(Owner, usize, Option<&str>)| {
        let sign = s.unwrap_or("");
        format!("{sign}{} on {}", count(*n, noun), songs.owner(*on))
    };
    on.iter().map(say).collect()
}

fn owners(all: &[Change], is: impl Fn(&What) -> bool) -> Vec<Owner> {
    let mut on: Vec<Owner> = all.iter().filter(|c| is(&c.what)).map(|c| c.on).collect();
    on.dedup();
    on
}

fn on_tracks(
    songs: &Songs,
    all: &[Change],
    what: &str,
    is: impl Fn(&What) -> bool,
) -> Option<String> {
    match &owners(all, is)[..] {
        [] => None,
        [one] => Some(format!("{what} on {}", songs.owner(*one))),
        some => Some(format!("{what} on {} tracks", some.len())),
    }
}

fn plugins(songs: &Songs, all: &[Change]) -> Vec<String> {
    let mine: Vec<(Owner, &str)> = all
        .iter()
        .filter_map(|c| match &c.what {
            What::Plugin(p) => Some((c.on, &*p.both.any()?.1.kind)),
            _ => None,
        })
        .collect();
    match &mine[..] {
        [] => Vec::new(),
        some if some.len() <= 2 => some
            .iter()
            .map(|(on, kind)| format!("{} on {}", plugin_name(kind), songs.owner(*on)))
            .collect(),
        _ => on_tracks(songs, all, "plugins", |w| matches!(w, What::Plugin(_)))
            .into_iter()
            .collect(),
    }
}
