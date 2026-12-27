//! Takes and comping as commands: listing a track's takes, putting a part
//! of one on the playlist, naming and colouring them, and changing
//! playlists (ADR-0013). Hearing one alone is the window's, not the song's
//! (`take.listen` in window.rs).

use crate::edit::{clip_colour, colour_name};
use crate::lookup::{node, path_of};
use crate::registry::CommandSpec;
use crate::time::{format_position, song_place};
use crate::{Args, CommandError, Outcome, Result};
use bl_edit::{Division, Grid};
use bl_model::{NodeSnapshot, ProjectSnapshot, Take};

const RANGE: &[(&str, bool)] = &[("from", true), ("to", true)];

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "takes",
        aliases: &["take.list"],
        usage: "takes <track>",
        summary: "List a track's takes, oldest first: what was recorded there or set aside, and which play.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            if n.takes.is_empty() {
                return Ok(Outcome::said(format!("\"{}\" has no takes", path_of(&s, n.id))));
            }
            let line = |(i, t): (usize, &Take)| {
                let plays = n.clips.iter().any(|c| c.from_take.as_ref() == Some(&t.id));
                let aside = if t.aside { "  (a playlist)" } else { "" };
                format!("#{}  {}{aside}{}", i + 1, t.name, if plays { "  (on the track)" } else { "" })
            };
            let all: Vec<String> = n.takes.iter().enumerate().map(line).collect();
            Ok(Outcome::said(all.join("\n")))
        },
    },
    CommandSpec {
        name: "comp.promote",
        aliases: &["take.promote", "promote"],
        usage: "comp.promote <track> <take> [--from <position> --to <position>]",
        summary: "Put a take, or a stretch of it, on its track: it plays there instead, with short crossfades at its ends. In a window the time selection is used. The take itself never changes.",
        positional: (2, 2),
        flags: RANGE,
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (n, t) = on(&s, a)?;
            let range = range(a, &s)?;
            let new = ws.project_mut().promote(n.id, &t.id, range)?;
            let place = match range {
                Some((from, to)) => format!(
                    " from {} to {}",
                    format_position(from, s.sample_rate),
                    format_position(to, s.sample_rate)
                ),
                None => String::new(),
            };
            Ok(if new.is_empty() {
                Outcome::said(format!("\"{}\" plays there already", t.name))
            } else {
                Outcome::changed(format!("\"{}\" plays on \"{}\"{place}", t.name, path_of(&s, n.id)))
            })
        },
    },
    CommandSpec {
        name: "comp.swap",
        aliases: &["playlist.swap"],
        usage: "comp.swap <track> <take>",
        summary: "Play a take, or a playlist you set aside, in place of what's on the track. What was there is kept among the takes.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (n, t) = on(&s, a)?;
            let got = ws.project_mut().swap_playlist(n.id, Some(&t.id))?;
            let kept = kept(ws.project(), n, got.aside.as_ref());
            Ok(Outcome::changed(format!("\"{}\" plays on \"{}\"{kept}", t.name, path_of(&s, n.id))))
        },
    },
    CommandSpec {
        name: "comp.new",
        aliases: &["playlist.new"],
        usage: "comp.new <track>",
        summary: "Start again on an empty playlist. What was on the track is kept among the takes.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let path = path_of(&s, n.id);
            if n.clips.is_empty() {
                return Err(a.wrong(format!("\"{path}\" is empty already")));
            }
            let got = ws.project_mut().swap_playlist(n.id, None)?;
            let kept = kept(ws.project(), n, got.aside.as_ref());
            Ok(Outcome::changed(format!("an empty playlist on \"{path}\"{kept}")))
        },
    },
    CommandSpec {
        name: "comp.keep",
        aliases: &["playlist.keep"],
        usage: "comp.keep <track> [name]",
        summary: "Keep a copy of what's on the track among its takes, and go on with it.",
        positional: (1, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let id = ws.project_mut().keep_playlist(n.id, a.get(1))?;
            let kept = kept(ws.project(), n, Some(&id));
            Ok(Outcome::changed(format!("\"{}\" goes on{kept}", path_of(&s, n.id))))
        },
    },
    CommandSpec {
        name: "take.rename",
        aliases: &["take.name"],
        usage: "take.rename <track> <take> <name>",
        summary: "Rename a take.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (n, t) = on(&s, a)?;
            ws.project_mut().name_take(n.id, &t.id, a.at(2))?;
            Ok(Outcome::changed(format!("\"{}\" is now \"{}\"", t.name, bl_model::limits::name(a.at(2)))))
        },
    },
    CommandSpec {
        name: "take.colour",
        aliases: &["take.color"],
        usage: "take.colour <track> <take> <auto|amber|blue|yellow|green|violet|red|1-6>",
        summary: "Colour a take. What you put on the track from it takes the colour along; auto follows the track's.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let (n, t) = on(&s, a)?;
            let colour = clip_colour(a, a.at(2))?;
            ws.project_mut().colour_take(n.id, &t.id, colour)?;
            Ok(Outcome::changed(format!("\"{}\": {}", t.name, colour_name(colour))))
        },
    },
];

/// The track and the take a command names first.
fn on<'a>(s: &'a ProjectSnapshot, a: &Args) -> Result<(&'a NodeSnapshot, &'a Take)> {
    let n = node(s, a.at(0))?;
    Ok((n, take(s, n, a.at(1))?))
}

/// A take by its id, its place in the list (`#3`), or its name.
pub(crate) fn take<'a>(s: &ProjectSnapshot, n: &'a NodeSnapshot, what: &str) -> Result<&'a Take> {
    find_take(&path_of(s, n.id), &n.takes, what)
}

/// The same among the takes of the track at `path`.
pub fn find_take<'a>(path: &str, takes: &'a [Take], what: &str) -> Result<&'a Take> {
    let what = what.trim();
    if let Some(t) = takes.iter().find(|t| t.id.0 == what) {
        return Ok(t);
    }
    let place = what.strip_prefix('#').and_then(|k| k.parse::<usize>().ok());
    if let Some(t) = place.and_then(|k| takes.get(k.checked_sub(1)?)) {
        return Ok(t);
    }
    let exact = |t: &&Take| t.name == what;
    let loose = |t: &&Take| t.name.eq_ignore_ascii_case(what);
    let mut found: Vec<&Take> = takes.iter().filter(exact).collect();
    if found.is_empty() {
        found = takes.iter().filter(loose).collect();
    }
    match found[..] {
        [t] => Ok(t),
        [] => Err(CommandError::Failed(format!(
            "\"{path}\" has no take \"{what}\" (see them with: takes {})",
            crate::quote(path)
        ))),
        _ => Err(CommandError::Failed(format!(
            "{} takes on \"{path}\" are called \"{what}\"; say which by its number, like #2",
            found.len()
        ))),
    }
}

/// `--from` and `--to`, both or neither.
fn range(a: &Args, s: &ProjectSnapshot) -> Result<Option<(i64, i64)>> {
    let grid = Grid::new(Division::Quarter, s.tempo.clone());
    let place = |flag: &str| {
        let text = a.flag(flag);
        text.map(|text| {
            song_place(text, &grid).ok_or_else(|| {
                a.wrong(format!(
                    "--{flag} should look like 2.5s, 1:02.5, 5.1 (bar and beat) or a sample count, not \"{text}\""
                ))
            })
        })
        .transpose()
    };
    match (place("from")?, place("to")?) {
        (None, None) => Ok(None),
        (Some(from), Some(to)) if to > from => Ok(Some((from, to))),
        (Some(_), Some(_)) => Err(a.wrong("--to has to be after --from")),
        _ => Err(a.wrong("give both --from and --to, or neither for all of the take")),
    }
}

/// ", and what was there is …" when a playlist was set aside.
fn kept(p: &bl_model::Project, n: &NodeSnapshot, aside: Option<&bl_model::TakeId>) -> String {
    let s = p.snapshot();
    let t = s
        .find(n.id)
        .and_then(|n| n.takes.iter().find(|t| Some(&t.id) == aside));
    t.map_or_else(String::new, |t| {
        format!("; what was there is kept as \"{}\"", t.name)
    })
}

#[cfg(test)]
mod tests {
    use crate::{run, Context};
    use bl_model::{Clip, NewTake, NodeKind, Project, Recordings, TakePart};

    fn song() -> Project {
        let mut p = Project::new(Some(1)).unwrap();
        let t = p.add_node(None, NodeKind::AudioTrack, "Vox").unwrap();
        let take = |i: i64| NewTake {
            name: if i < 2 {
                "Take 1".into()
            } else {
                format!("Take {i}")
            },
            pass: 0,
            parts: vec![TakePart {
                clip: Clip {
                    asset: format!("t{i}"),
                    length: 480_000,
                    ..Default::default()
                },
                lead: 0,
            }],
        };
        let new = Recordings {
            takes: (0..4).map(take).collect(),
            play: 3,
            ..Default::default()
        };
        p.add_recordings(t, &new).unwrap();
        p
    }

    fn say(p: &mut Project, line: &str) -> String {
        match run(p, line, &Context { now_ms: 0 }) {
            Ok(o) => o.message,
            Err(e) => format!("refused: {e}"),
        }
    }

    #[test]
    fn a_comp_is_made_with_commands_and_says_what_it_did() {
        let mut p = song();
        assert_eq!(
            say(&mut p, "takes Vox"),
            "#1  Take 1\n#2  Take 1\n#3  Take 2\n#4  Take 3  (on the track)"
        );
        let said = say(&mut p, "comp.promote Vox \"Take 2\" --from 1.1 --to 2.1");
        assert!(
            said.starts_with("\"Take 2\" plays on \"Vox\" from "),
            "{said}"
        );
        assert_eq!(p.snapshot().roots[0].clips.len(), 2);
        let said = say(&mut p, "comp.promote Vox #3 --from 1.1 --to 2.1");
        assert_eq!(said, "\"Take 2\" plays there already");
        let said = say(&mut p, "comp.swap Vox #1");
        assert_eq!(
            said,
            "\"Take 1\" plays on \"Vox\"; what was there is kept as \"Comp 1\""
        );
        assert_eq!(
            say(&mut p, "take.rename Vox \"comp 1\" Best"),
            "\"Comp 1\" is now \"Best\""
        );
        assert_eq!(say(&mut p, "take.colour Vox Best green"), "\"Best\": green");
        assert_eq!(
            say(&mut p, "comp.swap Vox Best"),
            "\"Best\" plays on \"Vox\""
        );
        assert_eq!(
            say(&mut p, "comp.keep Vox Safe"),
            "\"Vox\" goes on; what was there is kept as \"Safe\""
        );
        assert!(say(&mut p, "takes Vox").ends_with("#5  Safe  (a playlist)"));
        assert_eq!(
            say(&mut p, "comp.new Vox"),
            "an empty playlist on \"Vox\"; what was there is kept as \"Best\""
        );
    }

    #[test]
    fn what_cant_be_done_is_refused_with_a_way_on() {
        let mut p = song();
        let was = p.snapshot();
        for (line, why) in [
            (
                "comp.promote Vox \"Take 1\"",
                "say which by its number, like #2",
            ),
            ("comp.promote Vox #9", "has no take \"#9\""),
            ("comp.promote Vox #0", "has no take"),
            ("comp.promote Vox #1 --from 2.1", "both --from and --to"),
            ("comp.promote Vox #1 --from 3.1 --to 2.1", "after --from"),
            (
                "comp.promote Vox #1 --from 90s --to 91s",
                "has no sound there",
            ),
            ("comp.promote Vox #1 --from x --to 2.1", "should look like"),
            ("comp.swap Vox", "usage"),
            ("comp.new Nope", "no track"),
            ("take.colour Vox #1 pink", "say auto"),
            ("take.rename Vox #1 \"\"", "needs a name"),
        ] {
            let said = say(&mut p, line);
            assert!(
                said.starts_with("refused") && said.contains(why),
                "{line}: {said}"
            );
        }
        assert_eq!(p.snapshot(), was);
    }
}
