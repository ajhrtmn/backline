//! Song comping (M6 piece 15): a song put together from the best sections of
//! several Alternates, as an Alternate of its own. `song.comp` begins one,
//! `section.choose` says where a section is from, as often as you like.

use crate::compare::{side, Side};
use crate::registry::CommandSpec;
use crate::sections::{live, section};
use crate::{quote, Args, CommandError, Outcome, Result, Workspace};
use bl_edit::bring::{choose, Choice};
use bl_model::{ProjectSnapshot, SectionId, SectionSource};
use bl_project::alternates::MAIN;
use std::collections::HashMap;

/// What one that isn't named is called.
const NAME: &str = "Comp";

fn at_moment(ws: &dyn Workspace, s: &SectionSource) -> Result<ProjectSnapshot> {
    match ws.bundle() {
        Some(b) => Ok(b.song_at_moment(&s.alternate, &s.moment)?),
        None => Ok(ws.project().past()?.moment(&s.moment)?.song()?),
    }
}

/// The moment a word means, and what it's called: an Alternate as it is, or
/// one of its Versions.
fn source(ws: &dyn Workspace, a: &Args, what: &str) -> Result<(SectionSource, String)> {
    let (it, name) = side(ws, what)?;
    let open = ws.bundle().map(|b| b.open_alternate().id.clone());
    let open = open.unwrap_or_else(|| MAIN.into());
    let version = |alternate: &str, id: &str| match ws.bundle() {
        Some(b) => Ok(b.look_at(alternate, |p| Ok(p.moment_key(id)?))?),
        None => Ok::<_, CommandError>(ws.project().moment_key(id)?),
    };
    let (alternate, moment) = match it {
        Side::Version(id) => (open.clone(), version(&open, &id)?),
        Side::Mark {
            alternate,
            version: id,
        } => {
            let moment = version(&alternate, &id)?;
            (alternate, moment)
        }
        Side::Alternate(id) => {
            let b = ws.bundle();
            let b = b.ok_or_else(|| CommandError::Failed("this song has no folder".into()))?;
            let moment = b.look_at(&id, |p| Ok(p.mark().to_bytes()))?;
            (id, moment)
        }
        Side::Now | Side::Without(_) => {
            return Err(a.wrong(
                "that's the song that's open: choose from another Alternate, or from a Version",
            ))
        }
    };
    Ok((SectionSource { alternate, moment }, name))
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "song.comp",
        aliases: &[],
        usage: "song.comp [name]",
        summary: "Begin a song put together from the best sections of this one and its other Alternates: an Alternate of its own, which starts as this one. section.choose says where each section is from.",
        positional: (0, 1),
        flags: &[],
        run: |ws, a, ctx| {
            if ws.project().sections().is_empty() {
                return Err(CommandError::Failed(
                    "mark the song's sections first: they're what you choose by (section.add Verse 1 9)".into(),
                ));
            }
            let b = ws.bundle_mut().ok_or_else(|| {
                CommandError::Failed("save the song to a folder first: its Alternates are kept in there (File > Save)".into())
            })?;
            let was = b.open_alternate().clone();
            let source = SectionSource {
                alternate: was.id.clone(),
                moment: b.project().mark().to_bytes(),
            };
            let taken = |n: &str| b.alternates().iter().any(|x| x.name.eq_ignore_ascii_case(n));
            let name = match a.get(0) {
                Some(n) => n.to_owned(),
                None if !taken(NAME) => NAME.into(),
                None => (2..)
                    .map(|k| format!("{NAME} {k}"))
                    .find(|n| !taken(n))
                    .unwrap_or_default(),
            };
            b.new_alternate(&name, None, false, ctx.now_ms)?;
            let p = b.project_mut();
            let all: Vec<_> = p
                .sections()
                .into_iter()
                .map(|s| (s.id, Some(source.clone())))
                .collect();
            p.set_section_sources(&all, true)?;
            Ok(Outcome::changed(format!(
                "\"{name}\" is open, all of it from \"{}\" so far: choose its sections (section.choose Chorus={})",
                was.name,
                quote("another Alternate")
            )))
        },
    },
    CommandSpec {
        name: "section.choose",
        aliases: &[],
        usage: "section.choose <section>=<version or alternate> …",
        summary: "Have a section of this song be the one of another Alternate or Version, e.g. section.choose Chorus=\"Radio edit\". Choose again whenever you like: only what you've changed yourself since is kept, as a take. Several at once are one undo step.",
        positional: (1, 1_000),
        flags: &[],
        run: |ws, a, ctx| {
            let sections = ws.project().sections();
            let mut wanted: Vec<(SectionId, String, SectionSource, String)> = Vec::new();
            for word in (0..).map_while(|k| a.get(k)) {
                let (x, from) = word.rsplit_once('=').ok_or_else(|| {
                    a.wrong("say which section and where it's from, e.g. Chorus=\"Radio edit\"")
                })?;
                let (_, x) = section(a, x, &sections)?;
                let (source, name) = source(ws, a, from)?;
                if wanted.iter().any(|w| w.0 == x.id) {
                    return Err(a.wrong(format!("\"{}\" is in there twice", x.name)));
                }
                wanted.push((x.id.clone(), x.name.clone(), source, name));
            }
            // Each song is read once, however many sections are from it.
            let mut songs: HashMap<SectionSource, ProjectSnapshot> = HashMap::new();
            for (_, _, s, _) in &wanted {
                if !songs.contains_key(s) {
                    songs.insert(s.clone(), at_moment(ws, s)?);
                }
            }
            let now = |id: &SectionId| sections.iter().find(|s| s.id == *id)?.source.clone();
            for s in wanted.iter().filter_map(|w| now(&w.0)) {
                if songs.contains_key(&s) {
                    continue;
                }
                // One that can't be read any more: then all that's there
                // counts as yours, and is kept.
                let song = at_moment(ws, &s).ok();
                songs.extend(song.map(|song| (s, song)));
            }
            for (_, name, s, from) in &wanted {
                let there = sections.iter().find(|x| x.name == *name);
                let has = there.is_some_and(|x| bl_edit::bring::same_section(&songs[s].sections, x).is_some());
                if !has {
                    return Err(CommandError::Failed(format!("\"{from}\" has no one section called \"{name}\"")));
                }
            }
            let choices: Vec<Choice> = wanted
                .iter()
                .map(|(id, _, s, _)| Choice {
                    section: id.clone(),
                    from: &songs[s],
                    source: s.clone(),
                    was: now(id).and_then(|s| songs.get(&s)),
                })
                .collect();
            let said: Vec<String> = wanted
                .iter()
                .take(4)
                .map(|(_, x, _, from)| format!("\"{x}\" is from \"{from}\""))
                .collect();
            let more = match wanted.len() - said.len() {
                0 => String::new(),
                n => format!(" and {n} more"),
            };
            let said = format!("{}{more}", said.join(", "));
            let name = &wanted[0].1;
            let done = choose(ws.project_mut(), &choices, name, ctx.now_ms)?;
            if done.same {
                return Ok(Outcome::said(format!("{said} already")));
            }
            let kept = match done.takes.len() + done.muted {
                0 => "",
                _ => "; what you had changed there is kept, as a take or muted",
            };
            let s = ws.project().snapshot();
            Ok(Outcome::changed(format!("{said}{kept}{}", live(&s, &done.thawed))))
        },
    },
];
