//! What the page draws: the song flattened into rows, with ids as strings
//! (a CRDT peer id is 64 bits; JavaScript numbers hold 53).

use bl_assets::flaws::Flaws;
use bl_model::Project;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
pub struct SongView {
    /// Recordings that were too loud somewhere or miss something, by asset.
    #[serde(skip)]
    pub flaws: std::collections::HashMap<String, Flaws>,
    pub title: String,
    /// Where the tempo and meter change; `tempo_bpm` and `meter` are what
    /// the song starts in. Shared with the model.
    #[serde(skip)]
    pub tempo: std::sync::Arc<bl_model::TempoMap>,
    pub tempo_bpm: f64,
    /// The song's sections, in order. Shared with the model.
    #[serde(skip)]
    pub sections: Arc<[bl_model::Section]>,
    pub sample_rate: u32,
    /// "4/4"
    pub meter: String,
    /// "" when no key is set
    pub key: String,
    /// off | recording | always
    pub click: &'static str,
    pub click_level_db: f64,
    pub count_in_bars: u8,
    /// What plays round and round, and where recording punches in and out:
    /// from and to in samples, and whether it's on.
    pub cycle: Option<(i64, i64, bool)>,
    pub punch: Option<(i64, i64, bool)>,
    pub pre_roll_bars: u8,
    pub post_roll_bars: u8,
    pub master_mono: bool,
    pub master_fader_db: f64,
    /// The master as a strip, for what shows inserts and lanes. Its id is
    /// "master", which no track's is.
    pub master: NodeView,
    /// The master's loudness target, integrated LUFS.
    pub loudness_target: f64,
    pub nodes: Vec<NodeView>,
    pub versions: Vec<VersionView>,
    /// The song's Alternates, itself ("Main") first; none while it isn't in
    /// a folder.
    pub alternates: Vec<AlternateView>,
    pub stream_safe: bool,
    /// Scale lock (M4): typed and drawn notes snap to it.
    pub scale_lock: Option<bl_model::ScaleLock>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeView {
    pub id: String,
    pub kind: &'static str,
    pub name: String,
    pub path: String,
    /// What a command line calls it ([`bl_commands::lookup::called`]): the
    /// path is for reading, and two tracks can have the same.
    pub called: String,
    pub depth: usize,
    pub fader_db: f64,
    pub pan: f64,
    pub mute: bool,
    pub solo: bool,
    pub mono: bool,
    pub armed: bool,
    /// Its own monitor switch, and whether that of every stack above it is
    /// on too: only then is it heard while it records.
    pub monitor: bool,
    pub monitored: bool,
    /// Its own on/off switch, and whether it plays (it and every stack
    /// above it on); off tracks are dimmed (§2m).
    pub active: bool,
    /// Its meter reads before the fader.
    pub meter_pre: bool,
    pub on: bool,
    /// 0 not frozen, 1 frozen (plays its freeze), 2 frozen but edited
    /// since (plays live until frozen again).
    pub frozen: u8,
    /// Hidden by itself, and whether it's away: it or a stack above it is.
    pub hidden: bool,
    pub away: bool,
    /// A bus: a summing stack or an aux track (sends and outputs can go here).
    pub is_bus: bool,
    /// Where it listens, as shown ("In 1-2", "No input").
    pub input: String,
    /// Where it goes: None for Main, or the bus id; `output_name` as shown.
    pub output: Option<String>,
    pub output_name: String,
    pub sends: Vec<SendView>,
    pub inserts: Vec<InsertView>,
    /// An instrument track's instrument and MIDI FX (M4).
    pub instrument: Option<InsertView>,
    pub midi_fx: Vec<InsertView>,
    pub clips: Vec<ClipView>,
    /// Where its audio clips overlap: the crossfades at the joins.
    pub crossfades: Vec<CrossfadeView>,
    /// Its takes, oldest first: the model's own list, shared.
    #[serde(skip)]
    pub takes: std::sync::Arc<[bl_model::Take]>,
    /// Which stretches of its takes play on it, in time order.
    #[serde(skip)]
    pub comp: Vec<CompPart>,
    /// The take heard in place of what's on it.
    #[serde(skip)]
    pub listening: Option<bl_model::TakeId>,
    /// Its automation lanes.
    pub lanes: Vec<crate::lanes::LaneView>,
}

impl NodeView {
    /// The master, as a strip.
    fn master(snap: &bl_model::ProjectSnapshot, inserts: impl Iterator<Item = InsertView>) -> Self {
        let master = NodeView {
            id: MASTER.into(),
            kind: "master",
            name: "Master".into(),
            path: "master".into(),
            called: "master".into(),
            depth: 0,
            fader_db: snap.settings.master_fader_db,
            pan: 0.0,
            mute: false,
            solo: false,
            mono: snap.settings.master_mono,
            armed: false,
            monitor: true,
            monitored: true,
            active: true,
            meter_pre: false,
            on: true,
            frozen: 0,
            hidden: false,
            away: false,
            is_bus: false,
            input: String::new(),
            output: None,
            output_name: String::new(),
            sends: Vec::new(),
            inserts: inserts.collect(),
            instrument: None,
            midi_fx: Vec::new(),
            clips: Vec::new(),
            crossfades: Vec::new(),
            takes: Default::default(),
            comp: Vec::new(),
            listening: None,
            lanes: Vec::new(),
        };
        master.with_lanes(&snap.master_lanes)
    }
}

/// The master strip's id: no node's looks like it.
pub const MASTER: &str = "\u{0}master";

/// A stretch of a take that plays on its track.
#[derive(Debug, Clone, PartialEq)]
pub struct CompPart {
    pub take: bl_model::TakeId,
    pub from: i64,
    pub to: i64,
}

/// What of its takes a track plays.
fn comp(n: &bl_model::NodeSnapshot, playing: &bl_model::Layout) -> Vec<CompPart> {
    if n.takes.is_empty() {
        return Vec::new();
    }
    let from: std::collections::HashMap<&bl_model::ClipId, &bl_model::TakeId> = n
        .clips
        .iter()
        .filter_map(|c| Some((&c.id, c.from_take.as_ref()?)))
        .collect();
    let part = |p: &bl_model::Piece| {
        Some(CompPart {
            take: (*from.get(&p.clip)?).clone(),
            from: p.start,
            to: p.end,
        })
    };
    playing.pieces.iter().filter_map(part).collect()
}

/// Where its clips meet.
fn joins(playing: &bl_model::Layout) -> Vec<CrossfadeView> {
    let pairs = playing.pieces.windows(2).zip(&playing.crossfades);
    let meet = pairs.filter(|(p, _)| p[0].end == p[1].start && p[0].clip != p[1].clip);
    let join = |(p, x): (&[bl_model::Piece], &Option<bl_model::Crossfade>)| CrossfadeView {
        out_clip: p[0].clip.0.clone(),
        in_clip: p[1].clip.0.clone(),
        at: p[1].start,
        start: x.as_ref().map_or(p[1].start, |x| x.start),
        length: x.as_ref().map_or(0, |x| x.length),
        shape: x.as_ref().map_or("convex", |x| x.shape.as_str()),
    };
    meet.map(join).collect()
}

/// Its clips, each with the joins at its ends.
fn joined(n: &bl_model::NodeSnapshot, crossfades: &[CrossfadeView]) -> Vec<ClipView> {
    let mut clips: Vec<ClipView> = n.clips.iter().map(ClipView::of).collect();
    if crossfades.is_empty() {
        return clips;
    }
    let ids = n.clips.iter().map(|c| c.id.0.as_str());
    let at: HashMap<&str, usize> = ids.zip(0..).collect();
    for x in crossfades {
        let x = Arc::new(x.clone());
        for (end, id) in [&x.in_clip, &x.out_clip].into_iter().enumerate() {
            if let Some(c) = at.get(id.as_str()).and_then(|k| clips.get_mut(*k)) {
                c.joins[end].get_or_insert_with(|| x.clone());
            }
        }
    }
    clips
}

/// How a track's clips play: a muted one hides nothing.
fn playing(n: &bl_model::NodeSnapshot, rate: u32) -> bl_model::Layout {
    if n.clips.iter().any(|c| c.muted) {
        let heard: Vec<_> = n.clips.iter().filter(|c| !c.muted).cloned().collect();
        return bl_model::layout(&heard, rate);
    }
    bl_model::layout(&n.clips, rate)
}

/// One insert slot: the plugin, whether it's bypassed, and its settings
/// with their ranges (empty when Backline doesn't know the plugin).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InsertView {
    /// Its own lasting id ("" for one from an early Backline).
    pub uid: String,
    pub kind: String,
    /// As shown ("Compressor"); the kind itself when unknown.
    pub name: String,
    pub known: bool,
    pub generator: bool,
    pub bypass: bool,
    pub gain_match: bool,
    pub delta: bool,
    /// How much of it is heard beside what goes in, if it's an insert.
    pub blend: ParamView,
    pub params: Vec<ParamView>,
    /// Listens to a sidechain key (a compressor or gate).
    pub keyed: bool,
    /// The track it's keyed from (node id), if any.
    pub sidechain: Option<String>,
    /// Backline runs it, so modulators can move its knobs.
    pub can_modulate: bool,
    pub modulators: Vec<ModulatorView>,
}

/// A modulator on a plugin: its own settings, and the plugin's settings it
/// moves.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModulatorView {
    pub kind: String,
    /// As shown ("LFO"); the kind itself when unknown.
    pub name: String,
    pub known: bool,
    pub on: bool,
    pub params: Vec<ParamView>,
    pub targets: Vec<ModTargetView>,
}

/// A setting a modulator moves, by a share of its travel (-1..=1).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModTargetView {
    pub id: String,
    pub name: String,
    pub depth: f64,
}

impl ModulatorView {
    fn of(m: &bl_model::Modulator, plugin: &bl_dsp::PluginSpec) -> Self {
        let spec = bl_dsp::modulator_spec(&m.kind);
        ModulatorView {
            kind: m.kind.clone(),
            name: spec.map_or(m.kind.as_str(), |s| s.name).to_owned(),
            known: spec.is_some(),
            on: m.on,
            params: spec.map_or_else(Vec::new, |s| param_views(s, |id| m.param(id))),
            targets: m
                .targets
                .iter()
                .map(|(id, depth)| ModTargetView {
                    id: id.clone(),
                    name: match plugin.param(id) {
                        Some((_, p)) => p.name,
                        None if *id == bl_dsp::BLEND.id => bl_dsp::BLEND.name,
                        None => id.as_str(),
                    }
                    .to_owned(),
                    depth: *depth,
                })
                .collect(),
        }
    }

    /// It swings either side of the knob (an LFO set both ways), rather
    /// than away from it one way.
    pub fn both_ways(&self) -> bool {
        self.params.iter().any(|p| p.id == "way" && p.value < 0.5)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParamView {
    pub id: &'static str,
    pub name: &'static str,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub unit: &'static str,
    /// linear | log | switch | choice
    pub law: &'static str,
    pub choices: &'static [&'static str],
}

impl ParamView {
    fn of(p: &'static bl_dsp::ParamSpec, stored: Option<f64>) -> ParamView {
        let (law, choices) = match p.law {
            bl_dsp::Law::Linear => ("linear", &[][..]),
            bl_dsp::Law::Log => ("log", &[][..]),
            bl_dsp::Law::Switch => ("switch", &[][..]),
            bl_dsp::Law::Choice(c) => ("choice", c),
        };
        ParamView {
            id: p.id,
            name: p.name,
            value: stored.map_or(p.default, |v| p.clamp(v as f32)).into(),
            min: p.min.into(),
            max: p.max.into(),
            default: p.default.into(),
            unit: p.unit,
            law,
            choices,
        }
    }

    /// Turned like a knob (not a switch or a choice).
    pub fn is_knob(&self) -> bool {
        matches!(self.law, "linear" | "log")
    }
}

/// A plugin's settings for its panel; `stored` gives the song's values.
fn param_views(
    spec: &'static bl_dsp::PluginSpec,
    stored: impl Fn(&str) -> Option<f64>,
) -> Vec<ParamView> {
    spec.params
        .iter()
        .map(|p| ParamView::of(p, stored(p.id)))
        .collect()
}

impl InsertView {
    /// One of its settings, or its blend, by id.
    pub fn setting(&self, id: &str) -> Option<&ParamView> {
        let all = self.params.iter().chain([&self.blend]);
        all.into_iter().find(|p| p.id == id)
    }

    pub fn of(ins: &bl_model::Insert) -> Self {
        let spec = bl_dsp::spec(&ins.kind)
            .or_else(|| bl_dsp::instrument_spec(&ins.kind))
            .or_else(|| bl_dsp::midi_fx_spec(&ins.kind));
        if let (None, Some(h)) = (spec, bl_dsp::hosted_id(&ins.kind)) {
            // Installed on the computer: its name, its settings in itself.
            return InsertView {
                uid: ins.uid.clone(),
                kind: ins.kind.clone(),
                name: h.name.to_owned(),
                known: false,
                generator: false,
                bypass: ins.bypass,
                gain_match: ins.gain_match,
                delta: ins.delta,
                blend: ParamView::of(&bl_dsp::BLEND, Some(ins.mix)),
                params: Vec::new(),
                keyed: false,
                sidechain: None,
                can_modulate: false,
                modulators: Vec::new(),
            };
        }
        match spec {
            Some(spec) => InsertView {
                uid: ins.uid.clone(),
                kind: ins.kind.clone(),
                name: spec.name.to_owned(),
                known: true,
                generator: spec.generator,
                bypass: ins.bypass,
                gain_match: ins.gain_match,
                delta: ins.delta,
                blend: ParamView::of(&bl_dsp::BLEND, Some(ins.mix)),
                params: param_views(spec, |id| ins.param(id)),
                keyed: bl_dsp::make(&ins.kind, 48_000.0).is_some_and(|p| p.keyed()),
                sidechain: ins.sidechain.map(|k| k.to_string()),
                can_modulate: spec.host == bl_dsp::Host::Backline
                    && bl_dsp::midi_fx_spec(&ins.kind).is_none(),
                modulators: ins
                    .modulators
                    .iter()
                    .map(|m| ModulatorView::of(m, spec))
                    .collect(),
            },
            None => InsertView {
                uid: ins.uid.clone(),
                kind: ins.kind.clone(),
                name: ins.kind.clone(),
                known: false,
                generator: false,
                bypass: ins.bypass,
                gain_match: ins.gain_match,
                delta: ins.delta,
                blend: ParamView::of(&bl_dsp::BLEND, Some(ins.mix)),
                params: Vec::new(),
                keyed: false,
                sidechain: None,
                can_modulate: false,
                modulators: Vec::new(),
            },
        }
    }
}

/// One send: to which bus, how loud, and before or after the fader.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SendView {
    pub to: String,
    pub name: String,
    pub level_db: f64,
    pub pre: bool,
    pub on: bool,
}

/// One clip, positions in project samples.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClipView {
    pub id: String,
    /// Which of the song's files it plays (empty for MIDI), for drawing it.
    #[serde(skip)]
    pub asset: String,
    /// The clicks drawn out of it.
    #[serde(skip)]
    pub patches: bl_model::Patches,
    pub start: i64,
    pub length: i64,
    pub offset: i64,
    pub gain_db: f64,
    pub fade_in: i64,
    pub fade_in_shape: &'static str,
    pub fade_out: i64,
    pub fade_out_shape: &'static str,
    /// What a cut left of each fade's shape, in and out, if not all of it.
    pub fade_parts: [Option<[f64; 2]>; 2],
    /// (samples from the clip's start, dB)
    pub gain_points: Vec<(i64, f64)>,
    /// A MIDI clip's notes, by start (empty for audio clips).
    /// The model's own list, shared.
    #[serde(serialize_with = "each_note")]
    pub notes: bl_model::Notes,
    /// Where it is in musical time, for drawing edits as they'll land.
    #[serde(skip)]
    pub place: Option<bl_model::Place>,
    #[serde(skip)]
    pub shape: Option<std::sync::Arc<bl_model::Shape>>,
    /// The tempo its sound was recorded at, for drawing its waveform.
    #[serde(skip)]
    pub recorded: Option<bl_model::Recorded>,
    /// Set when it keeps its own time instead of following the song's: the
    /// tempo its notes play at.
    pub own_time: Option<f64>,
    /// Muted: drawn hollow, not played (§2m).
    pub muted: bool,
    /// 0 follows the track, 1–6 a band colour.
    pub colour: u8,
    /// Its place in the track's pile: higher is on top (§2p).
    pub layer: i64,
    /// Its speed (1 = as recorded) and semitones, when it follows the song.
    pub speed: f64,
    pub transpose: i8,
    /// Where in its source the stretch that repeats starts, and how long it
    /// is; a length of 0 plays once (§2m).
    pub repeat_from: i64,
    pub repeat_length: i64,
    /// Where another clip meets its start and its end: the track's own
    /// joins, found once and shared, so that no frame looks for them.
    #[serde(skip)]
    pub joins: [Option<Arc<CrossfadeView>>; 2],
}

/// A join between two clips on a track, and the crossfade over it (§2p):
/// 0 long where one is cut straight to the other.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CrossfadeView {
    pub out_clip: String,
    pub in_clip: String,
    /// Where one hands over to the other.
    pub at: i64,
    pub start: i64,
    pub length: i64,
    pub shape: &'static str,
}

fn each_note<S: serde::Serializer>(notes: &bl_model::Notes, s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(notes.iter())
}

impl ClipView {
    fn of(c: &bl_model::Clip) -> Self {
        let (fi, fo) = c.fade_lengths();
        ClipView {
            id: c.id.0.clone(),
            asset: c.asset.clone(),
            patches: c.patches.clone(),
            start: c.start,
            length: c.length,
            offset: c.offset,
            gain_db: c.gain_db,
            fade_in: fi,
            fade_in_shape: c.fade_in.shape.as_str(),
            fade_out: fo,
            fade_out_shape: c.fade_out.shape.as_str(),
            fade_parts: [c.fade_in.part, c.fade_out.part],
            muted: c.muted,
            colour: c.colour,
            layer: c.layer,
            speed: c.stretch.speed,
            transpose: c.stretch.transpose,
            repeat_from: c.repeat.from,
            repeat_length: c.repeat.length,
            gain_points: c.gain_points.iter().map(|p| (p.at, p.db)).collect(),
            notes: c.notes.clone(),
            place: c.place,
            shape: c.shape.clone(),
            recorded: c.recorded.clone(),
            own_time: c.own_time,
            joins: [None, None],
        }
    }

    pub fn end(&self) -> i64 {
        self.start.saturating_add(self.length)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionView {
    pub id: String,
    pub name: String,
    pub created_ms: i64,
    /// The song as it was before a bounce.
    pub bounced: bool,
    /// Backline made it by itself; a list can leave these out.
    pub automatic: bool,
}

/// One of the song's Alternates (ADR-0015).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AlternateView {
    pub id: String,
    pub name: String,
    /// To be kept or dropped.
    pub sketch: bool,
    /// The song itself.
    pub main: bool,
    pub open: bool,
}

impl SongView {
    /// With what its folder says of it.
    pub fn in_folder(mut self, b: &bl_project::ProjectBundle) -> SongView {
        let open = &b.open_alternate().id;
        let one = |a: &bl_project::alternates::Alternate| AlternateView {
            id: a.id.clone(),
            name: a.name.clone(),
            sketch: a.sketch,
            main: a.is_main(),
            open: a.id == *open,
        };
        self.alternates = b.alternates().iter().map(one).collect();
        let all = b.folder().manifest().assets.values();
        let flawed = all.filter(|a| !a.flaws.is_empty());
        self.flaws = flawed.map(|a| (a.id.clone(), a.flaws.clone())).collect();
        self
    }

    /// With the takes being listened to, by their tracks' node ids. One
    /// whose take is gone isn't.
    pub fn listening_to<I: ToString>(
        mut self,
        takes: &std::collections::HashMap<I, bl_model::TakeId>,
    ) -> SongView {
        for (track, take) in takes {
            let id = track.to_string();
            if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
                n.listening = n.takes.iter().any(|t| t.id == *take).then(|| take.clone());
            }
        }
        self
    }

    /// The track or stack somebody means, as a command finds it: by id, name
    /// or path. `Err` says why not, or which it could be.
    pub fn find(&self, what: &str) -> Result<usize, String> {
        let what = what.trim();
        if let Some(i) = self.nodes.iter().position(|n| n.id == what) {
            return Ok(i);
        }
        let each = self.nodes.iter().map(|n| (&*n.name, &*n.path));
        bl_commands::lookup::one(each, what, |could| {
            could
                .iter()
                .map(|&i| self.nodes[i].called.clone())
                .collect()
        })
    }

    pub fn of(p: &Project) -> Self {
        let versions = p.versions().into_iter().map(|v| VersionView {
            id: v.id,
            name: bl_privacy::redact(&v.name),
            created_ms: v.created_ms,
            bounced: v.bounced.is_some(),
            automatic: v.automatic,
        });
        SongView {
            versions: versions.collect(),
            ..SongView::of_song(&p.snapshot())
        }
    }

    /// Any song, one that was too: without its Versions and Alternates.
    pub fn of_song(snap: &bl_model::ProjectSnapshot) -> Self {
        let names: std::collections::HashMap<bl_model::NodeId, String> = snap
            .walk()
            .into_iter()
            .map(|(_, n)| (n.id, bl_privacy::redact(&n.name)))
            .collect();
        let name_of = |id: &bl_model::NodeId| {
            names
                .get(id)
                .cloned()
                .unwrap_or_else(|| "(deleted bus)".into())
        };
        let mut nodes = Vec::new();
        let mut stack: Vec<String> = Vec::new();
        // Whether each depth's stack is on, down to this node's parent.
        let mut on_at: Vec<bool> = Vec::new();
        let mut heard_at: Vec<bool> = Vec::new();
        let mut away_at: Vec<bool> = Vec::new();
        // Both go down the tree in order.
        let called = bl_commands::lookup::called(snap);
        for ((depth, n), (_, called)) in snap.walk().into_iter().zip(called) {
            // Never a name that's not to be shown.
            let called = match bl_privacy::redact(&called) == called {
                true => called,
                false => n.id.to_string(),
            };
            stack.truncate(depth);
            stack.push(n.name.clone());
            on_at.truncate(depth);
            heard_at.truncate(depth);
            away_at.truncate(depth);
            let away = n.hidden || away_at.last().copied().unwrap_or(false);
            away_at.push(away);
            let monitored = n.monitor && heard_at.last().copied().unwrap_or(true);
            heard_at.push(monitored);
            let on = n.on(on_at.last().copied().unwrap_or(true));
            on_at.push(on);
            let plays = playing(n, snap.sample_rate);
            let crossfades = joins(&plays);
            let view = NodeView {
                id: n.id.to_string(),
                kind: n.kind.as_str(),
                name: bl_privacy::redact(&n.name),
                path: bl_privacy::redact(&stack.join("/")),
                called,
                depth,
                fader_db: n.fader_db,
                pan: n.pan,
                mute: n.mute,
                solo: n.solo,
                mono: n.mono,
                armed: n.armed,
                monitor: n.monitor,
                monitored,
                active: n.active,
                meter_pre: n.meter_pre,
                on,
                frozen: match &n.frozen {
                    None => 0,
                    Some(_) if bl_model::freeze::is_fresh(snap, n) => 1,
                    Some(_) => 2,
                },
                hidden: n.hidden,
                away,
                is_bus: bl_model::is_bus(n.kind),
                input: if n.kind.holds_clips() {
                    n.input.to_string()
                } else {
                    String::new()
                },
                output: match n.output {
                    bl_model::Output::Main => None,
                    bl_model::Output::Bus(b) => Some(b.to_string()),
                },
                output_name: match n.output {
                    bl_model::Output::Main => "Main".into(),
                    bl_model::Output::Bus(b) => name_of(&b),
                },
                sends: n
                    .sends
                    .iter()
                    .map(|s| SendView {
                        to: s.to.to_string(),
                        name: name_of(&s.to),
                        level_db: s.level_db,
                        pre: s.pre,
                        on: s.on,
                    })
                    .collect(),
                inserts: n.inserts.iter().map(InsertView::of).collect(),
                instrument: n.instrument.as_ref().map(InsertView::of),
                midi_fx: n.midi_fx.iter().map(InsertView::of).collect(),
                clips: joined(n, &crossfades),
                takes: n.takes.clone(),
                comp: comp(n, &plays),
                listening: None,
                crossfades,
                lanes: Vec::new(),
            };
            nodes.push(view.with_lanes(&n.lanes));
        }
        SongView {
            flaws: Default::default(),
            title: bl_privacy::redact(&snap.title),
            tempo_bpm: snap.tempo.start_bpm(),
            tempo: snap.tempo.clone(),
            sections: snap.sections.clone(),
            sample_rate: snap.sample_rate,
            meter: snap.settings.meter.to_string(),
            key: snap.settings.key.map(|k| k.to_string()).unwrap_or_default(),
            click: snap.settings.click.as_str(),
            click_level_db: snap.settings.click_level_db,
            count_in_bars: snap.settings.count_in_bars,
            cycle: snap
                .settings
                .cycle
                .map(|r| bl_commands::ruler_range(&r, &snap.tempo)),
            punch: snap
                .settings
                .punch
                .map(|r| bl_commands::ruler_range(&r, &snap.tempo)),
            pre_roll_bars: snap.settings.pre_roll_bars,
            post_roll_bars: snap.settings.post_roll_bars,
            master_mono: snap.settings.master_mono,
            master_fader_db: snap.settings.master_fader_db,
            master: NodeView::master(snap, snap.master_inserts.iter().map(InsertView::of)),
            loudness_target: snap.settings.loudness_target,
            nodes,
            versions: Vec::new(),
            alternates: Vec::new(),
            stream_safe: bl_privacy::stream_safe(),
            scale_lock: snap.settings.scale_lock,
        }
    }
}
