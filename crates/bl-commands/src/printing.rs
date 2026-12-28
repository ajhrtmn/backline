//! Bouncing and freezing: what a line asks to have rendered. The app renders
//! it (engine/src/SongPrint.h) while you go on working; here it's only found
//! in the song, and refused with the reason when it can't be.

use crate::edit::clip;
use crate::lookup::{node, path_of};
use crate::range::one_scope;
use crate::registry::CommandSpec;
use crate::{Args, CommandError, Outcome, Result};
use bl_model::{freezes_as, Bounced, NodeSnapshot, PrintJob, Project, ProjectSnapshot};

/// What such a line comes to in this song.
#[derive(Debug, Clone, PartialEq)]
pub enum ToPrint {
    /// Render this; the words say what.
    Job(PrintJob, String),
    /// Run this line instead: nothing has to be rendered.
    Line(String),
    /// There's nothing to do.
    Said(String),
}

/// What a `track.freeze`, `track.bounce`, `clip.bounce` or `range.bounce`
/// line would render. An error says why it can't be.
pub fn to_print(p: &Project, line: &str) -> Result<ToPrint> {
    let words = crate::syntax::words(line)?;
    let not = || CommandError::Failed("that isn't a bounce or a freeze".into());
    let (name, rest) = words.split_first().ok_or_else(not)?;
    let spec = crate::find_command(&name.text).ok_or_else(not)?;
    let a = &Args::parse(spec, rest)?;
    let s = p.snapshot();
    let bounce = |of: Bounced, what: String| {
        p.plan_bounce(&of)?;
        let said = format!("bouncing {what}…");
        Ok(ToPrint::Job(PrintJob::Bounce(of), said))
    };
    match spec.name {
        "track.freeze" => freeze(p, &s, a),
        "track.bounce" => {
            let n = node(&s, a.at(0))?;
            bounce(Bounced::Whole(n.id), format!("\"{}\"", path_of(&s, n.id)))
        }
        "clip.bounce" => {
            let one = |c: &str| Ok(clip(&s, c)?.1.id);
            let ids: Vec<_> = a.at(0).split(',').map(one).collect::<Result<_>>()?;
            let what = match ids.len() {
                1 => "the clip".into(),
                n => format!("{n} clips"),
            };
            bounce(Bounced::Clips(ids), what)
        }
        "range.bounce" => {
            let (id, from, to) = one_scope(a, &s)?;
            let what = format!("a stretch of \"{}\"", path_of(&s, id));
            bounce(Bounced::Range(id, from, to), what)
        }
        _ => Err(not()),
    }
}

fn freeze(p: &Project, s: &ProjectSnapshot, a: &Args) -> Result<ToPrint> {
    let n = node(s, a.at(0))?;
    let path = path_of(s, n.id);
    let whole = freezes_as(s, n.id);
    let fresh = |id: &bl_model::NodeId| {
        let n = s.find(*id);
        n.is_some_and(|n| n.frozen.is_some() && bl_model::freeze::is_fresh(s, n))
    };
    let done = !whole.is_empty() && whole.iter().all(fresh);
    if !crate::mixer::switch(a, 1, done)? {
        let line = format!("track.unfreeze {}", crate::quote(&n.id.to_string()));
        return match frozen_in(n).is_empty() {
            true => Err(a.wrong(format!("\"{path}\" isn't frozen"))),
            false => Ok(ToPrint::Line(line)),
        };
    }
    if whole.is_empty() {
        return Err(CommandError::Failed(format!(
            "there's nothing in \"{path}\" to freeze: only tracks and stacks of tracks freeze"
        )));
    }
    if done {
        return Ok(ToPrint::Said(format!("\"{path}\" is frozen already")));
    }
    for id in whole {
        p.plan_freeze(id)?;
    }
    Ok(ToPrint::Job(
        PrintJob::Freeze(n.id),
        format!("freezing \"{path}\"…"),
    ))
}

/// It, if it's frozen, and whatever is frozen inside it.
pub(crate) fn frozen_in(n: &NodeSnapshot) -> Vec<bl_model::NodeId> {
    // Depth is capped by the model, so this recursion is bounded.
    let inside = n.children.iter().flat_map(frozen_in);
    let own = n.frozen.is_some().then_some(n.id);
    own.into_iter().chain(inside).collect()
}

fn no_app(_: &mut dyn crate::Workspace, _: &Args, _: &crate::Context) -> Result<Outcome> {
    let why = "bouncing and freezing render in the Backline app; track.unfreeze works anywhere";
    Err(CommandError::Failed(why.into()))
}

/// Window commands: the window has the song's app do them.
pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "track.bounce",
        aliases: &["bounce"],
        usage: "track.bounce <track or stack>",
        summary: "Bounce in place: turn a track or stack into one audio track of what its clips, instrument and inserts make. The new track takes over the fader, pan, sends and their automation, so the song sounds the same; the old one is switched off and hidden, never deleted, and the song as it was is kept as a Version. You can go on working while it's made.",
        positional: (1, 1),
        flags: &[],
        run: no_app,
    },
    CommandSpec {
        name: "clip.bounce",
        aliases: &[],
        usage: "clip.bounce <clip>[,<clip>…]",
        summary: "Bounce clips of one track in place: a new track has them as audio, through the track's inserts, and the clips themselves are muted.",
        positional: (1, 1),
        flags: &[],
        run: no_app,
    },
    CommandSpec {
        name: "range.bounce",
        aliases: &[],
        usage: "range.bounce --from <position> --to <position> --tracks <track or stack>",
        summary: "Bounce a stretch of one track or stack in place. In a window the time selection is used.",
        positional: (0, 0),
        flags: &[("from", true), ("to", true), ("tracks", true)],
        run: no_app,
    },
    CommandSpec {
        name: "track.freeze",
        aliases: &["freeze"],
        usage: "track.freeze <track or stack> [on|off]",
        summary: "Freeze a track or stack: render it through its plugins (before the fader) so it costs almost no CPU; fader, pan and sends stay live. A stack that sends sound elsewhere from inside is frozen track by track. Editing it plays it live until you freeze again. Off (or track.unfreeze) plays it live.",
        positional: (1, 2),
        flags: &[],
        run: no_app,
    },
    CommandSpec {
        name: "bounce.stop",
        aliases: &["freeze.stop"],
        usage: "bounce.stop",
        summary: "Give up the bounce or freeze being made, and those waiting. The song stays as it is.",
        positional: (0, 0),
        flags: &[],
        run: no_app,
    },
    CommandSpec {
        name: "tracks.hidden",
        aliases: &[],
        usage: "tracks.hidden [on|off]",
        summary: "Show the hidden tracks in this window too, or not (track.hide hides one). With no on/off it flips.",
        positional: (0, 1),
        flags: &[],
        run: |_, _, _| {
            Err(CommandError::Failed(
                "hidden tracks show in a Backline window; track.hide <track> off brings one back".into(),
            ))
        },
    },
];
