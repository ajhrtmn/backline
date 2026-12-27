//! The song without one plugin, or one of its settings, as a side to compare:
//! "Hear the difference". Named by a person (`without Vox 2 ratio`) or by the
//! window, which adds the plugin's lasting id so that it's found after it
//! has moved.

use crate::inserts::target;
use crate::{quote, tokenize, CommandError, Result, Workspace};
use bl_model::{Insert, Slot, Strip, Without};

/// For no setting, where one could stand.
const NONE: &str = "-";

pub(super) fn word(w: &Without) -> String {
    let strip = w.strip.map_or("master".into(), |id| id.to_string());
    let slot = match w.slot {
        Slot::Instrument => "instrument".into(),
        Slot::Insert(i) => (i + 1).to_string(),
    };
    let setting = quote(w.setting.as_deref().unwrap_or(NONE));
    format!("without {strip} {slot} {setting} {}", quote(&w.uid))
}

/// `<track or master> <slot or instrument> [setting] [id]`, and what it's
/// called. An error says why there's nothing to hear.
pub(super) fn find(ws: &dyn Workspace, rest: &str) -> Result<(Without, String)> {
    let no = |why: String| CommandError::Failed(why);
    let words = tokenize(rest)?;
    let [strip, slot, rest @ ..] = &words[..] else {
        return Err(no(
            "say which plugin: its track and its slot (without Vox 2)".into(),
        ));
    };
    let s = ws.project().snapshot();
    let t = target(ws.project(), &s, strip)?;
    let strip = match t.strip {
        Strip::Master => None,
        Strip::Node(id) => Some(id),
    };
    let slot = match slot.to_ascii_lowercase().as_str() {
        "instrument" => Slot::Instrument,
        n => match n.parse::<usize>() {
            Ok(n) if n > 0 => Slot::Insert(n - 1),
            _ => {
                return Err(no(format!(
                    "a slot is a number or instrument, not \"{slot}\""
                )))
            }
        },
    };
    let word = |i: usize| rest.get(i).map(|w| w.trim()).filter(|w| !w.is_empty());
    let mut w = Without {
        strip,
        uid: word(1).unwrap_or_default().to_owned(),
        slot,
        setting: None,
    };
    let missing = || no(format!("there's no plugin there on \"{}\"", t.path));
    let plugin = w.plugin(&s).ok_or_else(missing)?;
    w.uid = plugin.uid.clone();
    let name = plugin_name(plugin);
    if plugin.bypass {
        return Err(no(format!(
            "{name} is bypassed, so there's no difference to hear: bring it back first"
        )));
    }
    let called = match word(0).filter(|x| *x != NONE) {
        None if slot == Slot::Instrument => {
            return Err(no(format!(
                "without {name} the track is silent: say which of its settings"
            )))
        }
        None => format!("without {name}"),
        Some(want) => {
            let (id, setting, rest) = setting(plugin, &name, want)?;
            let at = match id == bl_dsp::BLEND.id {
                true => Some(plugin.mix),
                false => plugin.param(&id),
            };
            w.setting = Some(id);
            if at.is_none_or(|v| v == rest) && !w.is_moved(&s) {
                return Err(no(format!(
                    "{setting} is where it starts out, so there's no difference to hear"
                )));
            }
            format!("without {name}'s {setting}")
        }
    };
    Ok((w, called))
}

fn spec(kind: &str) -> Option<&'static bl_dsp::PluginSpec> {
    bl_dsp::spec(kind).or_else(|| bl_dsp::instrument_spec(kind))
}

fn plugin_name(i: &Insert) -> String {
    let installed = || bl_dsp::hosted_id(&i.kind).map(|h| h.name.to_string());
    let own = spec(&i.kind).map(|s| s.name.to_owned());
    own.or_else(installed).unwrap_or_else(|| i.kind.clone())
}

/// A setting by its id or name: its id, its name and where it starts out.
fn setting(i: &Insert, plugin: &str, want: &str) -> Result<(String, String, f64)> {
    let is = |p: &bl_dsp::ParamSpec| {
        p.id.eq_ignore_ascii_case(want) || p.name.eq_ignore_ascii_case(want)
    };
    if is(&bl_dsp::BLEND) {
        let b = &bl_dsp::BLEND;
        return Ok((b.id.into(), b.name.into(), b.default.into()));
    }
    let Some(spec) = spec(&i.kind) else {
        return Err(CommandError::Failed(format!(
            "{plugin} keeps its settings to itself: it can only be heard with and without all of it"
        )));
    };
    let found = spec.params.iter().find(|p| is(p));
    found
        .map(|p| (p.id.to_owned(), p.name.to_owned(), p.default.into()))
        .ok_or_else(|| {
            let ids: Vec<&str> = spec.params.iter().map(|p| p.id).collect();
            CommandError::Failed(format!(
                "{plugin} has no setting \"{want}\"; it has {}",
                ids.join(", ")
            ))
        })
}
