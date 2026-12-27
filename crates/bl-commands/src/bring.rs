//! `bring`: a part of another Alternate or Version into this song (ADR-0015,
//! M6 piece 14). `bl_edit::bring` does it; here it's named and said.

use crate::compare::{read, side, Side};
use crate::lookup::path_of;
use crate::registry::CommandSpec;
use crate::sections::{live, now, section, tick};
use crate::{quote, Args, CommandError, Outcome, Result};
use bl_edit::bring::{bring, Brought, Part};
use bl_model::{NodeSnapshot, ProjectSnapshot};

/// What couldn't come is said, up to so many.
const MOST_SAID: usize = 4;

pub(crate) const SPECS: &[CommandSpec] = &[CommandSpec {
    name: "bring",
    aliases: &["bring.over"],
    usage: "bring <version or alternate> --section <section> [--at <place>] | --track <track or stack> | --from <position> --to <position> [--tracks <track>..<track>|<track>,<track>|all]",
    summary: "Bring a part of another Version or Alternate into this song: a section, a track or stack with everything on it, or a stretch of time. The part plays as it does there. Clips that were here become a take, or stay muted if they're notes; a Version of the song before is kept too. In a window the time selection is used if nothing else is named.",
    positional: (1, 1),
    flags: &[
        ("section", true),
        ("at", true),
        ("track", true),
        ("from", true),
        ("to", true),
        ("tracks", true),
    ],
    run: |ws, a, ctx| {
        let (from, name) = side(ws, a.at(0))?;
        match from {
            Side::Now => {
                return Err(a.wrong("that's the song that's open: bring from a Version or another Alternate"))
            }
            Side::Without(_) => {
                return Err(a.wrong("only a Version or an Alternate has something to bring"))
            }
            Side::Version(_) | Side::Alternate(_) => {}
        }
        let s = ws.project().snapshot();
        let only = |keep: &[&str]| {
            let all = ["section", "at", "track", "from", "to", "tracks"];
            !all.iter().any(|f| a.flag(f).is_some() && !keep.contains(f))
        };
        let one = "say one thing to bring: --section, --track, or --from and --to";
        // What's wrong with the words is said before the other song is read.
        let kind = match (a.flag("section"), a.flag("track")) {
            (Some(x), None) if only(&["section", "at"]) => ("section", x),
            (None, Some(t)) if only(&["track"]) => ("track", t),
            (None, None) if only(&["from", "to", "tracks"]) => ("range", ""),
            _ => return Err(a.wrong(one)),
        };
        if kind.0 == "range" && a.flag("from").is_none() && a.flag("to").is_none() {
            return Err(a.wrong(one));
        }
        let at = match a.flag("at") {
            Some(p) => Some(tick(a, p, &s.tempo)?),
            None => None,
        };
        let theirs = read(ws, &from)?;
        let (part, what) = match kind {
            ("section", x) => {
                let (_, x) = section(a, x, &theirs.sections)
                    .map_err(|_| missing("section", x, &name, theirs.sections.iter().map(|s| &*s.name)))?;
                let id = x.id.clone();
                (Part::Section { id, at }, x.name.clone())
            }
            ("track", t) => {
                let n = crate::lookup::node(&theirs, t)
                    .map_err(|_| missing("track", t, &name, theirs.roots.iter().map(|n| &*n.name)))?;
                (Part::Track(n.id), n.name.clone())
            }
            _ => range(a, &s, &theirs)?,
        };
        let done = bring(ws.project_mut(), &theirs, &part, [&what, &name], ctx.now_ms)?;
        if done.same {
            return Ok(Outcome::said(format!(
                "\"{what}\" is here as it is in \"{name}\" already{}",
                left_out(&done)
            )));
        }
        let after = ws.project().snapshot();
        Ok(Outcome::changed(said(&after, &part, &what, &name, &done)))
    },
}];

fn missing<'a>(
    what: &str,
    named: &str,
    song: &str,
    all: impl Iterator<Item = &'a str>,
) -> CommandError {
    let some: Vec<String> = all.take(12).map(quote).collect();
    let there = match some.is_empty() {
        true => "it has none".into(),
        false => format!("there's {}", some.join(", ")),
    };
    CommandError::Failed(format!(
        "\"{song}\" has no one {what} called \"{named}\" ({there})"
    ))
}

/// The stretch is in this song's time, on the same bars in the other. Tracks
/// can be of either.
fn range(a: &Args, s: &ProjectSnapshot, theirs: &ProjectSnapshot) -> Result<(Part, String)> {
    let here = crate::range::range(a, s);
    let there = crate::range::range(a, theirs);
    let r = match (&here, &there) {
        (Ok(r), _) | (Err(_), Ok(r)) => r,
        (Err(_), Err(_)) => return Err(here.err().unwrap_or_else(|| a.wrong("no such range"))),
    };
    let map = if here.is_ok() {
        &s.tempo
    } else {
        &theirs.tempo
    };
    let (from, to) = (map.grain_at(r.from), map.grain_at(r.to));
    let mut tracks: Vec<_> = r.tracks.iter().copied().collect();
    if let (Ok(_), Ok(t)) = (&here, &there) {
        tracks.extend(t.tracks.iter().filter(|x| !r.tracks.contains(x)));
    }
    tracks.sort();
    let tick = |g: i64| g / bl_model::GRAINS_PER_TICK;
    let place = crate::sections::said(&s.tempo, tick(from), tick(to));
    Ok((Part::Range { from, to, tracks }, place))
}

fn plural(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn left_out(done: &Brought) -> String {
    if done.left_out.is_empty() {
        return String::new();
    }
    let some: Vec<&str> = done.left_out.iter().take(MOST_SAID).map(|s| &**s).collect();
    let more = match done.left_out.len() - some.len() {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    format!("; left out: {}{more}", some.join(", "))
}

fn said(s: &ProjectSnapshot, part: &Part, what: &str, from: &str, done: &Brought) -> String {
    let mut out = format!("brought \"{what}\" over from \"{from}\"");
    if let Part::Section { .. } = part {
        out.push_str(&format!(" to {}", now(s, done.section.as_ref())));
    }
    out.push_str(&format!(" ({})", plural(done.clips, "clip")));
    let made: Vec<&NodeSnapshot> = done.made.iter().filter_map(|id| s.find(*id)).collect();
    match made[..] {
        [] => {}
        [one] => out.push_str(&format!("; \"{}\" is new here", path_of(s, one.id))),
        ref many => out.push_str(&format!("; {} are new here", plural(many.len(), "track"))),
    }
    match done.takes[..] {
        [] => {}
        [one] => out.push_str(&format!(
            "; what was there is a take on \"{}\"",
            path_of(s, one)
        )),
        ref many => out.push_str(&format!(
            "; what was there is a take on {} tracks",
            many.len()
        )),
    }
    if done.muted > 0 {
        let is = if done.muted == 1 { "is" } else { "are" };
        out.push_str(&format!(
            "; {} that were there {is} muted",
            plural(done.muted, "clip")
        ));
    }
    out.push_str(&left_out(done));
    out.push_str(&live(s, &done.thawed));
    out
}
