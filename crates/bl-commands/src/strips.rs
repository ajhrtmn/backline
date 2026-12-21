//! Strip presets: a whole insert chain in one go (plan §2l). The stock
//! presets are built in, so a command log means the same song everywhere;
//! your own are saved with `strip.save` (see `templates.rs`). Each song keeps which
//! preset new tracks of each kind start with, and the master's loudness
//! target.

use crate::inserts::target;
use crate::registry::CommandSpec;
use crate::{Args, CommandError, Outcome, Result, Workspace};
use bl_model::{Insert, NodeKind};
use bl_templates::{apply, Kind};

/// One insert of a preset: the plugin, settings that differ from its
/// defaults, and whether it starts bypassed or gain-matched.
struct Step {
    kind: &'static str,
    set: &'static [(&'static str, f64)],
    bypass: bool,
    gain_match: bool,
}

const fn step(kind: &'static str, set: &'static [(&'static str, f64)]) -> Step {
    Step {
        kind,
        set,
        bypass: false,
        gain_match: false,
    }
}

pub(crate) struct Preset {
    pub name: &'static str,
    pub summary: &'static str,
    steps: &'static [Step],
}

impl Preset {
    /// The inserts, with every setting the plugin has (defaults filled in).
    pub fn inserts(&self) -> Vec<Insert> {
        self.steps
            .iter()
            .map(|s| {
                let params = bl_dsp::spec(s.kind).map_or_else(Vec::new, |spec| {
                    spec.params
                        .iter()
                        .map(|p| {
                            let v = s
                                .set
                                .iter()
                                .find(|(id, _)| *id == p.id)
                                .map_or(p.default, |(_, v)| p.clamp(*v as f32));
                            (p.id.to_owned(), v as f64)
                        })
                        .collect()
                });
                Insert {
                    state: None,
                    uid: String::new(),
                    sidechain: None,
                    modulators: Vec::new(),
                    kind: s.kind.to_owned(),
                    bypass: s.bypass,
                    gain_match: s.gain_match,
                    delta: false,
                    params,
                }
            })
            .collect()
    }
}

pub(crate) const PRESETS: &[Preset] = &[
    Preset {
        name: "empty",
        summary: "No inserts",
        steps: &[],
    },
    Preset {
        name: "vocal",
        summary: "Gate, compressor (gain-matched), and an EQ that trims lows and lifts air",
        steps: &[
            step("gate", &[("threshold", -50.0)]),
            Step {
                kind: "compressor",
                set: &[
                    ("threshold", -20.0),
                    ("ratio", 3.0),
                    ("attack", 5.0),
                    ("release", 120.0),
                ],
                bypass: false,
                gain_match: true,
            },
            step("eq", &[("loFreq", 90.0), ("loGain", -6.0), ("hiGain", 2.0)]),
        ],
    },
    Preset {
        name: "drum bus",
        summary: "A slower-attack compressor that keeps the hits",
        steps: &[step(
            "compressor",
            &[
                ("threshold", -14.0),
                ("ratio", 4.0),
                ("attack", 30.0),
                ("release", 100.0),
            ],
        )],
    },
    Preset {
        name: "mix bus",
        summary: "Gentle glue: low ratio, soft knee",
        steps: &[step(
            "compressor",
            &[
                ("threshold", -10.0),
                ("ratio", 2.0),
                ("knee", 12.0),
                ("attack", 30.0),
                ("release", 200.0),
            ],
        )],
    },
    Preset {
        name: "loud",
        summary: "Multiband up and down, then a true-peak limiter at -1 dBTP",
        steps: &[
            step("multiband", &[("depth", 40.0)]),
            step("limiter", &[("ceiling", -1.0)]),
        ],
    },
    Preset {
        name: "master",
        summary: "The default master bus: a true-peak limiter at -1 dBTP, off until you want it",
        steps: &[Step {
            kind: "limiter",
            set: &[("ceiling", -1.0)],
            bypass: true,
            gain_match: false,
        }],
    },
    Preset {
        name: "stripline",
        summary: "The Stripline channel strip (when it's installed)",
        steps: &[step("stripline", &[])],
    },
];

/// Effect returns added in one go (plan §2l): each an aux track with its
/// effect fully wet, named, ready to send to.
struct SendPreset {
    name: &'static str,
    summary: &'static str,
    /// (aux track name, its strip).
    returns: &'static [(&'static str, Preset)],
}

const PLATE: Preset = Preset {
    name: "plate",
    summary: "",
    steps: &[step(
        "reverb",
        &[
            ("roomSize", 0.55),
            ("damp", 0.35),
            ("wet", 0.6),
            ("dry", 0.0),
            ("width", 1.0),
        ],
    )],
};
const ROOM: Preset = Preset {
    name: "room",
    summary: "",
    steps: &[step(
        "reverb",
        &[
            ("roomSize", 0.25),
            ("damp", 0.6),
            ("wet", 0.6),
            ("dry", 0.0),
            ("width", 0.8),
        ],
    )],
};
/// The delay's time is set from the song's tempo when it's added.
const QUARTER: Preset = Preset {
    name: "quarter delay",
    summary: "",
    steps: &[step("delay", &[("feedback", -9.0), ("mix", 1.0)])],
};

const SEND_PRESETS: &[SendPreset] = &[
    SendPreset {
        name: "plate",
        summary: "A bright plate reverb return",
        returns: &[("Plate", PLATE)],
    },
    SendPreset {
        name: "room",
        summary: "A small room reverb return",
        returns: &[("Room", ROOM)],
    },
    SendPreset {
        name: "delay",
        summary: "A quarter-note delay return, timed to the song",
        returns: &[("Delay 1/4", QUARTER)],
    },
    SendPreset {
        name: "space",
        summary: "A plate and a quarter-note delay, the usual pair",
        returns: &[("Plate", PLATE), ("Delay 1/4", QUARTER)],
    },
];

/// A name no top-level track has yet: `base`, else `base 2`, `base 3`...
fn free_name(s: &bl_model::ProjectSnapshot, base: &str) -> String {
    let taken = |n: &str| s.roots.iter().any(|r| r.name.eq_ignore_ascii_case(n));
    if !taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|k| format!("{base} {k}"))
        .find(|n| !taken(n))
        .unwrap_or_default()
}

/// Backline's own strips: name and what it's for.
pub fn stock_strips() -> impl Iterator<Item = (&'static str, &'static str)> {
    PRESETS.iter().map(|p| (p.name, p.summary))
}

pub(crate) fn preset(name: &str) -> Option<&'static Preset> {
    let want = name.trim();
    PRESETS.iter().find(|p| p.name.eq_ignore_ascii_case(want))
}

/// Kinds of track that can have a default strip, as people say them.
fn strip_kind(word: &str) -> Option<NodeKind> {
    match word.trim().to_ascii_lowercase().as_str() {
        "audio" => Some(NodeKind::AudioTrack),
        "instrument" | "inst" | "midi" => Some(NodeKind::InstrumentTrack),
        "aux" | "bus" => Some(NodeKind::AuxTrack),
        "stack" | "summing" => Some(NodeKind::SummingStack),
        _ => None,
    }
}

/// A strip by name: Backline's own, else one of yours. Its inserts are
/// ready to use, with what couldn't come along in words.
fn strip_named(ws: &mut dyn Workspace, name: &str) -> Result<(String, Vec<Insert>, String)> {
    if let Some(p) = preset(name) {
        return Ok((p.name.to_owned(), p.inserts(), String::new()));
    }
    let mut t = crate::templates::load(ws, Kind::Strip, name)?;
    let lost = crate::templates::bring_states(ws, &mut t);
    let (list, missing) = apply::inserts(&t.inserts, &ws.project().snapshot());
    let said = format!("{lost}{}", crate::templates::unrouted(&missing));
    Ok((t.name, list, said))
}

/// The strip new tracks of `kind` start with in this song: its name and
/// inserts, or (`Err`) the name of one that isn't on this computer.
pub(crate) fn default_for(
    ws: &mut dyn Workspace,
    kind: NodeKind,
) -> Option<std::result::Result<(String, Vec<Insert>), String>> {
    let name = ws.project().strip_default(kind.as_str())?;
    Some(match strip_named(ws, &name) {
        Ok((name, list, _)) => Ok((name, list)),
        Err(_) => Err(name),
    })
}

/// The strip `a` names, or an answer that lists what there is.
fn strip_arg(ws: &mut dyn Workspace, a: &Args, i: usize) -> Result<(String, Vec<Insert>, String)> {
    let e = match strip_named(ws, a.at(i)) {
        Ok(s) => return Ok(s),
        Err(e) => e,
    };
    let own = ws
        .templates()
        .and_then(|s| s.load(Kind::Strip, a.at(i)).err());
    if let Some(broken) = own {
        return Err(CommandError::Failed(broken));
    }
    drop(e);
    let mut names: Vec<String> = PRESETS.iter().map(|p| p.name.to_owned()).collect();
    names.extend(yours(ws).into_iter().take(12).map(|e| e.name));
    Err(a.wrong(format!(
        "there's no strip preset \"{}\"; there are {}",
        a.at(i),
        names.join(", ")
    )))
}

fn yours(ws: &mut dyn Workspace) -> Vec<bl_templates::Entry> {
    ws.templates()
        .and_then(|s| s.list(Kind::Strip).ok())
        .unwrap_or_default()
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "sends.add",
        aliases: &["returns.add", "send.preset"],
        usage: "sends.add <plate|room|delay|space> [--from <track>[,<track>...]] [--level <dB>]",
        summary: "Add effect returns in one go: aux tracks with a reverb or a tempo-timed delay, named and wet, and (with --from) sends to them. One undo step.",
        positional: (0, 1),
        flags: &[("from", true), ("level", true)],
        run: |ws, a, _| {
            if a.count() == 0 {
                let lines: Vec<String> = SEND_PRESETS.iter().map(|p| format!("{:<6} {}", p.name, p.summary)).collect();
                return Ok(Outcome::said(lines.join("\n")));
            }
            let want = a.at(0).trim();
            let sp = SEND_PRESETS.iter().find(|p| p.name.eq_ignore_ascii_case(want)).ok_or_else(|| {
                let names: Vec<&str> = SEND_PRESETS.iter().map(|p| p.name).collect();
                a.wrong(format!("there's no send preset \"{want}\"; there are {}", names.join(", ")))
            })?;
            let s = ws.project().snapshot();
            let level = match a.flag("level") {
                None => -12.0,
                Some(v) => v
                    .trim()
                    .trim_end_matches("dB")
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|d| d.is_finite() && (-96.0..=6.0).contains(d))
                    .ok_or_else(|| a.wrong(format!("a send level is -96 to +6 dB, not \"{v}\"")))?,
            };
            let mut from = Vec::new();
            for t in a.flag("from").unwrap_or("").split(',').filter(|t| !t.trim().is_empty()) {
                let n = crate::lookup::node(&s, t.trim())?;
                if !from.contains(&n.id) {
                    from.push(n.id);
                }
                if from.len() > 512 {
                    return Err(a.wrong("at most 512 tracks send at once"));
                }
            }
            // A quarter note at the song's tempo, as far as the delay goes.
            let quarter_ms = (60_000.0 / s.tempo_bpm.max(1.0)).clamp(1.0, 2_000.0);
            let mut made = Vec::new();
            ws.project_mut().together(|p| {
                for (base, strip) in sp.returns {
                    let name = free_name(&p.snapshot(), base);
                    let id = p.add_node(None, NodeKind::AuxTrack, &name)?;
                    let mut ins = strip.inserts();
                    for i in &mut ins {
                        if i.kind == "delay" {
                            for (k, v) in &mut i.params {
                                if k == "length" {
                                    *v = quarter_ms;
                                }
                            }
                        }
                    }
                    p.set_inserts(bl_model::Strip::Node(id), &ins)?;
                    for t in &from {
                        if *t != id {
                            p.set_send(*t, id, level, false)?;
                        }
                    }
                    made.push(name);
                }
                Ok(())
            })?;
            let sends = if from.is_empty() {
                String::new()
            } else {
                format!(", {} track{} sending at {level:.1} dB", from.len(), if from.len() == 1 { "" } else { "s" })
            };
            Ok(Outcome::changed(format!("added {}{sends}", made.iter().map(|m| format!("\"{m}\"")).collect::<Vec<_>>().join(" and "))))
        },
    },
    CommandSpec {
        name: "strips",
        aliases: &["strip.list", "presets"],
        usage: "strips",
        summary: "List the strip presets: Backline's own, then the ones you saved.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let mut lines: Vec<String> = PRESETS
                .iter()
                .map(|p| format!("{:<10} {}", p.name, p.summary))
                .collect();
            lines.extend(crate::templates::lines(&yours(ws)));
            Ok(Outcome::said(lines.join("\n")))
        },
    },
    CommandSpec {
        name: "strip.apply",
        aliases: &["preset"],
        usage: "strip.apply <track|master> <preset>",
        summary: "Replace a strip's inserts with a preset (see `strips`).",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let t = target(ws.project(), &s, a.at(0))?;
            let (name, list, said) = strip_arg(ws, a, 1)?;
            ws.project_mut().set_inserts(t.strip, &list)?;
            Ok(Outcome::changed(format!(
                "\"{}\" strip: {name}{said}",
                t.path
            )))
        },
    },
    CommandSpec {
        name: "strip.default",
        aliases: &[],
        usage: "strip.default <audio|instrument|aux|stack> <preset|none>",
        summary: "The strip new tracks of a kind start with, in this song.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let k = strip_kind(a.at(0)).ok_or_else(|| {
                a.wrong(format!(
                    "\"{}\" can't have a default strip; say audio, instrument, aux or stack",
                    a.at(0)
                ))
            })?;
            let word = a.at(1).trim();
            if word.eq_ignore_ascii_case("none") {
                ws.project_mut().set_strip_default(k.as_str(), None)?;
                return Ok(Outcome::changed(format!(
                    "new {} start empty",
                    k.as_str().replace('_', " ")
                )));
            }
            let (name, ..) = strip_arg(ws, a, 1)?;
            ws.project_mut()
                .set_strip_default(k.as_str(), Some(&name))?;
            Ok(Outcome::changed(format!(
                "new {}s start with the {name} strip",
                k.as_str().replace('_', " ")
            )))
        },
    },
    CommandSpec {
        name: "master.target",
        aliases: &["target"],
        usage: "master.target <LUFS>",
        summary: "The loudness the master aims for (integrated LUFS, e.g. -14).",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let v = a.number(0, "loudness target")?;
            ws.project_mut().set_loudness_target(v)?;
            let got = ws.project().settings().loudness_target;
            let note = if (got - v).abs() > 1e-9 {
                " (as far as it goes)"
            } else {
                ""
            };
            Ok(Outcome::changed(format!(
                "master loudness target {got} LUFS{note}"
            )))
        },
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{run, Context};
    use bl_model::Project;

    const CTX: Context = Context { now_ms: 0 };

    fn go(p: &mut Project, line: &str) -> String {
        run(p, line, &CTX)
            .map(|o| o.message)
            .unwrap_or_else(|e| format!("error: {e}"))
    }

    #[test]
    fn a_new_song_starts_with_the_master_preset_off_and_not_undoable() {
        let mut p = bl_model::Project::new(Some(1)).unwrap();
        crate::start_song(&mut p).unwrap();
        let m = p.master_inserts();
        assert_eq!(m.len(), 1);
        assert!(m[0].kind == "limiter" && m[0].bypass);
        assert!(!p.undo().unwrap(), "nothing to undo in a new song");
        assert_eq!(p.master_inserts().len(), 1);
    }

    #[test]
    fn presets_fill_tracks_and_the_master_and_defaults_reach_new_tracks() {
        let mut p = Project::new(Some(1)).unwrap();
        go(&mut p, "track.add audio Vox");
        go(&mut p, "strip.apply Vox vocal");
        let kinds: Vec<String> = p.snapshot().roots[0]
            .inserts
            .iter()
            .map(|i| i.kind.clone())
            .collect();
        assert_eq!(kinds, ["gate", "compressor", "eq"]);
        assert!(p.snapshot().roots[0].inserts[1].gain_match);
        go(&mut p, "strip.apply master master");
        let m = p.master_inserts();
        assert_eq!(
            (m.len(), m[0].kind.as_str(), m[0].bypass),
            (1, "limiter", true)
        );
        go(&mut p, "insert.bypass master 1 off");
        assert!(!p.master_inserts()[0].bypass);
        go(&mut p, "strip.default audio loud");
        let said = go(&mut p, "track.add audio Drums");
        assert!(said.contains("loud strip"), "{said}");
        let drums = &p.snapshot().roots[1];
        assert_eq!(drums.inserts.len(), 2);
        go(&mut p, "strip.default audio none");
        go(&mut p, "track.add audio Plain");
        assert!(p.snapshot().roots[2].inserts.is_empty());
        assert!(go(&mut p, "strip.apply Vox nope").starts_with("error"));
        assert!(go(&mut p, "strip.default vca vocal").starts_with("error"));
        assert!(go(&mut p, "master.target -99").contains("as far as it goes"));
        assert_eq!(p.settings().loudness_target, bl_model::LOUDNESS_TARGET_MIN);
        assert!(go(&mut p, "master.target nan").starts_with("error"));
    }

    #[test]
    fn every_stock_preset_is_sound() {
        let mut names = std::collections::HashSet::new();
        for p in PRESETS {
            assert!(names.insert(p.name), "duplicate preset {}", p.name);
            assert!(p.steps.len() <= bl_model::MAX_INSERTS);
            for s in p.steps {
                let spec = bl_dsp::spec(s.kind).unwrap_or_else(|| panic!("{}: {}", p.name, s.kind));
                for (id, _) in s.set {
                    assert!(
                        spec.param(id).is_some(),
                        "{}: {} has no {id}",
                        p.name,
                        s.kind
                    );
                }
            }
            for i in p.inserts() {
                assert!(i.params.iter().all(|(_, v)| v.is_finite()));
            }
        }
    }
}
