//! A strip's automation lanes as the window needs them (ADR-0014): what
//! each is for, its setting's control law, and its line, worked out when
//! it's first drawn and kept until the lane or the tempo changes.

use crate::view::{InsertView, NodeView, SongView};
use bl_dsp::automation::{Curve, Travel};
use bl_edit::lanes;
use bl_model::{Lane, LanePoint, LaneTarget, TempoMap};
use serde::Serialize;
use std::sync::{Arc, OnceLock};

/// A lane, or a setting that has none yet (`blank`).
#[derive(Debug, Clone, Serialize)]
pub struct LaneView {
    /// What it moves, as commands take it: "fader", "plugin/7@1/ratio".
    pub id: String,
    /// The same as shown: "Fader", "Compressor Ratio", "Send to Hall".
    pub name: String,
    pub off: bool,
    /// Nobody has drawn in it: there's no lane in the song.
    pub blank: bool,
    /// Where the knob or fader stands, in the setting's units.
    pub stands: f64,
    #[serde(skip)]
    pub target: LaneTarget,
    /// The model's own list, shared.
    #[serde(skip)]
    pub points: Arc<[LanePoint]>,
    /// The setting's control law; `None` while its plugin isn't there.
    #[serde(skip)]
    pub travel: Option<Travel>,
    #[serde(skip)]
    ready: Arc<OnceLock<Option<Curve>>>,
}

impl PartialEq for LaneView {
    fn eq(&self, o: &LaneView) -> bool {
        (&self.id, &self.name, self.off, self.blank) == (&o.id, &o.name, o.off, o.blank)
            && self.stands == o.stands
            && self.points == o.points
            && self.travel == o.travel
    }
}

fn capital(s: String) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => s,
    }
}

impl LaneView {
    fn of(n: &NodeView, target: LaneTarget, lane: Option<&Lane>) -> LaneView {
        let plugin = |uid: &str| n.plugins().find(|i| !uid.is_empty() && i.uid == uid);
        let simple = |t: &LaneTarget| lanes::travel(t, std::iter::empty());
        let (travel, stands) = match &target {
            LaneTarget::Fader => (simple(&target), n.fader_db),
            LaneTarget::Pan => (simple(&target), n.pan),
            LaneTarget::Mute => (simple(&target), f64::from(u8::from(n.mute))),
            LaneTarget::Send(to) => {
                let to = to.to_string();
                let send = n.sends.iter().find(|s| s.to == to);
                (send.and(simple(&target)), send.map_or(0.0, |s| s.level_db))
            }
            LaneTarget::Plugin { uid, param } => {
                let i = plugin(uid);
                let own = i.and_then(|i| i.setting(param));
                (
                    i.and_then(|i| lanes::plugin_travel(&i.kind, param)),
                    own.map_or(0.5, |p| p.value),
                )
            }
        };
        let kinds = n.plugins().map(|i| (i.uid.as_str(), i.kind.as_str()));
        let bus = |id: bl_model::NodeId| {
            let id = id.to_string();
            let s = n.sends.iter().find(|s| s.to == id);
            s.map(|s| s.name.clone())
        };
        LaneView {
            id: target.to_string(),
            name: capital(bl_commands::lane_name(&target, kinds, bus)),
            off: lane.is_some_and(|l| l.off),
            blank: lane.is_none(),
            stands,
            travel,
            target,
            points: lane.map_or_else(Default::default, |l| l.points.clone()),
            ready: Default::default(),
        }
    }

    /// The lane's line; `None` while it has no points or waits.
    pub fn curve(&self, map: &TempoMap) -> Option<&Curve> {
        let make = || lanes::curve(&self.points, self.travel?, map);
        self.ready.get_or_init(make).as_ref()
    }

    /// It says what its setting is.
    pub fn plays(&self) -> bool {
        !self.off && !self.points.is_empty() && self.travel.is_some()
    }

    /// The setting's value at a frame of the song: the lane's while it
    /// plays, else where the knob stands.
    pub fn now(&self, map: &TempoMap, frame: f64) -> f64 {
        match self.curve(map).filter(|_| self.plays()) {
            Some(c) => c.value(frame, &mut 0),
            None => self.stands,
        }
    }

    fn keep(&mut self, had: &LaneView) {
        if self.id == had.id && self.travel == had.travel && Arc::ptr_eq(&self.points, &had.points)
        {
            self.ready = had.ready.clone();
        }
    }
}

impl NodeView {
    /// Every plugin on it: MIDI FX, instrument, inserts.
    pub fn plugins(&self) -> impl Iterator<Item = &InsertView> + Clone {
        self.midi_fx
            .iter()
            .chain(&self.instrument)
            .chain(&self.inserts)
    }

    pub(crate) fn with_lanes(mut self, all: &[Lane]) -> NodeView {
        let view = |l: &Lane| LaneView::of(&self, l.target.clone(), Some(l));
        self.lanes = all.iter().map(view).collect();
        self
    }

    /// The setting a word names, as `auto.*` commands take it ("fader",
    /// "send:Hall", "2.ratio", "instrument.cutoff", "midi1.rate"). `None`
    /// for one that isn't there, or that a lane couldn't find again.
    pub fn setting(&self, word: &str) -> Option<LaneTarget> {
        if let Some(t) = LaneTarget::parse(word) {
            return Some(t);
        }
        if let Some(bus) = word.strip_prefix("send:") {
            let named = |s: &&crate::view::SendView| {
                s.to == bus || s.name == bus || bus.rsplit('/').next() == Some(&s.name)
            };
            let to = &self.sends.iter().find(named)?.to;
            return Some(LaneTarget::Send(to.parse().ok()?));
        }
        let (whose, param) = word.split_once('.')?;
        let nth = |list: &'_ [InsertView], n: &str| {
            let i = n.parse::<usize>().ok()?.checked_sub(1)?;
            list.get(i).cloned()
        };
        let i = match (whose, whose.strip_prefix("midi")) {
            ("instrument", _) => self.instrument.clone(),
            (_, Some(n)) => nth(&self.midi_fx, n),
            _ => nth(&self.inserts, whose),
        }?;
        let known = |p: &&crate::view::ParamView| {
            p.id.eq_ignore_ascii_case(param) || p.name.eq_ignore_ascii_case(param)
        };
        let insert = !matches!(whose, "instrument") && !whose.starts_with("midi");
        let blend = insert.then_some(&i.blend);
        let id = match i.params.iter().find(known).or(blend.filter(known)) {
            Some(p) => p.id,
            None if i.params.is_empty() => param,
            None => return None,
        };
        (!i.uid.is_empty()).then(|| LaneTarget::plugin(&i.uid, id))
    }

    /// The lane a setting has.
    pub fn lane(&self, t: &LaneTarget) -> Option<&LaneView> {
        self.lanes.iter().find(|l| l.target == *t)
    }

    /// A setting without a lane, to draw in as if it had one.
    pub fn blank(&self, t: &LaneTarget) -> LaneView {
        LaneView::of(self, t.clone(), None)
    }

    /// It can have lanes: folders and VCAs have nothing to move.
    pub fn takes_lanes(&self) -> bool {
        !matches!(self.kind, "folder_stack" | "vca_track")
    }
}

impl SongView {
    /// Go on with the lines `last` had worked out, where nothing changed.
    pub fn keep(&mut self, last: &SongView) {
        if self.tempo != last.tempo {
            return;
        }
        let had: std::collections::HashMap<&str, &NodeView> = last
            .strips()
            .filter(|n| !n.lanes.is_empty())
            .map(|n| (n.id.as_str(), n))
            .collect();
        if had.is_empty() {
            return;
        }
        let mine = self.nodes.iter_mut().chain([&mut self.master]);
        for n in mine.filter(|n| !n.lanes.is_empty()) {
            let Some(was) = had.get(n.id.as_str()) else {
                continue;
            };
            for l in &mut n.lanes {
                if let Some(w) = was.lanes.iter().find(|w| w.id == l.id) {
                    l.keep(w);
                }
            }
        }
    }

    /// Every track, then the master.
    pub fn strips(&self) -> impl Iterator<Item = &NodeView> {
        self.nodes.iter().chain([&self.master])
    }
}

#[cfg(test)]
mod tests {
    use crate::Session;

    fn run(s: &mut Session, lines: &[&str]) {
        for l in lines {
            s.run(l, 0).unwrap_or_else(|e| panic!("{l}: {e}"));
        }
    }

    #[test]
    fn every_setting_has_a_law_a_name_and_a_place_to_stand() {
        let mut s = Session::empty().unwrap();
        run(
            &mut s,
            &[
                "track.add instrument Keys",
                "instrument.set Keys synth",
                "midifx.add Keys arp",
                "track.add aux Hall",
                "send.set Keys Hall -9",
                "insert.add Keys compressor",
                "insert.mix Keys 1 60",
                "fader.set Keys -3",
                "auto.draw Keys 1.ratio 1.1=2,3.1=8",
                "auto.draw master fader 1.1=-6",
            ],
        );
        let v = s.view();
        let keys = &v.nodes[0];
        for (word, name, stands) in [
            ("fader", "Fader", -3.0),
            ("pan", "Pan", 0.0),
            ("mute", "Mute", 0.0),
            ("send:Hall", "Send to Hall", -9.0),
            ("1.ratio", "Compressor Ratio", 4.0),
            ("1.blend", "Compressor Blend", 60.0),
        ] {
            let t = keys.setting(word).unwrap();
            let l = keys.blank(&t);
            assert_eq!((l.name.as_str(), l.stands), (name, stands), "{word}");
            assert!(l.travel.is_some() && l.blank);
        }
        for word in ["instrument.cutoff", "midi1.rate"] {
            assert!(keys.blank(&keys.setting(word).unwrap()).travel.is_some());
        }
        for odd in [
            "",
            "instrument.blend",
            "midi1.blend",
            "9.ratio",
            "1.nope",
            "send:Nobody",
            "midi9.x",
            "1",
            ".",
        ] {
            assert_eq!(keys.setting(odd), None, "{odd}");
        }
        let l = &keys.lanes[0];
        assert!(l.plays() && !l.blank);
        assert_eq!(l.now(&v.tempo, 0.0), 2.0);
        assert_eq!(l.now(&v.tempo, 1e9), 8.0);
        assert_eq!(v.master.lanes.len(), 1);
        // Its plugin gone, it's kept and says so.
        run(&mut s, &["insert.remove Keys 1"]);
        let l = &s.view().nodes[0].lanes[0];
        assert!(
            l.travel.is_none() && l.name.contains("isn't here"),
            "{}",
            l.name
        );
    }

    #[test]
    fn a_lanes_line_is_worked_out_once_until_it_or_the_tempo_changes() {
        let mut s = Session::empty().unwrap();
        run(
            &mut s,
            &[
                "track.add audio A",
                "auto.draw A fader 1.1=-6,2.1=0",
                "auto.draw A pan 1.1=L20",
            ],
        );
        let first = s.view();
        let line = |v: &crate::SongView, k: usize| {
            let l = &v.nodes[0].lanes[k];
            l.curve(&v.tempo).unwrap() as *const _
        };
        let (fader, pan) = (line(&first, 0), line(&first, 1));
        run(&mut s, &["fader.set A -20", "auto.draw A pan 2.1=R20"]);
        let mut next = s.view();
        next.keep(&first);
        assert_eq!(line(&next, 0), fader);
        assert_ne!(line(&next, 1), pan);
        run(&mut s, &["song.tempo 90"]);
        let mut slower = s.view();
        slower.keep(&next);
        assert_ne!(line(&slower, 0), fader);
    }
}
