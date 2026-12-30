//! Patches and song templates (plan §2l, M5): save a track, a stack or a
//! whole song's setup, and use it again. Saved strips are in `strips.rs`.
//!
//! Saving never changes the song, so it isn't logged. Using one is a
//! command like any other; replaying its log needs the same library, and
//! says so when it's missing one.

use crate::lookup::{node, path_of};
use crate::registry::CommandSpec;
use crate::{run, Args, CommandError, Context, Outcome, Result, Workspace};
use bl_model::Project;
use bl_templates::{apply, capture, Entry, Kind, SaveError, Template, TemplateStore};

/// Longest name for a saved strip, patch or template.
pub const MAX_NAME: usize = 80;

/// A song template that comes with Backline, as the commands that make it.
struct Stock {
    name: &'static str,
    summary: &'static str,
    script: &'static [&'static str],
}

const STOCK: &[Stock] = &[
    Stock {
        name: "Songwriter",
        summary: "A voice, a guitar and an electric piano, with a plate and a delay",
        script: &[
            "track.add audio Vocal",
            "strip.apply Vocal vocal",
            "track.add audio Guitar",
            "track.input Guitar 2",
            "track.add instrument Keys",
            "instrument.set Keys keys",
            "sends.add space --from Vocal --level -14",
        ],
    },
    Stock {
        name: "Band",
        summary: "Drums in a stack, bass, two guitars, keys and vocals, with a room and a plate",
        script: &[
            "track.add stack Drums",
            "strip.apply Drums \"drum bus\"",
            "track.add audio Kick --in Drums",
            "track.add audio Snare --in Drums",
            "track.add audio Overheads --in Drums",
            "track.add audio Room --in Drums",
            "track.add audio Bass",
            "track.add stack Guitars",
            "track.add audio \"Guitar L\" --in Guitars",
            "track.add audio \"Guitar R\" --in Guitars",
            "pan.set \"Guitar L\" L70",
            "pan.set \"Guitar R\" R70",
            "track.add instrument Keys",
            "instrument.set Keys keys",
            "track.add stack Vocals",
            "track.add audio Lead --in Vocals",
            "track.add audio Backing --in Vocals",
            "strip.apply Lead vocal",
            "strip.apply Backing vocal",
            "sends.add room --from Snare --level -16",
            "sends.add plate --from Lead,Backing --level -14",
        ],
    },
    Stock {
        name: "Beat",
        summary: "Drum kit, bass and lead synths and a vocal at 90 BPM",
        script: &[
            "song.tempo 90",
            "track.add instrument Drums",
            "instrument.set Drums drums",
            "track.add instrument Bass",
            "track.add instrument Lead",
            "track.add audio Vocal",
            "strip.apply Vocal vocal",
            "sends.add delay --from Lead,Vocal --level -16",
        ],
    },
    Stock {
        name: "Voices",
        summary: "Two voices for speech, aimed at -16 LUFS",
        script: &[
            "track.add audio \"Voice 1\"",
            "track.add audio \"Voice 2\"",
            "track.input \"Voice 2\" 2",
            "strip.apply \"Voice 1\" vocal",
            "strip.apply \"Voice 2\" vocal",
            "track.add audio Music",
            "master.target -16",
        ],
    },
];

fn stock(name: &str) -> Option<&'static Stock> {
    STOCK
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(name.trim()))
}

/// Make a stock template the way anyone would: run its commands, save it.
fn make_stock(s: &Stock) -> Result<Template> {
    let mut p = Project::new(None)?;
    crate::start_song(&mut p)?;
    for line in s.script {
        run(&mut p, line, &Context { now_ms: 0 })?;
    }
    let mut t = capture::song(s.name, &p);
    t.summary = s.summary.into();
    Ok(t)
}

/// Every song template: yours by name, then Backline's own (`true`).
pub fn song_templates(
    store: Option<&dyn TemplateStore>,
) -> std::result::Result<Vec<(Entry, bool)>, String> {
    let mut all: Vec<(Entry, bool)> = match store {
        Some(s) => s
            .list(Kind::Song)?
            .into_iter()
            .map(|e| (e, false))
            .collect(),
        None => Vec::new(),
    };
    all.extend(STOCK.iter().map(|s| {
        let e = Entry {
            name: s.name.into(),
            summary: s.summary.into(),
            ..Default::default()
        };
        (e, true)
    }));
    Ok(all)
}

/// Whether running `line` keeps plugins' settings, in a file or with the
/// Alternate that's left: the app reads them from its installed plugins
/// first.
pub fn needs_plugins(line: &str) -> bool {
    crate::alternates::leaves_song(line)
        || crate::tokenize(line)
            .ok()
            .and_then(|w| crate::find_command(w.first()?))
            .is_some_and(|c| {
                matches!(
                    c.name,
                    "strip.save"
                        | "patch.save"
                        | "template.save"
                        | "version.save"
                        | "track.duplicate"
                        | "insert.copy"
                )
            })
}

/// A command that keeps, lists or removes strips, patches and templates:
/// the song stays as it is.
pub fn is_store_command(line: &str) -> bool {
    crate::tokenize(line)
        .ok()
        .and_then(|w| crate::find_command(w.first()?))
        .is_some_and(|c| {
            SPECS.iter().any(|s| s.name == c.name)
                && !matches!(c.name, "patch.apply" | "patch.add" | "template.add")
        })
}

pub(crate) fn store(ws: &mut dyn Workspace) -> Result<&mut dyn TemplateStore> {
    ws.templates().ok_or_else(|| {
        CommandError::Failed("there's nowhere to keep strips, patches and templates here".into())
    })
}

/// A name to save under.
pub(crate) fn name_asked(a: &Args, name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(a.wrong("give it a name"));
    }
    if name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(a.wrong(format!(
            "a name is one line of at most {MAX_NAME} characters"
        )));
    }
    Ok(name.to_owned())
}

/// One of yours by name, or a sentence that says what there is.
pub(crate) fn load(ws: &mut dyn Workspace, kind: Kind, name: &str) -> Result<Template> {
    let s = store(ws)?;
    if let Some(t) = s.load(kind, name).map_err(CommandError::Failed)? {
        return Ok(t);
    }
    let word = kind.word();
    let have: Vec<String> = s
        .list(kind)
        .unwrap_or_default()
        .into_iter()
        .take(12)
        .map(|e| e.name)
        .collect();
    Err(CommandError::Failed(if have.is_empty() {
        format!("there's no {word} \"{name}\"; you haven't saved any yet")
    } else {
        format!(
            "there's no {word} \"{name}\"; there are {}",
            have.join(", ")
        )
    }))
}

/// Save one, with its installed plugins' settings. Says what happened.
pub(crate) fn save(ws: &mut dyn Workspace, mut t: Template, replace: bool) -> Result<Outcome> {
    let root = ws.bundle().map(|b| b.root().to_path_buf());
    let s = store(ws)?;
    let mut lost = Vec::new();
    for p in t.plugins_mut() {
        let Some(h) = &p.state else { continue };
        let kept = root
            .as_ref()
            .and_then(|r| bl_assets::states::read_state(r, h).ok())
            .is_some_and(|bytes| s.keep_state(&bytes).is_ok());
        if !kept {
            p.state = None;
            lost.push(plain(&p.plugin));
        }
    }
    let word = t.kind.word();
    match s.save(&t, replace) {
        Ok(false) => Ok(Outcome::said(format!(
            "saved {word} \"{}\"{}",
            t.name,
            without(&lost)
        ))),
        Ok(true) => Ok(Outcome::said(format!(
            "saved {word} \"{}\" over the old one, which is kept in Old Copies{}",
            t.name,
            without(&lost)
        ))),
        Err(SaveError::Exists) => Err(CommandError::Failed(format!(
            "there's a {word} \"{}\" already: save over it with --replace, or choose another name",
            t.name
        ))),
        Err(SaveError::Failed(e)) => Err(CommandError::Failed(e)),
    }
}

/// Bring a template's installed plugins' settings into the song's folder,
/// before it's used. Says which couldn't come.
pub(crate) fn bring_states(ws: &mut dyn Workspace, t: &mut Template) -> String {
    let root = ws.bundle().map(|b| b.root().to_path_buf());
    let mut lost = Vec::new();
    for p in t.plugins_mut() {
        let Some(h) = &p.state else { continue };
        let here = root.as_ref().is_some_and(|r| {
            bl_assets::states::read_state(r, h).is_ok()
                || ws
                    .templates()
                    .and_then(|s| s.state(h).ok())
                    .is_some_and(|b| bl_assets::states::write_state(r, &b).is_ok())
        });
        if !here {
            p.state = None;
            lost.push(plain(&p.plugin));
        }
    }
    if root.is_none() && !lost.is_empty() {
        return format!("{} (save the song to a folder first)", without(&lost));
    }
    without(&lost)
}

/// "ext:VST3:Name" as "Name".
fn plain(kind: &str) -> String {
    kind.rsplit(':').next().unwrap_or(kind).to_owned()
}

fn without(lost: &[String]) -> String {
    if lost.is_empty() {
        return String::new();
    }
    let mut names = lost.to_vec();
    names.sort();
    names.dedup();
    format!(", without the settings of {}", names.join(", "))
}

pub(crate) fn unrouted(missing: &[String]) -> String {
    if missing.is_empty() {
        return String::new();
    }
    let names: Vec<String> = missing.iter().map(|m| format!("\"{m}\"")).collect();
    format!(
        "; this song has no {}, so what went there was left out",
        names.join(" or ")
    )
}

/// Fill a new, empty song from a template (yours or stock), with nothing
/// to undo. Gives anything worth saying.
pub fn fill_song(ws: &mut dyn Workspace, name: &str) -> Result<String> {
    let mut t = match stock(name) {
        Some(s) => make_stock(s)?,
        None => load(ws, Kind::Song, name)?,
    };
    let lost = bring_states(ws, &mut t);
    let added = apply::fill(ws.project_mut(), &t)?;
    ws.project_mut().forget_undo();
    let said = format!("{lost}{}", unrouted(&added.missing));
    Ok(said.trim_start_matches([',', ';', ' ']).to_owned())
}

/// The lines of a list of saved ones.
pub(crate) fn lines(list: &[Entry]) -> Vec<String> {
    list.iter()
        .map(|e| match (&e.problem, e.tracks) {
            (Some(p), _) => format!("{}  (can't be used: {p})", e.name),
            (None, 0 | 1) => e.name.clone(),
            (None, n) => format!("{}  ({n} tracks)", e.name),
        })
        .collect()
}

fn remove(ws: &mut dyn Workspace, kind: Kind, name: &str) -> Result<Outcome> {
    store(ws)?
        .remove(kind, name)
        .map_err(CommandError::Failed)?;
    Ok(Outcome::said(format!(
        "removed {} \"{}\"; it's kept in Old Copies",
        kind.word(),
        name.trim()
    )))
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "strip.save",
        aliases: &[],
        usage: "strip.save <track|master> <name> [--replace]",
        summary: "Save a strip's inserts under a name, for any track in any song (see strip.apply).",
        positional: (2, 2),
        flags: &[("replace", false)],
        run: |ws, a, _| {
            let name = name_asked(a, a.at(1))?;
            if crate::strips::preset(&name).is_some() {
                return Err(a.wrong(format!("\"{name}\" comes with Backline: choose another name")));
            }
            let s = ws.project().snapshot();
            let t = crate::inserts::target(ws.project(), &s, a.at(0))?;
            let list = match t.strip {
                bl_model::Strip::Master => ws.project().master_inserts(),
                bl_model::Strip::Node(id) => s.find(id).map_or(Vec::new(), |n| n.inserts.clone()),
            };
            if list.is_empty() {
                return Err(CommandError::Failed(format!("\"{}\" has no inserts to save", t.path)));
            }
            save(ws, capture::strip(&name, &list, &s), a.has("replace"))
        },
    },
    CommandSpec {
        name: "strip.remove",
        aliases: &[],
        usage: "strip.remove <name>",
        summary: "Take one of your saved strips off the list (its file is kept in Old Copies).",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| remove(ws, Kind::Strip, a.at(0)),
    },
    CommandSpec {
        name: "patches",
        aliases: &["patch.list"],
        usage: "patches",
        summary: "List your patches: saved tracks and stacks.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let l = store(ws)?.list(Kind::Patch).map_err(CommandError::Failed)?;
            Ok(Outcome::said(if l.is_empty() {
                "no patches yet (try: patch.save <track> <name>)".into()
            } else {
                lines(&l).join("\n")
            }))
        },
    },
    CommandSpec {
        name: "patch.save",
        aliases: &[],
        usage: "patch.save <track> [<name>] [--replace]",
        summary: "Save a track or a whole stack: its instrument, MIDI FX, inserts, sends and mix settings, but no clips.",
        positional: (1, 2),
        flags: &[("replace", false)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let n = node(&s, a.at(0))?;
            let name = name_asked(a, a.get(1).unwrap_or(&n.name))?;
            save(ws, capture::patch(&name, n, &s), a.has("replace"))
        },
    },
    CommandSpec {
        name: "patch.apply",
        aliases: &[],
        usage: "patch.apply <track> <patch>",
        summary: "Give a track a patch's sound: its instrument, MIDI FX, inserts and sends. The track's name, clips, fader and pan stay.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let id = node(&s, a.at(0))?.id;
            let mut t = load(ws, Kind::Patch, a.at(1))?;
            let lost = bring_states(ws, &mut t);
            let added = apply::put_on(ws.project_mut(), &t, id)?;
            Ok(Outcome::changed(format!(
                "\"{}\" now sounds like \"{}\"{lost}{}",
                path_of(&s, id),
                t.name,
                unrouted(&added.missing)
            )))
        },
    },
    CommandSpec {
        name: "patch.add",
        aliases: &[],
        usage: "patch.add <patch> [--in <stack>]",
        summary: "Add a patch to the song as a new track or stack.",
        positional: (1, 1),
        flags: &[("in", true)],
        run: |ws, a, _| {
            let parent = crate::tracks::parent(ws, a)?;
            let mut t = load(ws, Kind::Patch, a.at(0))?;
            let lost = bring_states(ws, &mut t);
            let added = apply::add(ws.project_mut(), &t, parent)?;
            let s = ws.project().snapshot();
            let what = added.ids.first().map_or(String::new(), |id| path_of(&s, *id));
            Ok(Outcome::changed(format!(
                "added \"{what}\" from the patch \"{}\"{lost}{}",
                t.name,
                unrouted(&added.missing)
            )))
        },
    },
    CommandSpec {
        name: "patch.remove",
        aliases: &[],
        usage: "patch.remove <patch>",
        summary: "Take a patch off the list (its file is kept in Old Copies).",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| remove(ws, Kind::Patch, a.at(0)),
    },
    CommandSpec {
        name: "templates",
        aliases: &["template.list"],
        usage: "templates",
        summary: "List the song templates: yours, then Backline's own.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let all = song_templates(ws.templates().map(|s| &*s)).map_err(CommandError::Failed)?;
            let (own, others): (Vec<_>, Vec<_>) = all.into_iter().partition(|(_, stock)| !*stock);
            let own: Vec<Entry> = own.into_iter().map(|(e, _)| e).collect();
            let mut out = lines(&own);
            out.extend(others.iter().map(|(e, _)| format!("{:<11} {}", e.name, e.summary)));
            Ok(Outcome::said(out.join("\n")))
        },
    },
    CommandSpec {
        name: "template.save",
        aliases: &[],
        usage: "template.save <name> [--replace]",
        summary: "Save the song's setup as a template for new songs: every track, routing, plugins, tempo, key and master, but no clips.",
        positional: (1, 1),
        flags: &[("replace", false)],
        run: |ws, a, _| {
            let name = name_asked(a, a.at(0))?;
            if stock(&name).is_some() {
                return Err(a.wrong(format!("\"{name}\" comes with Backline: choose another name")));
            }
            let t = capture::song(&name, ws.project());
            save(ws, t, a.has("replace"))
        },
    },
    CommandSpec {
        name: "template.add",
        aliases: &[],
        usage: "template.add <template>",
        summary: "Add a template's tracks to this song. Its tempo, key and master stay out of it.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let mut t = match stock(a.at(0)) {
                Some(s) => make_stock(s)?,
                None => load(ws, Kind::Song, a.at(0))?,
            };
            let lost = bring_states(ws, &mut t);
            let n = t.count();
            let added = apply::add(ws.project_mut(), &t, None)?;
            Ok(Outcome::changed(format!(
                "added {n} track{} from \"{}\"{lost}{}",
                if n == 1 { "" } else { "s" },
                t.name,
                unrouted(&added.missing)
            )))
        },
    },
    CommandSpec {
        name: "template.remove",
        aliases: &[],
        usage: "template.remove <template>",
        summary: "Take one of your templates off the list (its file is kept in Old Copies).",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| remove(ws, Kind::Song, a.at(0)),
    },
];
