//! Automation lanes as commands (ADR-0014): giving a setting a lane,
//! drawing in it, changing and removing points, and turning it off.
//!
//! A setting is named the way it's seen: `fader`, `pan`, `mute`,
//! `send:<bus>`, `<slot>.<setting>` for an insert ("2.threshold"),
//! `instrument.<setting>` or `midi<slot>.<setting>`; or as it's stored
//! ("plugin/7@1/ratio"), which stays right when plugins move. A point is
//! `#n`, the nth in the lane, or its id.

use crate::inserts::target;
use crate::lookup::node;
use crate::mixer::switch;
use crate::registry::CommandSpec;
use crate::time::song_place;
use crate::{Args, CommandError, Outcome, Result, Workspace};
use base64::engine::general_purpose::STANDARD_NO_PAD as BASE64;
use base64::Engine as _;
use bl_dsp::automation::Travel;
use bl_dsp::BLEND;
use bl_edit::writing::cuts::{patched, split, Laid, Patch};
use bl_edit::writing::{fill, Reshape, Transition};
use bl_edit::{lanes, Division, Grid};
use bl_model::{
    find_lane, grain_quarters, spans_from_bytes, spans_to_bytes, to_grain, Insert, Lane, LanePoint,
    LaneTarget, LineShape, ProjectSnapshot, Strip, TempoMap, Written, WrittenSpan,
};
use std::sync::Arc;

/// Most points `auto.points` writes out.
const MOST_LISTED: usize = 1_000;

/// A strip and all a lane of it can be for.
struct Place {
    strip: Strip,
    path: String,
    lanes: Arc<[Lane]>,
    inserts: Vec<Insert>,
    instrument: Option<Insert>,
    midi_fx: Vec<Insert>,
}

impl Place {
    fn find(ws: &dyn Workspace, s: &ProjectSnapshot, what: &str) -> Result<Place> {
        let t = target(ws.project(), s, what)?;
        let n = match t.strip {
            Strip::Node(id) => s.find(id),
            Strip::Master => None,
        };
        Ok(Place {
            strip: t.strip,
            path: t.path,
            lanes: n.map_or_else(|| s.master_lanes.clone(), |n| n.lanes.clone()),
            inserts: t.inserts,
            instrument: n.and_then(|n| n.instrument.clone()),
            midi_fx: n.map_or_else(Vec::new, |n| n.midi_fx.clone()),
        })
    }

    fn plugins(&self) -> impl Iterator<Item = &Insert> {
        self.midi_fx
            .iter()
            .chain(&self.instrument)
            .chain(&self.inserts)
    }

    fn travel(&self, t: &LaneTarget) -> Option<Travel> {
        lanes::travel(t, self.plugins())
    }

    fn lane(&self, a: &Args, s: &ProjectSnapshot, t: &LaneTarget) -> Result<&Lane> {
        find_lane(&self.lanes, t).ok_or_else(|| {
            a.wrong(format!(
                "\"{}\" has no lane for its {}",
                self.path,
                self.name(s, t)
            ))
        })
    }

    /// A setting as people see it: "fader", "send to Hall", "Compressor
    /// Ratio".
    fn name(&self, s: &ProjectSnapshot, t: &LaneTarget) -> String {
        let plugins = self.plugins().map(|i| (i.uid.as_str(), i.kind.as_str()));
        lane_name(t, plugins, |to| Some(s.find(to)?.name.clone()))
    }

    /// The setting a word names. One of a plugin that has no lasting id yet
    /// comes with the slot it's in.
    fn setting(&self, a: &Args, s: &ProjectSnapshot, word: &str) -> Result<LaneTarget> {
        let word = word.trim();
        let lower = word.to_ascii_lowercase();
        if let Some(t) = LaneTarget::parse(&lower).or_else(|| LaneTarget::parse(word)) {
            // As stored, letters and all, when it's a plugin's.
            return Ok(LaneTarget::parse(word).unwrap_or(t));
        }
        if matches!(lower.as_str(), "volume" | "level") {
            return Ok(LaneTarget::Fader);
        }
        if lower.starts_with("send:") {
            let bus = node(s, &word["send:".len()..])?;
            return Ok(LaneTarget::Send(bus.id));
        }
        let say = || {
            a.wrong(format!(
                "a setting is fader, pan, mute, send:<bus>, or a plugin's by its slot, like 2.threshold or instrument.cutoff, not \"{word}\""
            ))
        };
        let (whose, param) = word.split_once('.').ok_or_else(say)?;
        let whose = whose.trim().to_ascii_lowercase();
        let nth = |list: &'_ [Insert], n: &str| {
            let n = n.parse::<usize>().ok()?.checked_sub(1)?;
            list.get(n).cloned()
        };
        let ins = match whose.as_str() {
            "instrument" | "inst" => self.instrument.clone(),
            w => match w.strip_prefix("midi") {
                Some(n) => nth(&self.midi_fx, n),
                None => nth(&self.inserts, w),
            },
        };
        let ins =
            ins.ok_or_else(|| a.wrong(format!("\"{}\" has no plugin at \"{whose}\"", self.path)))?;
        if ins.uid.is_empty() {
            return Err(CommandError::Failed(
                "that plugin was put in by an early Backline: take it out and put it in again to automate it".into(),
            ));
        }
        // An insert has a blend beside its plugin's settings.
        let on_insert = !whose.starts_with("inst") && !whose.starts_with("midi");
        let blend = || (on_insert && is_blend(param.trim())).then(|| BLEND.id.into());
        let named = param_named(&ins.kind, param.trim(), blend).ok_or_else(|| {
            a.wrong(format!(
                "{} has no setting \"{}\"",
                plugin_name(&ins.kind),
                param.trim()
            ))
        })?;
        Ok(LaneTarget::plugin(&ins.uid, &named))
    }
}

fn spec_of(kind: &str) -> Option<&'static bl_dsp::PluginSpec> {
    bl_dsp::spec(kind)
        .or_else(|| bl_dsp::instrument_spec(kind))
        .or_else(|| bl_dsp::midi_fx_spec(kind))
}

pub(crate) fn setting_named(kind: &str, id: &str) -> Option<&'static bl_dsp::ParamSpec> {
    spec_of(kind).and_then(|s| s.param(id)).map(|p| p.1)
}

/// A plugin's setting as people read it: "900 Hz", "4:1", "on".
pub(crate) fn setting_text(p: &'static bl_dsp::ParamSpec, v: f64) -> String {
    bl_dsp::automation::Travel::Setting(p).text(v)
}

pub(crate) fn plugin_name(kind: &str) -> String {
    match (spec_of(kind), bl_dsp::hosted_id(kind)) {
        (Some(s), _) => s.name.into(),
        (_, Some(h)) => h.name.into(),
        _ => kind.into(),
    }
}

/// What a lane is for, as people see it: "fader", "send to Hall",
/// "Compressor Ratio". `plugins` are the strip's, by lasting id and kind;
/// `bus` names a send's.
pub fn lane_name<'a>(
    t: &LaneTarget,
    mut plugins: impl Iterator<Item = (&'a str, &'a str)>,
    bus: impl Fn(bl_model::NodeId) -> Option<String>,
) -> String {
    match t {
        LaneTarget::Send(to) => match bus(*to) {
            Some(name) => format!("send to {name}"),
            None => "send to a bus that's gone".into(),
        },
        LaneTarget::Plugin { uid, param } => match plugins.find(|p| p.0 == uid) {
            None => format!("{param} (its plugin isn't here)"),
            Some((_, kind)) => plugin_setting_name(kind, param),
        },
        simple => simple.to_string(),
    }
}

/// The strip and the setting a command line moves by hand, as the `auto.*`
/// commands take them: `insert.set Vox 2 ratio 4` is `("Vox", "2.ratio")`.
/// `None` when it moves nothing a lane could.
pub fn moved_by(line: &str) -> Option<(String, String)> {
    moved_to(line).map(|(who, what, _)| (who, what))
}

/// The same with what it moves it to, as typed; without for a flip.
pub fn moved_to(line: &str) -> Option<(String, String, Option<String>)> {
    let words = crate::tokenize(line).ok()?;
    let at = |i: usize| words.get(i).map(String::as_str);
    let (setting, to) = match crate::find_command(at(0)?)?.name {
        "master.fader" => {
            let to = at(1).map(str::to_owned);
            return Some(("master".into(), "fader".into(), to));
        }
        "fader.set" => ("fader".into(), 2),
        "pan.set" => ("pan".into(), 2),
        "mute" => ("mute".into(), 2),
        "send.set" => (format!("send:{}", at(2)?), 3),
        "insert.mix" => (format!("{}.{}", at(2)?, BLEND.id), 3),
        "insert.set" => (format!("{}.{}", at(2)?, at(3)?), 4),
        "instrument.param" => (format!("instrument.{}", at(2)?), 3),
        "midifx.param" => (format!("midi{}.{}", at(2)?, at(3)?), 4),
        _ => return None,
    };
    Some((at(1)?.to_owned(), setting, at(to).map(str::to_owned)))
}

/// "Compressor Ratio"; a setting of an installed plugin by its id.
pub fn plugin_setting_name(kind: &str, param: &str) -> String {
    if param == BLEND.id {
        return format!("{} {}", plugin_name(kind), BLEND.name);
    }
    let own = spec_of(kind).and_then(|s| s.param(param));
    format!("{} {}", plugin_name(kind), own.map_or(param, |p| p.1.name))
}

/// Whether a word means an insert's blend.
fn is_blend(word: &str) -> bool {
    word.eq_ignore_ascii_case(BLEND.id) || word.eq_ignore_ascii_case(BLEND.name)
}

/// The id of a setting by its id or name. An installed plugin's settings
/// are its own business: any id is taken as it is.
fn param_named(kind: &str, want: &str, blend: impl Fn() -> Option<String>) -> Option<String> {
    let known = spec_of(kind).map_or(&[][..], |s| s.params);
    let named = |p: &&bl_dsp::ParamSpec| {
        p.id.eq_ignore_ascii_case(want) || p.name.eq_ignore_ascii_case(want)
    };
    if let Some(p) = known.iter().find(named) {
        return Some(p.id.into());
    }
    if let Some(blend) = blend() {
        return Some(blend);
    }
    let open = lanes::plugin_travel(kind, want) == Some(Travel::Share);
    (open && !want.is_empty()).then(|| want.to_owned())
}

/// A place in the song: as anywhere, or exact, in grains ("5033164800g").
fn grain(text: &str, map: &Arc<TempoMap>) -> Option<i64> {
    let text = text.trim();
    if let Some(g) = text.strip_suffix('g') {
        return g.parse().ok().filter(|g| *g >= 0);
    }
    let grid = Grid::new(Division::Quarter, map.clone());
    let at = song_place(text, &grid)?;
    Some(match grid.bar_beat_quarter(text) {
        Some(q) => to_grain(q),
        None => map.grain_at(at),
    })
}

/// A place in the song as the lanes' commands take it, in grains.
pub fn lane_place(text: &str, map: &Arc<TempoMap>) -> Option<i64> {
    grain(text, map)
}

fn place(a: &Args, text: &str, map: &Arc<TempoMap>) -> Result<i64> {
    grain(text, map).ok_or_else(|| {
        a.wrong(format!(
            "a place looks like 5.1 (bar and beat), 2.5s, 1:02.5 or a sample count, not \"{text}\""
        ))
    })
}

/// "5.1", or "5.1 +0.25" beats after one.
fn said_place(at: i64, map: &TempoMap) -> String {
    let b = map.bar_beat(grain_quarters(at));
    if b.part < 0.0005 {
        format!("{}.{}", b.bar, b.beat)
    } else {
        format!("{}.{} +{:.3}", b.bar, b.beat, b.part)
    }
}

/// A shape as typed: "fast", or "stairs8" for eight steps.
fn shape(text: &str) -> Option<(LineShape, u8)> {
    let text = text.trim();
    let name = text.trim_end_matches(|c: char| c.is_ascii_digit());
    let shape = LineShape::parse(name)?;
    let steps = &text[name.len()..];
    match (shape, steps) {
        (_, "") => Some((shape, 0)),
        (LineShape::Stairs, n) => Some((shape, n.parse().ok().filter(|n| *n > 0)?)),
        _ => None,
    }
}

fn wrong_shape(a: &Args, text: &str) -> CommandError {
    let names: Vec<&str> = LineShape::ALL.iter().map(|s| s.as_str()).collect();
    a.wrong(format!(
        "a shape is {} (stairs8 has eight steps), not \"{text}\"",
        names.join(", ")
    ))
}

fn bend(a: &Args, text: &str) -> Result<f64> {
    crate::args::parse_number(text)
        .filter(|b| (-100.0..=100.0).contains(b))
        .map(|b| b / 100.0)
        .ok_or_else(|| {
            a.wrong(format!(
                "a bend is from -100 (later) to 100 (sooner), not \"{text}\""
            ))
        })
}

fn value(a: &Args, text: &str, travel: Option<&Travel>) -> Result<f64> {
    // A lane that waits for its plugin takes the number as it is.
    let v = match travel {
        Some(t) => t.parse(text),
        None => crate::args::parse_number(text),
    };
    v.ok_or_else(|| a.wrong(format!("\"{text}\" isn't a value it can have")))
}

/// `5.1=-6`, `5.1=-6:fast`, `5.1=-6:stairs8:50`.
fn point(a: &Args, text: &str, map: &Arc<TempoMap>, travel: Option<&Travel>) -> Result<LanePoint> {
    let (at, rest) = text.split_once('=').ok_or_else(|| {
        a.wrong(format!(
            "a point looks like 5.1=-6 or 5.1=-6:fast (place, value, shape), not \"{text}\""
        ))
    })?;
    let mut parts = rest.split(':');
    let mut p = LanePoint::new(
        place(a, at, map)?,
        value(a, parts.next().unwrap_or(""), travel)?,
    );
    if let Some(s) = parts.next() {
        (p.shape, p.steps) = shape(s).ok_or_else(|| wrong_shape(a, s))?;
    }
    if let Some(b) = parts.next() {
        p.bend = bend(a, b)?;
    }
    match parts.next() {
        Some(more) => Err(a.wrong(format!("there's too much after \"{text}\": \"{more}\""))),
        None => Ok(p),
    }
}

/// The points a word names: `#2`, `#2,#5`, ids, `5.1..9.1` for those from
/// one place up to and with another, or `all`.
fn named_points(a: &Args, l: &Lane, words: &str, map: &Arc<TempoMap>) -> Result<Vec<LanePoint>> {
    if words.trim().eq_ignore_ascii_case("all") {
        return Ok(l.points.to_vec());
    }
    if let Some((from, to)) = words.split_once("..") {
        let stretch = place(a, from, map)?..=place(a, to, map)?;
        let inside = l.points.iter().filter(|p| stretch.contains(&p.at));
        let out: Vec<LanePoint> = inside.cloned().collect();
        return if out.is_empty() {
            Err(a.wrong(format!("the lane has no points in {words}")))
        } else {
            Ok(out)
        };
    }
    let mut out: Vec<LanePoint> = Vec::new();
    for w in words.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let nth = w.strip_prefix('#').and_then(|n| n.parse::<usize>().ok());
        let p = match nth.and_then(|n| n.checked_sub(1)) {
            Some(i) => l.points.get(i),
            None => l.points.iter().find(|p| p.id.0 == w),
        };
        let p = p.ok_or_else(|| {
            a.wrong(format!(
                "the lane has no point \"{w}\"; it has {}",
                l.points.len()
            ))
        })?;
        if !out.iter().any(|o| o.id == p.id) {
            out.push(p.clone());
        }
    }
    if out.is_empty() {
        return Err(a.wrong("say which points: #2, or #2,#5, or 5.1..9.1, or all"));
    }
    Ok(out)
}

fn count(n: usize) -> String {
    match n {
        1 => "1 point".into(),
        n => format!("{n} points"),
    }
}

/// The command that writes this, as `auto.write` takes it.
pub fn write_line(all: &[Written]) -> String {
    let mut line = String::from("auto.write");
    for w in all {
        let strip = match w.strip {
            Strip::Node(id) => id.to_string(),
            Strip::Master => "master".into(),
        };
        let what = crate::quote(&w.target.to_string());
        let moves = BASE64.encode(spans_to_bytes(&w.spans));
        line.extend([" ", &strip, " ", &what, " ", &moves]);
    }
    line
}

/// A stretch of a lane as `auto.paste` takes it: so long, and points that
/// count from its start, with values of the setting it goes to.
pub fn paste_word(long: i64, points: Vec<LanePoint>) -> String {
    let all = WrittenSpan {
        from: 0,
        to: long,
        points,
    };
    BASE64.encode(spans_to_bytes(&[all]))
}

fn pasted(word: &str) -> Option<(i64, Vec<LanePoint>)> {
    let spans = spans_from_bytes(&BASE64.decode(word).ok()?)?;
    let [WrittenSpan {
        from: 0,
        to,
        points,
    }] = &spans[..]
    else {
        return None;
    };
    let sound = |p: &LanePoint| p.is_finite() && (0..*to).contains(&p.at);
    let in_order = points.windows(2).all(|w| w[0].at < w[1].at);
    (in_order && !points.is_empty() && points.iter().all(sound)).then(|| {
        let points = points.iter().cloned().map(LanePoint::settled);
        (*to, points.collect())
    })
}

/// The setting's lane as it is, or its own value where it has none.
fn laid<'a>(
    ws: &dyn Workspace,
    at: &'a Place,
    target: &LaneTarget,
    travel: Travel,
    map: &'a TempoMap,
    otherwise: f64,
) -> Laid<'a> {
    let points = find_lane(&at.lanes, target).map_or(&[][..], |l| &l.points);
    let own = || bl_edit::writer::own_value(ws.project(), at.strip, target);
    let own = if points.is_empty() { own() } else { None };
    Laid::new(points, travel, own.unwrap_or(otherwise), map)
}

/// `--from` and `--to` as grains.
fn stretch(a: &Args, map: &Arc<TempoMap>) -> Result<(i64, i64)> {
    let end = |f: &str| {
        let t = a.flag(f);
        let t = t.ok_or_else(|| a.wrong("say which stretch: --from 5.1 --to 9.1"))?;
        place(a, t, map)
    };
    let (from, to) = (end("from")?, end("to")?);
    if to <= from {
        return Err(a.wrong("--to has to be after --from"));
    }
    Ok((from, to))
}

fn waits(name: &str) -> CommandError {
    CommandError::Failed(format!("{name}: the lane waits for its plugin"))
}

/// Lay a stretch of a lane in somewhere, here or in another lane, and with
/// `goes` take it out where it was.
fn lay(ws: &mut dyn Workspace, a: &Args, to_at: Option<&str>, goes: bool) -> Result<Outcome> {
    let o = on(ws, a)?;
    let map = &o.s.tempo;
    let l = o.at.lane(a, &o.s, &o.target)?;
    let (from, to) = stretch(a, map)?;
    let start = match to_at {
        Some(t) => place(a, t, map)?,
        None => to,
    };
    if l.points.is_empty() {
        return Ok(Outcome::said(format!("{}: no points", o.name)));
    }
    let travel = o.at.travel(&o.target).ok_or_else(|| waits(&o.name))?;
    let there = match a.flag("on") {
        Some(t) => Place::find(ws, &o.s, t)?,
        None => Place::find(ws, &o.s, a.at(0))?,
    };
    let target = match (a.flag("for"), a.flag("on")) {
        (Some(w), _) => there.setting(a, &o.s, w)?,
        // The one of the same name there: another track's plugins aren't
        // these.
        (None, Some(_)) => there.setting(a, &o.s, a.at(1))?,
        (None, None) => o.target.clone(),
    };
    let name = format!("\"{}\" {}", there.path, there.name(&o.s, &target));
    let law = there.travel(&target).ok_or_else(|| waits(&name))?;
    let source = laid(ws, &o.at, &o.target, travel, map, 0.0);
    let new = Patch {
        from: start,
        to: start + (to - from),
        of: Some((&source, from, to)),
        by_time: false,
    };
    let gone = Patch {
        from,
        to,
        of: None,
        by_time: false,
    };
    let same = there.strip == o.at.strip && target == o.target;
    let mut all = Vec::new();
    let mut write = |strip, target: &LaneTarget, lane: &Laid, patches: &[Patch]| {
        let spans = patched(lane, patches);
        if !spans.is_empty() {
            let target = target.clone();
            all.push(Written {
                strip,
                target,
                spans,
            });
        }
    };
    if same {
        let patches = if goes { &[gone, new][..] } else { &[new] };
        if start != from {
            write(o.at.strip, &o.target, &source, patches);
        }
    } else {
        if goes {
            write(o.at.strip, &o.target, &source, &[gone]);
        }
        let lane = laid(ws, &there, &target, law, map, source.value_for(from, &law));
        write(there.strip, &target, &lane, &[new]);
    }
    if all.is_empty() {
        return Ok(Outcome::said(format!("{}: nothing to change", o.name)));
    }
    ws.project_mut().write_lanes(&all)?;
    let did = if goes { "moved" } else { "copied" };
    let whose = if same {
        String::new()
    } else {
        format!(" of {name}")
    };
    Ok(Outcome::changed(format!(
        "{}: {} to {} {did} to {}{whose}",
        o.name,
        said_place(from, map),
        said_place(to, map),
        said_place(start, map)
    )))
}

const STRIP_AND_SETTING: &str = "say whose lane it is and for what, like: Vox fader";

/// What every lane command starts with.
struct On {
    s: ProjectSnapshot,
    at: Place,
    target: LaneTarget,
    name: String,
}

/// The same for a lane that may be new: a plugin from before they had
/// lasting ids gets one, so the lane can find it.
fn on_new(ws: &mut dyn Workspace, a: &Args) -> Result<On> {
    let s = ws.project().snapshot();
    let at = Place::find(ws, &s, a.at(0))?;
    if at.inserts.iter().any(|i| i.uid.is_empty()) {
        ws.project_mut().next_edit_is_setup();
        ws.project_mut().set_inserts(at.strip, &at.inserts)?;
    }
    on(ws, a)
}

fn on(ws: &dyn Workspace, a: &Args) -> Result<On> {
    let s = ws.project().snapshot();
    let at = Place::find(ws, &s, a.at(0))?;
    let word = a.get(1).ok_or_else(|| a.wrong(STRIP_AND_SETTING))?;
    let target = at.setting(a, &s, word)?;
    let name = format!("\"{}\" {}", at.path, at.name(&s, &target));
    Ok(On {
        s,
        at,
        target,
        name,
    })
}

/// One point or a few: where, its value, its shape.
fn described(p: &LanePoint, map: &TempoMap, travel: Option<&Travel>) -> String {
    let v = travel.map_or_else(|| p.value.to_string(), |t| t.text(p.value));
    let steps = match p.steps {
        0 => String::new(),
        n => n.to_string(),
    };
    let bend = match (p.bend * 100.0).round() as i64 {
        0 => String::new(),
        b => format!(" bent {b}"),
    };
    let part = p.part.map_or_else(String::new, |[a, b]| {
        format!(" from {:.0}% to {:.0}% of it", a * 100.0, b * 100.0)
    });
    let shape = p.shape.as_str();
    format!("{} {v} {shape}{steps}{bend}{part}", said_place(p.at, map))
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "auto.list",
        aliases: &[],
        usage: "auto.list <track|master>",
        summary: "List a track's automation lanes: which setting each moves, and how many points it has.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let at = Place::find(ws, &s, a.at(0))?;
            if at.lanes.is_empty() {
                return Ok(Outcome::said(format!("\"{}\" has no automation", at.path)));
            }
            let line = |l: &Lane| {
                let off = if l.off { "  (off)" } else { "" };
                let waits = match at.travel(&l.target) {
                    None => "  (waiting for its plugin)",
                    Some(_) => "",
                };
                format!("{}  {}{off}{waits}", at.name(&s, &l.target), count(l.points.len()))
            };
            let all: Vec<String> = at.lanes.iter().map(line).collect();
            Ok(Outcome::said(all.join("\n")))
        },
    },
    CommandSpec {
        name: "auto.points",
        aliases: &[],
        usage: "auto.points <track|master> <setting>",
        summary: "List the points of a lane: where each is, its value, and the shape of the line to the next.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let o = on(ws, a)?;
            let l = o.at.lane(a, &o.s, &o.target)?;
            if l.points.is_empty() {
                return Ok(Outcome::said(format!("{}: no points yet", o.name)));
            }
            let travel = o.at.travel(&o.target);
            let mut out: Vec<String> = l
                .points
                .iter()
                .take(MOST_LISTED)
                .enumerate()
                .map(|(i, p)| format!("#{}  {}", i + 1, described(p, &o.s.tempo, travel.as_ref())))
                .collect();
            if l.points.len() > MOST_LISTED {
                out.push(format!("… and {} more", l.points.len() - MOST_LISTED));
            }
            Ok(Outcome::said(out.join("\n")))
        },
    },
    CommandSpec {
        name: "auto.add",
        aliases: &["lane.add"],
        usage: "auto.add <track|master> <setting>",
        summary: "Give a setting an automation lane, empty until you draw in it. A setting is fader, pan, mute, send:<bus>, 2.threshold (slot 2's) or instrument.cutoff.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let o = on_new(ws, a)?;
            if ws.project_mut().add_lane(o.at.strip, &o.target)? {
                Ok(Outcome::changed(format!("{} has a lane", o.name)))
            } else {
                Ok(Outcome::said(format!("{} has a lane already", o.name)))
            }
        },
    },
    CommandSpec {
        name: "auto.draw",
        aliases: &["auto.point.add"],
        usage: "auto.draw <track|master> <setting> <place=value[:shape[:bend]],…> [--from <place> --to <place>]",
        summary: "Put points in a lane, e.g. auto.draw Vox fader 5.1=-6,9.1=0:fast. The shape is that of the line to the next point: linear, fast, slow, s-curve, hold or stairs (stairs8 has eight steps), bent from -100 to 100. With --from and --to, what was drawn between them goes first.",
        positional: (2, 60),
        flags: &[("from", true), ("to", true)],
        run: |ws, a, _| {
            let o = on_new(ws, a)?;
            let travel = o.at.travel(&o.target);
            let map = &o.s.tempo;
            let mut points = Vec::new();
            for i in 2..a.count() {
                for w in a.at(i).split(',').filter(|w| !w.trim().is_empty()) {
                    points.push(point(a, w, map, travel.as_ref())?);
                }
            }
            let end = |f: &str| a.flag(f).map(|t| place(a, t, map)).transpose();
            let stretch = match (end("from")?, end("to")?) {
                (None, None) => None,
                (Some(x), Some(y)) if x <= y => Some((x, y)),
                (Some(_), Some(_)) => return Err(a.wrong("--to has to be after --from")),
                _ => return Err(a.wrong("give both --from and --to, or neither")),
            };
            if points.is_empty() && stretch.is_none() {
                return Err(a.wrong("say which points, like 5.1=-6"));
            }
            let p = ws.project_mut();
            let before = o.at.lanes.iter().find(|l| l.target == o.target);
            let ids = match stretch {
                Some(s) => p.draw_lane(o.at.strip, &o.target, s, &points)?,
                None => p.add_lane_points(o.at.strip, &o.target, &points)?,
            };
            if ids.is_empty() && before.is_none_or(|l| l.points.is_empty()) {
                return Ok(Outcome::said(format!("{}: nothing there", o.name)));
            }
            Ok(Outcome::changed(match (&points[..], stretch) {
                ([], Some((x, y))) => format!(
                    "{}: cleared from {} to {}",
                    o.name,
                    said_place(x, map),
                    said_place(y, map)
                ),
                ([one], _) => format!("{}: {}", o.name, described(one, map, travel.as_ref())),
                (many, _) => format!("{}: {} drawn", o.name, count(many.len())),
            }))
        },
    },
    CommandSpec {
        name: "auto.point",
        aliases: &["auto.point.set"],
        usage: "auto.point <track|master> <setting> <#n|place..place|all>[,…] [--at <place>] [--value <value>] [--shape <shape>] [--bend <-100..100>]",
        summary: "Change points of a lane: move one, or give one or more a value, a shape (linear, fast, slow, s-curve, hold, stairs) or a bend. One moved onto another takes its place.",
        positional: (3, 3),
        flags: &[("at", true), ("value", true), ("shape", true), ("bend", true)],
        run: |ws, a, _| {
            let o = on(ws, a)?;
            let travel = o.at.travel(&o.target);
            let mut points = named_points(a, o.at.lane(a, &o.s, &o.target)?, a.at(2), &o.s.tempo)?;
            let was = points.clone();
            if let Some(t) = a.flag("at") {
                let to = place(a, t, &o.s.tempo)?;
                match &mut points[..] {
                    [one] => one.at = to,
                    _ => return Err(a.wrong("only one point at a time can go to a place")),
                }
            }
            if let Some(t) = a.flag("value") {
                let v = value(a, t, travel.as_ref())?;
                points.iter_mut().for_each(|p| p.value = v);
            }
            if let Some(t) = a.flag("shape") {
                let (shape, steps) = shape(t).ok_or_else(|| wrong_shape(a, t))?;
                for p in &mut points {
                    (p.shape, p.steps, p.part) = (shape, steps, None);
                }
            }
            if let Some(t) = a.flag("bend") {
                let b = bend(a, t)?;
                points.iter_mut().for_each(|p| (p.bend, p.part) = (b, None));
            }
            if points == was {
                return Ok(Outcome::said(format!("{}: nothing to change", o.name)));
            }
            ws.project_mut().edit_lane_points(o.at.strip, &o.target, &points)?;
            Ok(Outcome::changed(match &points[..] {
                [one] => format!("{}: {}", o.name, described(one, &o.s.tempo, travel.as_ref())),
                many => format!("{}: {} changed", o.name, count(many.len())),
            }))
        },
    },
    CommandSpec {
        name: "auto.point.remove",
        aliases: &["auto.erase"],
        usage: "auto.point.remove <track|master> <setting> <#n|place..place|all>[,…]",
        summary: "Take points out of a lane. The lane stays.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let o = on(ws, a)?;
            let l = o.at.lane(a, &o.s, &o.target)?;
            if l.points.is_empty() {
                return Ok(Outcome::said(format!("{}: no points", o.name)));
            }
            let ids: Vec<_> = named_points(a, l, a.at(2), &o.s.tempo)?.into_iter().map(|p| p.id).collect();
            let gone = ws.project_mut().remove_lane_points(o.at.strip, &o.target, &ids)?;
            Ok(Outcome::changed(format!("{}: {} removed", o.name, count(gone))))
        },
    },
    CommandSpec {
        name: "auto.transform",
        aliases: &["auto.shape"],
        usage: "auto.transform <track|master> <setting> <#n|place..place|all>[,…] [--offset <percent>] [--tilt <percent>] [--scale <percent> [--around <value>]]",
        summary: "Push points of a lane up or down (offset), lower the first and raise the last (tilt), or make what they do larger or smaller (scale, 100 as it is) around a value, or around their middle. In percent of the control's travel, as a hand would move it.",
        positional: (3, 3),
        flags: &[("offset", true), ("tilt", true), ("scale", true), ("around", true)],
        run: |ws, a, _| {
            let o = on(ws, a)?;
            let map = &o.s.tempo;
            let travel = o.at.travel(&o.target).ok_or_else(|| {
                CommandError::Failed(format!("{}: the lane waits for its plugin", o.name))
            })?;
            let mut points = named_points(a, o.at.lane(a, &o.s, &o.target)?, a.at(2), map)?;
            points.sort_by_key(|p| p.at);
            let percent = |f: &str, most: f64| match a.flag(f) {
                None => Ok(None),
                Some(t) => crate::args::parse_number(t.trim_end_matches('%'))
                    .filter(|v| v.abs() <= most)
                    .map(|v| Some(v / 100.0))
                    .ok_or_else(|| a.wrong(format!("--{f} is from -{most} to {most} percent, not \"{t}\""))),
            };
            let mut by = Reshape::default();
            if let Some(v) = percent("offset", 100.0)? {
                by.offset = v;
            }
            if let Some(v) = percent("tilt", 100.0)? {
                by.tilt = v;
            }
            if let Some(v) = percent("scale", 10_000.0)? {
                let all = || points.iter().map(|p| travel.to_pos(p.value));
                by.scale = v;
                by.around = match a.flag("around") {
                    Some(t) => travel.to_pos(value(a, t, Some(&travel))?),
                    None => 0.5 * (all().fold(1.0, f64::min) + all().fold(0.0, f64::max)),
                };
            }
            let was = points.clone();
            by.apply(&mut points, travel, map);
            points.retain(|p| !was.iter().any(|w| w.id == p.id && w.value == p.value));
            if points.is_empty() {
                return Ok(Outcome::said(format!("{}: nothing to change", o.name)));
            }
            ws.project_mut().edit_lane_points(o.at.strip, &o.target, &points)?;
            Ok(Outcome::changed(format!("{}: {} changed", o.name, count(points.len()))))
        },
    },
    CommandSpec {
        name: "auto.fill",
        aliases: &[],
        usage: "auto.fill <track|master> <setting> <value> … --from <place> [--to <place>] [--shape <shape>] [--over <beats>]",
        summary: "Set a stretch of a lane to one value, of one setting or many at once. It gets there and back inside the stretch, over a tenth of a second or as many beats as you say, by a shape (hold jumps). Without --to it goes to each lane's next point.",
        positional: (3, crate::MAX_FILLED_WORDS),
        flags: &[("from", true), ("to", true), ("shape", true), ("over", true)],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let map = &s.tempo;
            let end = |f: &str| a.flag(f).map(|t| place(a, t, map)).transpose();
            let from = end("from")?.ok_or_else(|| a.wrong("say where: --from 5.1 --to 9.1"))?;
            let to = end("to")?;
            if to.is_some_and(|t| t <= from) {
                return Err(a.wrong("--to has to be after --from"));
            }
            let mut by = Transition::quick(from, map);
            if let Some(t) = a.flag("over") {
                let beats = crate::args::parse_number(t).filter(|b| (0.0..=10_000.0).contains(b));
                by.over = to_grain(beats.ok_or_else(|| a.wrong("--over is a number of beats"))?);
            }
            if let Some(t) = a.flag("shape") {
                (by.shape, by.steps) = shape(t).ok_or_else(|| wrong_shape(a, t))?;
            }
            let mut all: Vec<Written> = Vec::new();
            let mut names = Vec::new();
            for i in (0..a.count()).step_by(3) {
                let at = Place::find(ws, &s, a.at(i))?;
                let what = a.get(i + 1).ok_or_else(|| a.wrong(STRIP_AND_SETTING))?;
                let target = at.setting(a, &s, what)?;
                let name = format!("\"{}\" {}", at.path, at.name(&s, &target));
                let travel = at.travel(&target).ok_or_else(|| {
                    CommandError::Failed(format!("{name}: the lane waits for its plugin"))
                })?;
                let v = a.get(i + 2).ok_or_else(|| a.wrong("say what value each gets"))?;
                let v = value(a, v, Some(&travel))?;
                if all.iter().any(|w| w.strip == at.strip && w.target == target) {
                    return Err(a.wrong(format!("{name} is there twice")));
                }
                let points = find_lane(&at.lanes, &target).map_or(&[][..], |l| &l.points);
                let own = bl_edit::writer::own_value(ws.project(), at.strip, &target).unwrap_or(v);
                let span = fill(points, travel, own, (from, to), v, by, map);
                names.push(format!("{name} {}", travel.text(v)));
                all.push(Written { strip: at.strip, target, spans: vec![span] });
            }
            ws.project_mut().write_lanes(&all)?;
            let place = match to {
                Some(to) => format!("from {} to {}", said_place(from, map), said_place(to, map)),
                None => format!("from {}", said_place(from, map)),
            };
            Ok(Outcome::changed(match &names[..] {
                [one] => format!("{one} {place}"),
                many => format!("{} settings written {place}", many.len()),
            }))
        },
    },
    CommandSpec {
        name: "auto.split",
        aliases: &[],
        usage: "auto.split <track|master> <setting> <place>[,<place>…]",
        summary: "Put a point in a lane where its line already is. Nothing you hear changes until you move it; a curve becomes the two parts of that curve.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let o = on(ws, a)?;
            let map = &o.s.tempo;
            o.at.lane(a, &o.s, &o.target)?;
            let travel = o.at.travel(&o.target).ok_or_else(|| waits(&o.name))?;
            let mut places = Vec::new();
            for w in a.at(2).split(',').filter(|w| !w.trim().is_empty()) {
                places.push(place(a, w, map)?);
            }
            if places.is_empty() {
                return Err(a.wrong("say where, like 5.1"));
            }
            let lane = laid(ws, &o.at, &o.target, travel, map, travel.from_pos(0.0));
            let spans = split(&lane, &places);
            if spans.is_empty() {
                return Ok(Outcome::said(format!("{}: there's a point there already", o.name)));
            }
            let (strip, target) = (o.at.strip, o.target.clone());
            ws.project_mut().write_lanes(&[Written { strip, target, spans }])?;
            Ok(Outcome::changed(match &places[..] {
                [one] => format!("{}: split at {}", o.name, said_place(*one, map)),
                many => format!("{}: split at {} places", o.name, many.len()),
            }))
        },
    },
    CommandSpec {
        name: "auto.cut",
        aliases: &["auto.clear"],
        usage: "auto.cut <track|master> <setting> --from <place> --to <place>",
        summary: "Take a stretch out of a lane: the line goes straight across, and what's before and after stays. In a window it goes to the clipboard, to paste with auto.paste.",
        positional: (2, 2),
        flags: &[("from", true), ("to", true)],
        run: |ws, a, _| {
            let o = on(ws, a)?;
            let map = &o.s.tempo;
            let (from, to) = stretch(a, map)?;
            o.at.lane(a, &o.s, &o.target)?;
            let travel = o.at.travel(&o.target).ok_or_else(|| waits(&o.name))?;
            let lane = laid(ws, &o.at, &o.target, travel, map, 0.0);
            let spans = patched(&lane, &[Patch { from, to, of: None, by_time: false }]);
            if spans.is_empty() {
                return Ok(Outcome::said(format!("{}: no points there", o.name)));
            }
            let (strip, target) = (o.at.strip, o.target.clone());
            ws.project_mut().write_lanes(&[Written { strip, target, spans }])?;
            let (x, y) = (said_place(from, map), said_place(to, map));
            Ok(Outcome::changed(format!("{}: cut from {x} to {y}", o.name)))
        },
    },
    CommandSpec {
        name: "auto.copy",
        aliases: &[],
        usage: "auto.copy <track|master> <setting> --from <place> --to <place> --at <place> [--on <track|master>] [--for <setting>]",
        summary: "Lay a stretch of a lane in somewhere else too: along the song, on another track, or for another setting, where a value keeps its place along the control's travel. What was there under it goes; what's around it stays. In a window, without --at, it goes to the clipboard.",
        positional: (2, 2),
        flags: &[("from", true), ("to", true), ("at", true), ("on", true), ("for", true)],
        run: |ws, a, _| {
            let at = a.flag("at").ok_or_else(|| a.wrong("say where to: --at 13.1"))?.to_owned();
            lay(ws, a, Some(&at), false)
        },
    },
    CommandSpec {
        name: "auto.move",
        aliases: &[],
        usage: "auto.move <track|master> <setting> --from <place> --to <place> --at <place> [--on <track|master>] [--for <setting>]",
        summary: "Move a stretch of a lane, points and shapes and all: along the song, to another track, or to another setting. Where it was, the line goes straight across.",
        positional: (2, 2),
        flags: &[("from", true), ("to", true), ("at", true), ("on", true), ("for", true)],
        run: |ws, a, _| {
            let at = a.flag("at").ok_or_else(|| a.wrong("say where to: --at 13.1"))?.to_owned();
            lay(ws, a, Some(&at), true)
        },
    },
    CommandSpec {
        name: "auto.duplicate",
        aliases: &["auto.dup"],
        usage: "auto.duplicate <track|master> <setting> --from <place> --to <place>",
        summary: "Copy a stretch of a lane to right after itself.",
        positional: (2, 2),
        flags: &[("from", true), ("to", true)],
        run: |ws, a, _| lay(ws, a, None, false),
    },
    CommandSpec {
        name: "auto.paste",
        aliases: &[],
        usage: "auto.paste <track|master> <setting> <what> --at <place>",
        summary: "Lay in a stretch of a lane that was cut or copied. In a window it's what's on the clipboard, and it goes where the edit cursor is.",
        positional: (3, 3),
        flags: &[("at", true)],
        run: |ws, a, _| {
            let o = on_new(ws, a)?;
            let map = &o.s.tempo;
            let start = a.flag("at").ok_or_else(|| a.wrong("say where: --at 13.1"))?;
            let start = place(a, start, map)?;
            let travel = o.at.travel(&o.target).ok_or_else(|| waits(&o.name))?;
            let (long, points) =
                pasted(a.at(2)).ok_or_else(|| a.wrong("that isn't automation Backline copied"))?;
            let new = Laid::new(&points, travel, 0.0, map);
            let lane = laid(ws, &o.at, &o.target, travel, map, new.value_for(0, &travel));
            let to = start.saturating_add(long);
            let patch = Patch { from: start, to, of: Some((&new, 0, long)), by_time: false };
            let spans = patched(&lane, &[patch]);
            if spans.is_empty() {
                return Ok(Outcome::said(format!("{}: it's that already", o.name)));
            }
            let (strip, target) = (o.at.strip, o.target.clone());
            ws.project_mut().write_lanes(&[Written { strip, target, spans }])?;
            Ok(Outcome::changed(format!("{}: pasted at {}", o.name, said_place(start, map))))
        },
    },
    CommandSpec {
        name: "auto.write",
        aliases: &[],
        usage: "auto.write <track|master> <setting> <moves> …",
        summary: "Moves you made on controls while the song played, as Backline keeps them in a song's log. Backline writes this one itself.",
        positional: (3, crate::MAX_WRITTEN_WORDS),
        flags: &[],
        run: |ws, a, _| {
            let s = ws.project().snapshot();
            let mut all = Vec::new();
            let mut names = Vec::new();
            for i in (0..a.count()).step_by(3) {
                let at = Place::find(ws, &s, a.at(i))?;
                let what = a.get(i + 1).ok_or_else(|| a.wrong(STRIP_AND_SETTING))?;
                let target = at.setting(a, &s, what)?;
                let bytes = a.get(i + 2).and_then(|w| BASE64.decode(w).ok());
                let spans = bytes
                    .and_then(|b| spans_from_bytes(&b))
                    .ok_or_else(|| a.wrong("those aren't moves Backline wrote"))?;
                names.push(format!("\"{}\" {}", at.path, at.name(&s, &target)));
                all.push(Written { strip: at.strip, target, spans });
            }
            ws.project_mut().write_lanes(&all)?;
            Ok(Outcome::changed(match &names[..] {
                [one] => format!("wrote {one}"),
                [one, two] => format!("wrote {one} and {two}"),
                [one, more @ ..] => format!("wrote {one} and {} more", more.len()),
                [] => return Err(a.wrong(STRIP_AND_SETTING)),
            }))
        },
    },
    CommandSpec {
        name: "auto.remove",
        aliases: &["lane.remove"],
        usage: "auto.remove <track|master> <setting>",
        summary: "Take a lane away, points and all. The setting stays at its own value.",
        positional: (2, 2),
        flags: &[],
        run: |ws, a, _| {
            let o = on(ws, a)?;
            o.at.lane(a, &o.s, &o.target)?;
            ws.project_mut().remove_lane(o.at.strip, &o.target)?;
            Ok(Outcome::changed(format!("{}: lane removed", o.name)))
        },
    },
    CommandSpec {
        name: "auto.on",
        aliases: &["lane.on"],
        usage: "auto.on <track|master> <setting> [on|off]",
        summary: "Turn a lane off, so the setting stays at its own value, or on again. With neither it flips. The points are kept.",
        positional: (2, 3),
        flags: &[],
        run: |ws, a, _| {
            let o = on(ws, a)?;
            let was = o.at.lane(a, &o.s, &o.target)?.off;
            let off = !switch(a, 2, !was)?;
            if off == was {
                let state = if off { "off" } else { "on" };
                return Ok(Outcome::said(format!("{}: its lane is {state} already", o.name)));
            }
            ws.project_mut().set_lane_off(o.at.strip, &o.target, off)?;
            Ok(Outcome::changed(format!("{}: lane {}", o.name, if off { "off" } else { "on" })))
        },
    },
    CommandSpec {
        name: "auto.value",
        aliases: &[],
        usage: "auto.value <track|master> <setting> <place>",
        summary: "Say what a lane makes of its setting at a place in the song.",
        positional: (3, 3),
        flags: &[],
        run: |ws, a, _| {
            let o = on(ws, a)?;
            let l = o.at.lane(a, &o.s, &o.target)?;
            let at = place(a, a.at(2), &o.s.tempo)?;
            let travel = o.at.travel(&o.target).ok_or_else(|| {
                CommandError::Failed(format!("{}: the lane waits for its plugin", o.name))
            })?;
            let Some(c) = lanes::curve(&l.points, travel, &o.s.tempo) else {
                return Ok(Outcome::said(format!("{}: no points yet", o.name)));
            };
            let v = c.value(o.s.tempo.frame(grain_quarters(at)), &mut 0);
            Ok(Outcome::said(travel.text(v)))
        },
    },
];

#[cfg(test)]
mod tests;
