//! "Why can't I hear this?" in words, with a fix for each reason (alpha piece
//! 4). The reasons are `bl_play::silence`'s; here each gets a sentence and the
//! command lines that mend it, the best first. The window shows a [`Sheet`]
//! and runs its lines; `track.why` says the same by typing.

use crate::lookup::node;
use crate::mend::{Fix, Row};
use crate::registry::CommandSpec;
use crate::{CommandError, Outcome};
use bl_edit::{Division, Grid};
use bl_model::{ClipId, Insert, NodeId, NodeKind, NodeSnapshot, ProjectSnapshot};
use bl_play::silence::{self, Moment, Reason, Why};
use bl_project::ProjectBundle;

/// As many clips as one line names: a line has a longest length.
const CLIPS_IN_A_LINE: usize = 100;

/// Why a track can't be heard at a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub track: NodeId,
    pub name: String,
    /// What keeps it quiet, the nearest to the track first. Empty: nothing in
    /// the song does.
    pub rows: Vec<Row>,
    /// What might, where nothing certainly does: its plugins.
    pub maybe: Vec<Row>,
}

impl Sheet {
    /// How it stands, in a sentence. It never says "you'll hear it" while
    /// anything is left.
    pub fn says(&self) -> String {
        let name = &self.name;
        match (self.rows.len(), self.maybe.is_empty()) {
            (0, true) => format!("Nothing in the song keeps {name} quiet"),
            (0, false) => format!("Nothing in the song keeps {name} quiet, unless a plugin does"),
            (1, _) => format!("One thing keeps {name} quiet"),
            (n, _) => format!("{n} things keep {name} quiet: it's heard once all are mended"),
        }
    }
}

/// None if there's no such track any more.
pub fn sheet(
    s: &ProjectSnapshot,
    track: NodeId,
    at: i64,
    gone: &dyn Fn(&str) -> bool,
) -> Option<Sheet> {
    let n = s.find(track)?;
    let reasons = silence::why(s, track, &Moment { at, gone });
    let maybe = match reasons.is_empty() {
        true => plugins(s, track),
        false => Vec::new(),
    };
    Some(Sheet {
        track,
        name: n.name.clone(),
        rows: reasons.iter().map(|r| row(s, r)).collect(),
        maybe,
    })
}

/// Whether a sound of this song isn't in its folder. A song without a folder
/// has nowhere to miss it from.
pub fn gone(b: Option<&ProjectBundle>, sound: &str) -> bool {
    let Some(b) = b else { return false };
    let file = b.folder().get(sound).map(|a| b.folder().resolve(a));
    !matches!(file, Some(Ok(p)) if p.is_file())
}

fn fix(label: &str, tells: &str, line: String) -> Fix {
    Fix {
        label: label.into(),
        tells: tells.into(),
        line,
        looks: false,
    }
}

fn level(db: f64) -> String {
    if db <= silence::FAINT_DB * 1.5 {
        "all the way down".into()
    } else {
        format!("down at {db:.0} dB")
    }
}

fn names(s: &ProjectSnapshot, ids: &[NodeId]) -> String {
    let name = |id: &NodeId| s.find(*id).map(|n| n.name.clone());
    let all: Vec<String> = ids.iter().filter_map(name).collect();
    match &all[..] {
        [] => "Something".into(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

fn some_clips(clips: &[ClipId]) -> String {
    let some = clips.iter().take(CLIPS_IN_A_LINE);
    some.map(|c| c.to_string()).collect::<Vec<_>>().join(",")
}

fn row(s: &ProjectSnapshot, r: &Reason) -> Row {
    let on = r.on.and_then(|id| s.find(id));
    let (who, id) = match on {
        Some(n) => (n.name.clone(), n.id.to_string()),
        None => ("The master".into(), "master".into()),
    };
    let (says, fixes) = match on {
        Some(n) => of_track(s, n, &r.why, &who, &id),
        None => of_strip(&r.why, &who, &id),
    };
    Row {
        says,
        stops: false,
        fixes,
    }
}

/// What a track's strip and the master's can both have.
fn of_strip(why: &Why, who: &str, id: &str) -> (String, Vec<Fix>) {
    let kept = "Its points are kept";
    match why {
        Why::Fader(db) => {
            let line = match id {
                "master" => "master.fader 0".into(),
                _ => format!("fader.set {id} 0"),
            };
            (
                format!("{who}'s fader is {}", level(*db)),
                vec![fix("Bring it up", "The fader goes to 0 dB", line)],
            )
        }
        Why::FaderLane(db) => (
            format!("{who}'s automation has its fader {} here", level(*db)),
            vec![fix(
                "Turn the lane off",
                kept,
                format!("auto.on {id} fader off"),
            )],
        ),
        Why::MuteLane => (
            format!("{who}'s automation mutes it here"),
            vec![fix(
                "Turn the lane off",
                kept,
                format!("auto.on {id} mute off"),
            )],
        ),
        _ => (format!("{who} is quiet"), Vec::new()),
    }
}

fn of_track(
    s: &ProjectSnapshot,
    n: &NodeSnapshot,
    why: &Why,
    who: &str,
    id: &str,
) -> (String, Vec<Fix>) {
    let name = |id: &NodeId| names(s, std::slice::from_ref(id));
    match why {
        Why::Fader(_) | Why::FaderLane(_) | Why::MuteLane => of_strip(why, who, id),
        Why::Off => (
            format!("{who} is switched off"),
            vec![fix(
                "Switch it on",
                "It plays again, with its plugins",
                format!("track.active {id} on"),
            )],
        ),
        Why::Muted => (
            format!("{who} is muted"),
            vec![fix("Unmute it", "", format!("mute {id} off"))],
        ),
        Why::Soloed(ids) => (
            match ids.len() {
                1 => format!("{} is soloed, and {who} isn't", names(s, ids)),
                _ => format!("{} are soloed, and {who} isn't", names(s, ids)),
            },
            vec![
                fix(
                    "Turn solo off",
                    "Everything is heard again",
                    "solo.off".into(),
                ),
                fix(
                    "Solo it too",
                    "The other solos stay",
                    format!("solo {id} on"),
                ),
            ],
        ),
        Why::Send(to, db, lane) => {
            let bus = name(to);
            let mended = match lane {
                true => fix(
                    "Turn the lane off",
                    "Its points are kept",
                    format!("auto.on {id} send:{to} off"),
                ),
                false => fix(
                    "Bring it up",
                    "The send goes to 0 dB",
                    format!("send.set {id} {to} 0"),
                ),
            };
            (
                format!("What {who} sends to {bus} is {}", level(*db)),
                vec![mended],
            )
        }
        Why::NoInstrument => (
            match &n.instrument {
                Some(_) => format!("{who}'s instrument isn't one that's here"),
                None => format!("{who} has no instrument"),
            },
            vec![fix(
                "Give it a synth",
                "You can pick another after",
                format!("instrument.set {id} synth"),
            )],
        ),
        Why::InstrumentOff => (
            format!("{who}'s instrument is switched off"),
            vec![fix(
                "Switch it on",
                "",
                format!("instrument.bypass {id} off"),
            )],
        ),
        Why::NoInput => (
            format!("{who} listens to no input"),
            vec![fix(
                "Listen to input 1",
                "Pick another in its header",
                format!("track.input {id} 1"),
            )],
        ),
        Why::NotMonitored(_) => (
            format!("{who}'s monitoring is off, so you don't hear yourself"),
            vec![fix(
                "Turn it on",
                "Careful with speakers near a microphone",
                format!("monitor {id} on"),
            )],
        ),
        Why::Empty => (
            format!("Nothing is on {who} yet"),
            vec![fix(
                "Arm it",
                "You hear yourself, and can record",
                format!("arm {id} on"),
            )],
        ),
        Why::NothingIn => (
            match n.kind {
                NodeKind::AuxTrack => {
                    format!("Nothing plays into {who}: send or route a track to it")
                }
                _ => format!("Nothing plays into {who}: drag a track into it"),
            },
            Vec::new(),
        ),
        Why::ClipsMuted(clips) => (
            match clips.len() {
                1 => format!("The clip here on {who} is muted"),
                k => format!("The {k} clips here on {who} are muted"),
            },
            vec![fix(
                "Unmute here",
                "",
                format!("clip.mute {} off", some_clips(clips)),
            )],
        ),
        Why::ClipDown(clip) => clip_down(n, clip, who),
        Why::NoNotes(_) => (
            format!("The clip here on {who} has no notes in it"),
            vec![fix(
                "Open the piano roll",
                "Draw some notes",
                "roll on".into(),
            )],
        ),
        Why::Gone(sounds) => (
            match sounds.len() {
                1 => format!("The sound of the clip here on {who} is missing"),
                k => format!("{k} sounds here on {who} are missing"),
            },
            vec![fix(
                "Find it",
                "Opens the window that looks for missing sounds",
                "mend.window".into(),
            )],
        ),
        Why::Elsewhere(at) => {
            let b = s.tempo.bar_beat(s.tempo.quarter(*at as f64));
            (
                format!("{who} has nothing to play here"),
                vec![fix(
                    &format!("Go to bar {}", b.bar),
                    "Where it plays next",
                    format!("transport.goto {at}"),
                )],
            )
        }
    }
}

/// The clip's gain and the line drawn on it add up: what takes away most is
/// mended first.
fn clip_down(n: &NodeSnapshot, clip: &ClipId, who: &str) -> (String, Vec<Fix>) {
    let c = n.clips.iter().find(|c| c.id == *clip);
    let gain = c.map_or(0.0, |c| c.gain_db);
    let drawn = c.iter().flat_map(|c| &c.gain_points).map(|p| p.db);
    let by_gain = gain <= drawn.fold(0.0, f64::min);
    let mended = match by_gain {
        true => fix(
            "Bring it up",
            "The clip's gain goes to 0 dB",
            format!("clip.gain {clip} 0"),
        ),
        false => fix(
            "Clear its gain line",
            "The clip plays at its own gain",
            format!("clip.line {clip}"),
        ),
    };
    let what = if by_gain { "gain" } else { "gain line" };
    (
        format!("The clip here on {who} has its {what} all the way down"),
        vec![mended],
    )
}

/// The plugins its sound goes through: any may keep it quiet, and only
/// leaving it out tells.
fn plugins(s: &ProjectSnapshot, track: NodeId) -> Vec<Row> {
    let mut out = Vec::new();
    let mut add = |who: &str, id: &str, all: &[Insert]| {
        for (k, i) in all.iter().enumerate().filter(|(_, i)| !i.bypass) {
            let plugin = crate::automation::plugin_name(&i.kind);
            out.push(Row {
                says: format!("{plugin} on {who} may keep it quiet"),
                stops: false,
                fixes: vec![fix(
                    "Leave it out",
                    "If you hear the track then, it's this one",
                    format!("insert.bypass {id} {} on", k + 1),
                )],
            });
        }
    };
    for id in silence::through(s, track) {
        if let Some(n) = s.find(id) {
            add(&n.name, &id.to_string(), &n.inserts);
        }
    }
    add("the master", "master", &s.master_inserts);
    out
}

/// The way from the song to your ears past the song itself, for [`walk`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Speakers {
    /// This window plays through a device it can choose. In a web page the
    /// browser does.
    pub ours: bool,
    /// The device that's open, and at which rate (0: none is).
    pub output: String,
    pub rate: u32,
    pub outputs: Vec<String>,
    /// Why it couldn't be opened.
    pub error: String,
    /// The listening level's words, if it's turned down.
    pub turned_down: Option<String>,
    /// Whether you heard the test tone. None: not asked yet.
    pub heard: Option<bool>,
    pub playing: bool,
}

/// One stretch of the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub says: String,
    /// None: only you can tell.
    pub fine: Option<bool>,
    pub fixes: Vec<Fix>,
}

/// As many other outputs as are offered.
const OUTPUTS: usize = 6;

/// "No sound": every step from the device to the song, those that are fine
/// too, so that you see how far the sound gets.
pub fn walk(sp: &Speakers, s: &ProjectSnapshot, at: i64, gone: &dyn Fn(&str) -> bool) -> Vec<Step> {
    let mut out = Vec::new();
    let step = |says: String, fine, fixes| Step { says, fine, fixes };
    let others = |tells: &str| -> Vec<Fix> {
        let all = sp.outputs.iter().filter(|o| **o != sp.output);
        let use_it = |o: &String| {
            let line = format!("audio --output {}", crate::quote(o));
            fix(&format!("Use {o}"), tells, line)
        };
        all.take(OUTPUTS).map(use_it).collect()
    };
    let open = sp.rate > 0 && !sp.output.is_empty();
    if sp.ours && !open {
        let why = match sp.error.trim() {
            "" => "No speakers or headphones are open".to_owned(),
            e => format!("No speakers or headphones are open: {e}"),
        };
        let mut fixes = others("");
        fixes.push(fix(
            "Audio settings",
            "Every device and rate",
            "audio".into(),
        ));
        out.push(step(why, Some(false), fixes));
    } else if sp.ours {
        let says = format!("Sound goes to {}", sp.output);
        out.push(step(says, Some(true), Vec::new()));
    }
    out.push(match &sp.turned_down {
        Some(level) => step(
            format!("LISTEN is turned down: {level}"),
            Some(false),
            vec![fix(
                "Bring it to 0 dB",
                "Turn your speakers down first if they're loud",
                "listening 0".into(),
            )],
        ),
        None => step("LISTEN is at 0 dB".into(), Some(true), Vec::new()),
    });
    if sp.ours && open {
        let tone = |label| fix(label, "Half a second, not loud", "audio --tone".into());
        let yes = || fix("I hear it", "", "sound.check heard".into());
        let no = || fix("I don't", "", "sound.check silent".into());
        out.push(match sp.heard {
            None => step(
                "Do you hear the test tone?".into(),
                None,
                vec![tone("Play the tone"), yes(), no()],
            ),
            Some(true) => step("You heard the test tone".into(), Some(true), Vec::new()),
            Some(false) => {
                let mut fixes = others("Then play the tone again");
                fixes.extend([tone("Play the tone again"), yes()]);
                step(
                    "The tone leaves Backline but doesn't reach you: turn up the computer and the speakers, check their cable, or try another output"
                        .into(),
                    Some(false),
                    fixes,
                )
            }
        });
    }
    match silence::song(s, &Moment { at, gone }) {
        None => out.push(step(
            "The song has no tracks to play yet".into(),
            Some(false),
            vec![fix("Add a track", "", "track.add audio".into())],
        )),
        Some((id, reasons)) if reasons.is_empty() => {
            let name = names(s, &[id]);
            let says = format!("The song can be heard here: {name} plays");
            out.push(step(says, Some(true), Vec::new()));
        }
        Some((_, reasons)) => out.extend(reasons.iter().map(|r| {
            let Row { says, fixes, .. } = row(s, r);
            step(says, Some(false), fixes)
        })),
    }
    out.push(match sp.playing {
        true => step("It's playing".into(), Some(true), Vec::new()),
        false => step(
            "The song isn't playing".into(),
            Some(false),
            vec![fix("Play", "", "transport.play".into())],
        ),
    });
    out
}

/// How far the sound gets, in a sentence.
pub fn walked(all: &[Step]) -> String {
    let wrong = all.iter().filter(|s| s.fine == Some(false)).count();
    let asks = all.iter().any(|s| s.fine.is_none());
    match (wrong, asks) {
        (0, false) => "All the way from the song to your ears is open".into(),
        (0, true) => "All that Backline can see is open".into(),
        (1, _) => "One thing is in the way".into(),
        (n, _) => format!("{n} things are in the way"),
    }
}

/// Whether a line asks why a track can't be heard with no place typed: a
/// window shows that instead, at its playhead. The track as typed.
pub fn asked(line: &str) -> Option<String> {
    let words = crate::tokenize(line).ok()?;
    let [name, track] = &words[..] else {
        return None;
    };
    let spec = crate::find_command(name)?;
    (spec.name == "track.why").then(|| track.to_string())
}

pub(crate) const SPECS: &[CommandSpec] = &[CommandSpec {
    name: "track.why",
    aliases: &["why"],
    usage: "track.why <track> [--at <position>]",
    summary: "Why a track can't be heard at a place (the song's start), every reason with the command that mends it.",
    positional: (1, 1),
    flags: &[("at", true)],
    run: |ws, a, _| {
        let s = ws.project().snapshot();
        let id = node(&s, a.at(0))?.id;
        let at = match a.flag("at") {
            None => 0,
            Some(t) => crate::song_place(t, &Grid::new(Division::Quarter, s.tempo.clone()))
                .ok_or_else(|| a.wrong(format!("\"{t}\" isn't a place in the song")))?,
        };
        let sheet = sheet(&s, id, at, &|sound| gone(ws.bundle(), sound))
            .ok_or_else(|| CommandError::Failed("that track is gone".into()))?;
        Ok(Outcome::said(told(&sheet)))
    },
}];

fn told(sheet: &Sheet) -> String {
    let line = |r: &Row| match r.fixes.first() {
        Some(f) => format!("\n  {}  ({})", r.says, f.line),
        None => format!("\n  {}", r.says),
    };
    let rows = sheet.rows.iter().chain(&sheet.maybe).map(line);
    sheet.says() + &rows.collect::<String>()
}
