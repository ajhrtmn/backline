//! Modulator commands (plan §2d): an LFO, an envelope or a follower on a
//! plugin, and which of its settings each one moves. A plugin is named by
//! its track and slot, as for inserts, or `instrument` for the track's
//! instrument. Modulators on a plugin are numbered from 1.
//!
//! They work on the plugins Backline runs itself: its own effects and
//! instruments. The engine's effects, Airwindows and installed plugins
//! can't be moved safely from the audio thread yet (ADR-0008), so those
//! are refused with the reason.

use crate::inserts::{setting, shown, target};
use crate::lookup::{node, path_of};
use crate::mixer::switch;
use crate::registry::CommandSpec;
use crate::{Args, Outcome, Result, Workspace};
use bl_dsp::{modulator_spec, Host, ParamSpec, PluginSpec, MODULATORS};
use bl_model::{Insert, Modulator, NodeKind, Slot, Strip, MAX_INSERTS};

/// How far a new modulator moves a setting, in percent of its travel.
const FIRST_DEPTH: f64 = 25.0;

/// The plugin a command works on.
struct Place {
    strip: Strip,
    slot: Slot,
    /// As said back: `"Keys" Synth`.
    name: String,
    plugin: Insert,
    spec: &'static PluginSpec,
}

impl Place {
    /// Modulator number `i` (a word, 1-based), as 0-based with its spec.
    fn modulator(&self, a: &Args, i: usize) -> Result<(usize, &Modulator)> {
        let word = a.at(i);
        let n = word.trim().parse::<usize>().ok().filter(|n| *n >= 1);
        n.and_then(|n| Some((n - 1, self.plugin.modulators.get(n - 1)?)))
            .ok_or_else(|| {
                a.wrong(match self.plugin.modulators.len() {
                    0 => format!("{} has no modulators; mod.add gives it one", self.name),
                    k => format!("a modulator is its number, 1 to {k} here, not \"{word}\""),
                })
            })
    }

    /// One of the plugin's settings that can move, by id or name.
    fn moves(&self, a: &Args, i: usize) -> Result<&'static ParamSpec> {
        let want = a.at(i).trim();
        // An insert's blend comes after its plugin's own.
        let blend = matches!(self.slot, Slot::Insert(_)).then_some(&bl_dsp::BLEND);
        let all = || self.spec.params.iter().chain(blend);
        let found =
            all().find(|p| p.id.eq_ignore_ascii_case(want) || p.name.eq_ignore_ascii_case(want));
        match found {
            Some(p) if p.can_modulate() => Ok(p),
            Some(p) => Err(a.wrong(format!(
                "{} is a switch or a choice; modulators move knobs",
                p.name
            ))),
            None => {
                let ids: Vec<&str> = all()
                    .filter(|p| p.can_modulate())
                    .map(|p| {
                        if p.id == bl_dsp::BLEND.id {
                            "blend"
                        } else {
                            p.id
                        }
                    })
                    .collect();
                Err(a.wrong(format!(
                    "{} has no setting \"{want}\"; modulators can move {}",
                    self.spec.name,
                    ids.join(", ")
                )))
            }
        }
    }
}

/// The plugin named by the first two words: `<track|master> <slot|instrument>`.
fn place(ws: &dyn Workspace, a: &Args) -> Result<Place> {
    let s = ws.project().snapshot();
    let word = a.at(1).trim();
    let (strip, slot, path, plugin) = if ["instrument", "inst"]
        .iter()
        .any(|w| word.eq_ignore_ascii_case(w))
    {
        let n = node(&s, a.at(0))?;
        let path = path_of(&s, n.id);
        if n.kind != NodeKind::InstrumentTrack {
            return Err(a.wrong(format!("\"{path}\" isn't an instrument track")));
        }
        let i = n
            .instrument
            .clone()
            .ok_or_else(|| a.wrong(format!("\"{path}\" has no instrument")))?;
        (Strip::Node(n.id), Slot::Instrument, path, i)
    } else {
        let t = target(ws.project(), &s, a.at(0))?;
        let i = word
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=MAX_INSERTS).contains(n))
            .ok_or_else(|| {
                a.wrong(format!(
                    "a slot is a number from 1 to {MAX_INSERTS}, or instrument, not \"{word}\""
                ))
            })?
            - 1;
        let ins =
            t.inserts.get(i).cloned().ok_or_else(|| {
                a.wrong(format!("\"{}\" has no insert in slot {}", t.path, i + 1))
            })?;
        (t.strip, Slot::Insert(i), t.path, ins)
    };
    let spec = match slot {
        Slot::Instrument => bl_dsp::instrument_spec(&plugin.kind),
        Slot::Insert(_) => bl_dsp::spec(&plugin.kind),
    };
    let spec = spec.filter(|s| s.host == Host::Backline).ok_or_else(|| {
        let name = bl_dsp::hosted_id(&plugin.kind)
            .map(|h| h.name)
            .or_else(|| bl_dsp::spec(&plugin.kind).map(|s| s.name))
            .unwrap_or(&plugin.kind);
        a.wrong(format!(
            "modulators work on Backline's own plugins and instruments for now, and {name} isn't one"
        ))
    })?;
    Ok(Place {
        strip,
        slot,
        name: format!("\"{path}\" {}", spec.name),
        plugin,
        spec,
    })
}

fn kind(a: &Args, i: usize) -> Result<&'static PluginSpec> {
    let want = a.at(i).trim();
    MODULATORS
        .iter()
        .find(|s| s.kind.eq_ignore_ascii_case(want) || s.name.eq_ignore_ascii_case(want))
        .ok_or_else(|| {
            let kinds: Vec<&str> = MODULATORS.iter().map(|s| s.kind).collect();
            a.wrong(format!(
                "\"{want}\" isn't a modulator; there are {}",
                kinds.join(", ")
            ))
        })
}

/// The name of a modulator on a plugin, numbered as commands take it.
fn label(m: &Modulator, i: usize) -> String {
    let name = modulator_spec(&m.kind).map_or(m.kind.as_str(), |s| s.name);
    format!("{name} (modulator {})", i + 1)
}

/// A depth in percent of the setting's travel, or `None` for off.
fn depth(a: &Args, i: usize) -> Result<Option<f64>> {
    let word = a.at(i).trim();
    if ["off", "none", "-"]
        .iter()
        .any(|w| word.eq_ignore_ascii_case(w))
    {
        return Ok(None);
    }
    word.trim_end_matches('%')
        .parse::<f64>()
        .ok()
        .filter(|d| d.is_finite())
        .map(|d| Some(d.clamp(-100.0, 100.0)))
        .ok_or_else(|| {
            a.wrong(format!(
                "a depth is -100 to 100 percent of the setting's travel, or off, not \"{word}\""
            ))
        })
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "mod.add",
        aliases: &["modulator.add"],
        usage: "mod.add <track|master> <slot|instrument> <lfo|envelope|follower> [setting] [depth]",
        summary: "Add a modulator to a plugin, moving a setting by a depth in percent if you name one.",
        positional: (3, 5),
        flags: &[],
        run: |ws, a, _| {
            let at = place(&*ws, a)?;
            let spec = kind(a, 2)?;
            let mut m = Modulator::new(
                spec.kind,
                spec.params
                    .iter()
                    .map(|p| (p.id.to_owned(), f64::from(p.default)))
                    .collect(),
            );
            let mut said = String::new();
            if a.count() > 3 {
                let p = at.moves(a, 3)?;
                let d = if a.count() > 4 {
                    depth(a, 4)?.unwrap_or(0.0)
                } else {
                    FIRST_DEPTH
                };
                m.targets.push((p.id.to_owned(), d / 100.0));
                said = format!(" moves {} by {d:.0}%", p.name.to_lowercase());
            }
            let i = ws.project_mut().add_modulator(at.strip, at.slot, &m)?;
            Ok(Outcome::changed(format!(
                "{}: {}{said}",
                at.name,
                label(&m, i)
            )))
        },
    },
    CommandSpec {
        name: "mod.remove",
        aliases: &[],
        usage: "mod.remove <track|master> <slot|instrument> <modulator>",
        summary: "Take a modulator off a plugin; what it moved goes back to its knob.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let at = place(&*ws, a)?;
            let (i, m) = at.modulator(a, 2)?;
            ws.project_mut().remove_modulator(at.strip, at.slot, i)?;
            Ok(Outcome::changed(format!(
                "{}: {} removed",
                at.name,
                label(m, i)
            )))
        },
    },
    CommandSpec {
        name: "mod.on",
        aliases: &["mod.bypass"],
        usage: "mod.on <track|master> <slot|instrument> <modulator> [on|off]",
        summary: "Switch a modulator on or off; with no on/off it flips.",
        positional: (3, 4),
        flags: &[],
        run: |ws, a, _| {
            let at = place(&*ws, a)?;
            let (i, m) = at.modulator(a, 2)?;
            let on = switch(a, 3, m.on)?;
            ws.project_mut()
                .set_modulator_on(at.strip, at.slot, i, on)?;
            Ok(Outcome::changed(format!(
                "{}: {} {}",
                at.name,
                label(m, i),
                if on { "on" } else { "off" }
            )))
        },
    },
    CommandSpec {
        name: "mod.set",
        aliases: &["mod.param"],
        usage: "mod.set <track|master> <slot|instrument> <modulator> <setting> <value>",
        summary: "Set one of a modulator's own settings, e.g. mod.set Keys instrument 1 shape triangle.",
        positional: (5, 5),
        flags: &[],
        run: |ws, a, _| {
            let at = place(&*ws, a)?;
            let (i, m) = at.modulator(a, 2)?;
            let spec = modulator_spec(&m.kind).ok_or_else(|| {
                a.wrong(format!(
                    "\"{}\" isn't a modulator this Backline knows",
                    m.kind
                ))
            })?;
            let (p, got, v) = setting(a, spec, 3)?;
            // An insert hears sound, not notes.
            if p.id == "trigger"
                && at.slot != Slot::Instrument
                && shown(p, got) == bl_dsp::MOD_TRIGGERS[2]
            {
                return Err(a.wrong(
                    "only an instrument's envelope is set off by notes; on an insert use sound or beat",
                ));
            }
            ws.project_mut()
                .set_modulator_param(at.strip, at.slot, i, p.id, f64::from(got))?;
            let note = if got != v { " (as far as it goes)" } else { "" };
            Ok(Outcome::changed(format!(
                "{}: {} {}: {}{note}",
                at.name,
                label(m, i),
                p.name.to_lowercase(),
                shown(p, got)
            )))
        },
    },
    CommandSpec {
        name: "mod.target",
        aliases: &["mod.depth"],
        usage: "mod.target <track|master> <slot|instrument> <modulator> <setting> <depth|off>",
        summary: "Have a modulator move a setting, by -100 to 100 percent of its travel, or stop with off.",
        positional: (5, 5),
        flags: &[],
        run: |ws, a, _| {
            let at = place(&*ws, a)?;
            let (i, m) = at.modulator(a, 2)?;
            let p = at.moves(a, 3)?;
            let d = depth(a, 4)?;
            if d.is_none() && m.depth(p.id).is_none() {
                return Err(a.wrong(format!(
                    "{} doesn't move {}",
                    label(m, i),
                    p.name.to_lowercase()
                )));
            }
            ws.project_mut().set_modulator_target(
                at.strip,
                at.slot,
                i,
                p.id,
                d.map(|d| d / 100.0),
            )?;
            let setting = p.name.to_lowercase();
            Ok(Outcome::changed(match d {
                Some(d) => format!("{}: {} moves {setting} by {d:.0}%", at.name, label(m, i)),
                None => format!("{}: {} leaves {setting} alone", at.name, label(m, i)),
            }))
        },
    },
    CommandSpec {
        name: "mod.list",
        aliases: &["mods"],
        usage: "mod.list [track|master] [slot|instrument]",
        summary: "List a plugin's modulators, or the kinds there are.",
        positional: (0, 2),
        flags: &[],
        run: |ws, a, _| {
            if a.count() == 0 {
                let lines: Vec<String> = MODULATORS
                    .iter()
                    .map(|s| format!("{} ({}): {}", s.kind, s.name, s.summary))
                    .collect();
                return Ok(Outcome::said(lines.join("\n")));
            }
            if a.count() == 1 {
                return Err(a.wrong("say which plugin: its slot, or instrument"));
            }
            let at = place(&*ws, a)?;
            let lines: Vec<String> = at
                .plugin
                .modulators
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let moves: Vec<String> = m
                        .targets
                        .iter()
                        .map(|(id, d)| {
                            let name = match at.spec.param(id) {
                                Some((_, p)) => p.name,
                                None if *id == bl_dsp::BLEND.id => bl_dsp::BLEND.name,
                                None => id.as_str(),
                            };
                            format!("{} {:.0}%", name.to_lowercase(), d * 100.0)
                        })
                        .collect();
                    format!(
                        "{}. {}{}: {}",
                        i + 1,
                        modulator_spec(&m.kind).map_or(m.kind.as_str(), |s| s.name),
                        if m.on { "" } else { " (off)" },
                        if moves.is_empty() {
                            "moves nothing yet".to_owned()
                        } else {
                            moves.join(", ")
                        }
                    )
                })
                .collect();
            Ok(Outcome::said(if lines.is_empty() {
                format!("{} has no modulators", at.name)
            } else {
                lines.join("\n")
            }))
        },
    },
];

#[cfg(test)]
mod tests {
    use crate::{run, Context};
    use bl_model::{Project, Slot, MAX_MODULATORS};

    const CTX: Context = Context { now_ms: 0 };

    fn say(p: &mut Project, line: &str) -> String {
        run(p, line, &CTX)
            .unwrap_or_else(|e| panic!("{line}: {e}"))
            .message
    }

    fn song() -> Project {
        let mut p = Project::new(Some(1)).unwrap();
        for l in [
            "track.add instrument Keys",
            "track.add audio Vox",
            "insert.add Vox utility",
            "insert.add Vox eq",
            "insert.add Vox \"ext:VST3:Glue\"",
            "insert.add master compressor",
        ] {
            say(&mut p, l);
        }
        p
    }

    #[test]
    fn a_modulator_is_added_aimed_set_listed_and_removed() {
        let mut p = song();
        assert_eq!(
            say(&mut p, "mod.add Vox 1 lfo gain"),
            "\"Vox\" Utility: LFO (modulator 1) moves gain by 25%"
        );
        say(&mut p, "mod.target Vox 1 1 width -40%");
        assert!(say(&mut p, "mod.set Vox 1 1 shape triangle").ends_with("shape: Triangle"));
        assert!(say(&mut p, "mod.set Vox 1 1 rate 900").contains("as far as it goes"));
        assert_eq!(say(&mut p, "mods Vox 1"), "1. LFO: gain 25%, width -40%");
        say(&mut p, "mod.on Vox 1 1");
        assert!(say(&mut p, "mod.list Vox 1").starts_with("1. LFO (off)"));
        say(&mut p, "mod.target Vox 1 1 width off");
        assert_eq!(say(&mut p, "mods Vox 1"), "1. LFO (off): gain 25%");
        say(&mut p, "mod.remove Vox 1 1");
        assert_eq!(
            say(&mut p, "mods Vox 1"),
            "\"Vox\" Utility has no modulators"
        );
        assert!(p.undo().unwrap());
        assert_eq!(say(&mut p, "mods Vox 1"), "1. LFO (off): gain 25%");
    }

    #[test]
    fn instruments_and_the_master_take_them_too() {
        let mut p = song();
        say(&mut p, "mod.add Keys instrument envelope cutoff 60");
        say(&mut p, "mod.set Keys inst 1 trigger notes");
        say(&mut p, "mod.add master 1 follower threshold");
        let keys = p.snapshot().roots[0].id;
        let m = p.plugin_in(keys, Slot::Instrument).unwrap().modulators;
        assert_eq!(
            (m[0].depth("cutoff"), m[0].param("trigger")),
            (Some(0.6), Some(2.0))
        );
        assert_eq!(p.master_inserts()[0].modulators.len(), 1);
    }

    #[test]
    fn what_cant_be_moved_is_refused_with_a_reason_and_changes_nothing() {
        let mut p = song();
        say(&mut p, "mod.add Vox 1 envelope");
        let before = p.snapshot();
        for (line, why) in [
            ("mod.add Vox 2 lfo", "own plugins"),
            ("mod.add Vox 3 lfo", "Glue"),
            ("mod.add Vox 9 lfo", "no insert"),
            ("mod.add Vox x lfo", "a slot is"),
            ("mod.add Vox instrument lfo", "instrument track"),
            ("mod.add Vox 1 wobble", "lfo, envelope, follower"),
            ("mod.add Vox 1 lfo swap", "modulators move knobs"),
            ("mod.add Vox 1 lfo cutoff", "gain, width"),
            ("mod.target Vox 1 1 gain nan", "a depth is"),
            ("mod.target Vox 1 1 gain off", "doesn't move"),
            ("mod.target Vox 1 0 gain 5", "its number"),
            ("mod.set Vox 1 2 attack 5", "its number"),
            ("mod.set Vox 1 1 trigger notes", "sound or beat"),
            ("mod.remove master 1 1", "no modulators"),
            ("mod.list Vox", "which plugin"),
        ] {
            let e = run(&mut p, line, &CTX).unwrap_err().to_string();
            assert!(e.contains(why), "{line}: {e}");
        }
        assert_eq!(p.snapshot(), before);
        for _ in 1..MAX_MODULATORS {
            say(&mut p, "mod.add Vox 1 lfo");
        }
        assert!(run(&mut p, "mod.add Vox 1 lfo", &CTX).is_err());
    }
}
