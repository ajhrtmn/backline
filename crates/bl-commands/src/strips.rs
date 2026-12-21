//! Strip presets: a whole insert chain in one go (plan §2l). The stock
//! presets are built in, so a command log means the same song everywhere;
//! your own saved presets arrive with templates (M5). Each song keeps which
//! preset new tracks of each kind start with, and the master's loudness
//! target.

use crate::inserts::target;
use crate::registry::CommandSpec;
use crate::{Args, Outcome, Result};
use bl_model::{Insert, NodeKind, Project};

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

pub(crate) fn preset(name: &str) -> Option<&'static Preset> {
    let want = name.trim();
    PRESETS.iter().find(|p| p.name.eq_ignore_ascii_case(want))
}

fn preset_arg(a: &Args, i: usize) -> Result<&'static Preset> {
    preset(a.at(i)).ok_or_else(|| {
        let names: Vec<&str> = PRESETS.iter().map(|p| p.name).collect();
        a.wrong(format!(
            "there's no strip preset \"{}\"; there are {}",
            a.at(i),
            names.join(", ")
        ))
    })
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

/// Give a new track its kind's default strip, if the song has one.
/// Returns the preset's name when one was applied.
pub(crate) fn apply_default(
    project: &mut Project,
    id: bl_model::NodeId,
    kind: NodeKind,
) -> Result<Option<&'static str>> {
    let Some(name) = project.strip_default(kind.as_str()) else {
        return Ok(None);
    };
    let Some(p) = preset(&name) else {
        return Ok(None); // a preset this build doesn't know: start empty
    };
    project.set_inserts(id, &p.inserts())?;
    Ok(Some(p.name))
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "strips",
        aliases: &["strip.list", "presets"],
        usage: "strips",
        summary: "List the strip presets.",
        positional: (0, 0),
        flags: &[],
        run: |_, _, _| {
            let lines: Vec<String> = PRESETS
                .iter()
                .map(|p| format!("{:<10} {}", p.name, p.summary))
                .collect();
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
            let p = preset_arg(a, 1)?;
            ws.project_mut().set_inserts(t.strip, &p.inserts())?;
            Ok(Outcome::changed(format!(
                "\"{}\" strip: {}",
                t.path, p.name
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
            let p = preset_arg(a, 1)?;
            ws.project_mut()
                .set_strip_default(k.as_str(), Some(p.name))?;
            Ok(Outcome::changed(format!(
                "new {}s start with the {} strip",
                k.as_str().replace('_', " "),
                p.name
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
