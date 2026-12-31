//! Musical typing in the window (M4): while `keys.musical` is on, the
//! computer keyboard plays the selected instrument track. The key map and
//! the never-stick rules are bl-edit's [`MusicalTyping`]; this file turns
//! the window's key events into notes for the shell to play, and lets go
//! of every held note whenever a release could be missed: typing turned
//! off, the selection moving to another track, the command line taking the
//! keyboard, or the window losing focus. Chord pads (`pads`) play through
//! the same queue and are let go of at the same moments.

use bl_edit::capture::Capture;
use bl_edit::musical::{MusicalTyping, Played};
use bl_edit::note_take::NoteTake;
use bl_edit::step::{StepInput, LENGTHS};
use bl_model::TICKS_PER_QUARTER;
use bl_web::SongView;

use crate::pads::{scale_of, Pads};

/// A note for the shell to play now on a track's instrument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveNote {
    /// The instrument track's node id.
    pub node: String,
    pub pitch: u8,
    /// 0 releases.
    pub velocity: u8,
}

/// Most notes kept for the shell between frames (a stuck shell can't grow
/// memory without bound; releases are never the ones dropped).
const MAX_PENDING: usize = 512;
/// Most step-input commands kept for the window between frames.
const MAX_LINES: usize = 256;
/// As big as a finger needs (BL-TCH-02).
const FINGER: f32 = 32.0;

/// Step input (M4): the clip it writes into, that clip's track, the cursor.
#[derive(Debug)]
struct Stepping {
    clip: String,
    node: String,
    input: StepInput,
}

#[derive(Debug, Default)]
pub struct Live {
    typing: Option<MusicalTyping>,
    /// The track the held keys are playing.
    node: Option<String>,
    /// For each pitch a key started, the pitch actually sent (scale lock
    /// may have moved it), so its release matches even if the lock changes.
    sent: Vec<Option<u8>>,
    /// The scale lock as of this frame.
    lock: Option<bl_model::ScaleLock>,
    out: Vec<LiveNote>,
    step: Option<Stepping>,
    /// Commands for the window to run (step input's writes), oldest first.
    lines: Vec<String>,
    /// The last minute played on `node`, for `capture`.
    capture: Capture,
    /// The recording under way, if the song is being recorded.
    take: Option<NoteTake>,
    /// The tracks it is for, until it starts.
    onto: Vec<String>,
    /// Musical typing came on with the recording, and goes off with it.
    lent: bool,
    /// This frame's time, in seconds.
    now: f64,
    /// The key on screen a finger or the mouse holds down.
    finger: Option<u8>,
    /// Chord pads, while they're open, and the chords they play now.
    pads: Option<Pads>,
    scale: Option<bl_model::ScaleLock>,
}

/// What makes a clip of notes that were played.
fn capture_command(node: &str, at: i64, notes: &[bl_edit::capture::Captured]) -> String {
    let spec: Vec<String> = notes
        .iter()
        .map(|n| format!("{}:{}:{}:{}", n.pitch, n.start, n.length, n.velocity))
        .collect();
    let node = crate::app::quote(node);
    format!("clip.capture {node} {at} {}", spec.join(","))
}

impl Live {
    pub fn on(&self) -> bool {
        self.typing.is_some()
    }

    /// Turn musical typing on, off or over (`None`); the window's answer.
    pub fn set(&mut self, on: Option<bool>) -> String {
        let on = on.unwrap_or(!self.on());
        self.lent = false;
        if on {
            self.typing.get_or_insert_with(MusicalTyping::default);
            "Musical typing on: A to ; play, W to P are the black keys, Z/X octave, C/V velocity"
                .into()
        } else {
            self.let_go();
            self.typing = None;
            self.step = None;
            "Musical typing off".into()
        }
    }

    /// Open the chord pads (or close them, or flip with `None`), with any
    /// voicing changes; the window's answer.
    pub fn pads_set(
        &mut self,
        on: Option<bool>,
        sevenths: Option<bool>,
        inversion: Option<u8>,
        octave: Option<i8>,
    ) -> String {
        let changing = sevenths.is_some() || inversion.is_some() || octave.is_some();
        let on = on.unwrap_or(changing || self.pads.is_none());
        if !on {
            self.release_pads();
            self.pads = None;
            return "Chord pads closed".into();
        }
        let p = self.pads.get_or_insert_with(Pads::default);
        if let Some(s) = sevenths {
            p.voicing.sevenths = s;
        }
        if let Some(i) = inversion {
            p.voicing.inversion = i.min(3);
        }
        if let Some(o) = octave {
            p.voicing.octave = o.clamp(0, 8);
        }
        let lock = self
            .scale
            .unwrap_or_else(|| "C major".parse().expect("a scale"));
        p.describe(lock)
    }

    /// The pads, while open (for drawing).
    pub fn pads(&self) -> Option<&Pads> {
        self.pads.as_ref()
    }

    /// Draw the pads and play what the mouse does to them.
    pub fn pad_strip(&mut self, ui: &mut egui::Ui, t: &crate::theme::Theme, view: &SongView) {
        let lock = scale_of(view);
        self.scale = Some(lock);
        let Some(p) = self.pads.as_mut() else {
            return;
        };
        ui.label(crate::pads::heading(t, lock));
        for (i, down) in p.strip(ui, t, lock) {
            self.pad(i, down);
        }
    }

    /// Draw the keys, and play what a finger or the mouse does to them.
    pub fn key_strip(&mut self, ui: &mut egui::Ui, t: &crate::theme::Theme) {
        let Some(typing) = self.typing.as_mut() else {
            return;
        };
        let octave =
            bl_model::pitch_name(((i16::from(typing.octave()) + 1) * 12).clamp(0, 127) as u8);
        let velocity = typing.velocity().to_string();
        // Beside them where there's room, else on a line of its own.
        let (wide, none) = (ui.available_width() > 620.0, self.node.is_none());
        let hint = |ui: &mut egui::Ui| {
            if none {
                ui.label(egui::RichText::new("Select an instrument track to play").color(t.solo));
            }
        };
        ui.horizontal(|ui| {
            // The words share a middle line with the buttons.
            ui.set_min_height(FINGER);
            for (what, now, [down, up], hint) in [
                ("Octave", octave, ["Z", "X"], "Z and X"),
                (
                    "Velocity",
                    velocity,
                    ["C", "V"],
                    "C and V: how hard a key is hit",
                ),
            ] {
                ui.label(egui::RichText::new(what).color(t.muted));
                let button = |ui: &mut egui::Ui, says: &str| {
                    let b = egui::Button::new(says).min_size(egui::vec2(FINGER, FINGER));
                    ui.add(b).on_hover_text(hint).clicked()
                };
                if button(ui, "−") {
                    typing.press(down);
                }
                ui.label(egui::RichText::new(now).monospace().color(t.accent_bright));
                if button(ui, "+") {
                    typing.press(up);
                }
                ui.add_space(t.gap(2));
            }
            if wide {
                hint(ui);
            }
        });
        if !wide {
            hint(ui);
        }
        let plays = self.node.is_some();
        let on = crate::keys::strip(ui, t, typing, self.finger, plays);
        self.point(on);
    }

    /// The finger is on this key now, or on none. Sliding plays the next.
    fn point(&mut self, on: Option<u8>) {
        if on == self.finger {
            return;
        }
        self.lift();
        let Some(t) = self.typing.as_ref() else {
            return;
        };
        // One the keyboard holds already sounds, and is the keyboard's to end.
        if let Some(pitch) = on.filter(|p| !t.held().any(|h| h == *p)) {
            let velocity = t.velocity();
            self.finger = Some(pitch);
            let sent = self.send(Played { pitch, velocity });
            if let Some(st) = self.step.as_mut() {
                st.input.press(sent, velocity);
            }
        } else if on.is_none() && self.nothing_held() {
            self.write_step();
        }
    }

    fn lift(&mut self) {
        if let Some(pitch) = self.finger.take() {
            self.send(Played { pitch, velocity: 0 });
        }
    }

    fn nothing_held(&self) -> bool {
        let keys = self
            .typing
            .as_ref()
            .is_some_and(|t| t.held().next().is_some());
        !keys && self.finger.is_none() && !self.pads.as_ref().is_some_and(Pads::any_held)
    }

    /// Press or let go of pad `i` on the selected instrument track. With
    /// step input on, a pad's chord is written as the step.
    pub fn pad(&mut self, i: usize, down: bool) {
        let lock = self
            .scale
            .unwrap_or_else(|| "C major".parse().expect("a scale"));
        let Some(p) = self.pads.as_mut() else {
            return;
        };
        let velocity = self.typing.as_ref().map_or(100, |t| t.velocity());
        if down {
            let Some(c) = p.press(i, lock) else { return };
            for &n in c.pitches() {
                self.queue(n, velocity);
                if let Some(st) = self.step.as_mut() {
                    st.input.press(n, velocity);
                }
            }
        } else {
            let Some(c) = p.release(i) else { return };
            let pads_up = !p.any_held();
            for &n in c.pitches() {
                self.queue(n, 0);
            }
            if pads_up && self.nothing_held() {
                self.write_step();
            }
        }
    }

    fn release_pads(&mut self) {
        let Some(p) = self.pads.as_mut() else { return };
        for c in p.release_all() {
            for &n in c.pitches() {
                self.queue(n, 0);
            }
        }
    }

    fn write_step(&mut self) {
        if let Some(st) = self.step.as_mut() {
            if let Some(step) = st.input.all_up() {
                let line = step.command(&crate::app::quote(&st.clip));
                self.push_line(line);
            }
        }
    }

    /// Whether step input is on.
    pub fn stepping(&self) -> bool {
        self.step.is_some()
    }

    /// Turn step input on in `clip` (on instrument track `node`), the
    /// cursor at `at` ticks from the clip's content origin. Musical typing
    /// comes on with it: its keys are the ones that write.
    pub fn step_on(&mut self, clip: String, node: String, at: i64, length: i64) -> String {
        self.typing.get_or_insert_with(MusicalTyping::default);
        self.let_go();
        let input = StepInput::new(at, length);
        let msg = format!(
            "Step input on at beat {}: hold keys for a chord, 1-6 length ({}), Right rests, Q ties, Left steps back",
            beats(input.at()),
            length_name(input.length())
        );
        self.step = Some(Stepping { clip, node, input });
        msg
    }

    /// Turn step input off (musical typing stays as it was).
    pub fn step_off(&mut self) -> String {
        self.step = None;
        "Step input off".into()
    }

    /// Change the step length, if step input is on.
    pub fn step_length(&mut self, length: i64) -> Option<String> {
        let s = self.step.as_mut()?;
        s.input.set_length(length);
        Some(format!("Step length {}", length_name(s.input.length())))
    }

    /// `capture`: the command that turns the last minute played into a
    /// clip at `position` (samples), or why there's nothing to keep.
    pub fn capture_line(
        &mut self,
        map: &bl_model::TempoMap,
        position: i64,
    ) -> Result<String, String> {
        let Some(node) = self.node.clone() else {
            return Err("Select an instrument track and play something first".into());
        };
        let notes = self.capture.notes(self.now, position.max(0), map);
        if notes.is_empty() {
            return Err("Nothing played on this track in the last minute".into());
        }
        self.capture.clear();
        Ok(capture_command(&node, position.max(0), &notes))
    }

    /// The song records this stretch, and the playhead is there; `None`
    /// when it isn't recording (any more): then what was played becomes a
    /// clip on each track it was played on.
    pub fn records(&mut self, now: Option<((i64, i64), i64)>, map: &bl_model::TempoMap) {
        match now {
            Some((window, at)) => {
                let onto = &mut self.onto;
                self.take
                    .get_or_insert_with(|| {
                        NoteTake::new(std::mem::take(onto), window, map.rate(), at)
                    })
                    .moved(at);
            }
            None => {
                if std::mem::take(&mut self.lent) {
                    self.set(Some(false));
                }
                let done = self.take.take().map(|t| t.finish(map));
                for w in done.into_iter().flatten() {
                    self.lines.push(capture_command(&w.node, w.start, &w.notes));
                }
            }
        }
    }

    /// The tracks whose notes the next recording takes, said as it starts.
    /// With one of them selected, the computer's keys play it: Record, then play.
    pub fn will_record(&mut self, onto: Vec<String>, selected: Option<&str>) {
        let mine = selected.is_some_and(|s| onto.iter().any(|o| o == s));
        if mine && !self.on() && self.pads.is_none() {
            self.set(Some(true));
            self.lent = true;
        }
        self.onto = onto;
    }

    /// The notes being recorded, for drawing them.
    pub fn taking(&self) -> Option<&NoteTake> {
        self.take.as_ref()
    }

    /// Whether there are notes Capture could keep.
    pub fn has_played(&self) -> bool {
        !self.capture.is_empty()
    }

    /// Commands for the window to run, oldest first.
    pub fn take_commands(&mut self) -> Vec<String> {
        std::mem::take(&mut self.lines)
    }

    /// Whether musical typing takes this key now (so the edit keys don't).
    pub fn takes(&self, key: egui::Key, m: egui::Modifiers) -> bool {
        if m.command || m.alt || m.ctrl {
            return false;
        }
        (self.on() && (MusicalTyping::uses(name(key)) || (self.stepping() && step_key(name(key)))))
            || self.pad_key(key).is_some()
    }

    /// The pad a key plays while the pads are open (step input keeps its
    /// length keys).
    fn pad_key(&self, key: egui::Key) -> Option<usize> {
        let k = name(key);
        if self.pads.is_none() || (self.stepping() && step_key(k)) {
            return None;
        }
        bl_edit::pads::pad_for_key(k)
    }

    /// What the transport shows while it's on, e.g. "♪ C4 · 100".
    pub fn status(&self) -> Option<String> {
        self.typing.as_ref().map(|t| {
            let mut s = format!(
                "♪ {} · {}",
                bl_model::pitch_name(((i16::from(t.octave()) + 1) * 12).clamp(0, 127) as u8),
                t.velocity()
            );
            if let Some(st) = &self.step {
                s += &format!(
                    " · STEP {} at {}",
                    length_name(st.input.length()),
                    beats(st.input.at())
                );
            }
            s
        })
    }

    /// Read this frame's keys. `selected` is the selected track's id.
    pub fn frame(&mut self, ctx: &egui::Context, view: &SongView, selected: Option<&str>) {
        self.now = ctx.input(|i| i.time);
        if !self.on() && self.pads.is_none() {
            return;
        }
        self.lock = view.scale_lock;
        self.scale = Some(scale_of(view));
        let target = selected
            .filter(|id| {
                view.nodes
                    .iter()
                    .any(|n| n.id == *id && n.kind == "instrument_track")
            })
            .map(str::to_owned);
        if target != self.node {
            self.let_go();
            if target.is_some() {
                // Captured playing belongs to the track it was played on.
                self.capture.clear();
            }
            self.node = target;
        }
        if self
            .step
            .as_ref()
            .is_some_and(|s| self.node.as_deref() != Some(s.node.as_str()))
        {
            // The selection moved off the clip's track.
            self.step = None;
        }
        if ctx.egui_wants_keyboard_input() {
            // Typing a command: a key's release may never reach us.
            self.let_go();
            return;
        }
        let events: Vec<(egui::Key, bool, egui::Modifiers)> = ctx.input(|i| {
            let mut v = Vec::new();
            for e in &i.events {
                match e {
                    egui::Event::Key {
                        key,
                        pressed,
                        modifiers,
                        ..
                    } => v.push((*key, *pressed, *modifiers)),
                    egui::Event::WindowFocused(false) => {
                        v.push((egui::Key::Escape, false, egui::Modifiers::NONE))
                    }
                    _ => {}
                }
            }
            v
        });
        for (key, pressed, m) in events {
            if key == egui::Key::Escape && !pressed {
                self.let_go();
                continue;
            }
            // A release counts whatever the modifiers: a missed one sticks.
            if pressed && !self.takes(key, m) {
                continue;
            }
            if pressed && self.step_key_down(name(key)) {
                continue;
            }
            if let Some(i) = self.pad_key(key) {
                self.pad(i, pressed);
                continue;
            }
            let Some(t) = self.typing.as_mut() else {
                continue;
            };
            let played = if pressed {
                t.press(name(key))
            } else {
                t.release(name(key))
            };
            if let Some(p) = played {
                let sent = self.send(p);
                if let (Some(st), true) = (self.step.as_mut(), p.velocity > 0) {
                    st.input.press(sent, p.velocity);
                }
            }
            if !pressed && self.nothing_held() {
                self.write_step();
            }
        }
    }

    /// Step input's own keys (lengths, rest, tie, back). True if taken.
    fn step_key_down(&mut self, key: &str) -> bool {
        let Some(st) = self.step.as_mut() else {
            return false;
        };
        if let Some(l) = StepInput::length_for(key) {
            st.input.set_length(l);
            return true;
        }
        match key {
            "Right" => st.input.rest(),
            "Left" => st.input.back(),
            "Q" => {
                let line = st.input.tie().command(&crate::app::quote(&st.clip));
                self.push_line(line);
            }
            _ => return false,
        }
        true
    }

    fn push_line(&mut self, line: String) {
        if self.lines.len() < MAX_LINES {
            self.lines.push(line);
        }
    }

    /// Notes for the shell to play, oldest first.
    pub fn take(&mut self) -> Vec<LiveNote> {
        std::mem::take(&mut self.out)
    }

    fn let_go(&mut self) {
        if let Some(t) = self.typing.as_mut() {
            for p in t.release_all() {
                self.send(p);
            }
        }
        self.lift();
        self.release_pads();
        if let Some(s) = self.step.as_mut() {
            s.input.cancel();
        }
    }

    /// A key of a MIDI keyboard went down, or up with velocity 0, so many
    /// seconds ago. The engine plays it already; here it's written down, for
    /// a recording and for Capture. `node` is the track that hears it, `now`
    /// the window's clock.
    pub fn heard(&mut self, node: &str, (pitch, velocity): (u8, u8), now: f64, ago: f64) {
        if self.node.as_deref() != Some(node) {
            self.let_go();
            self.capture.clear();
            self.node = Some(node.to_owned());
        }
        let ago = if ago.is_finite() {
            ago.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.now = self.now.max(now);
        // Never before the last one: a key that isn't let go of would sound on.
        let at = (now - ago).max(self.capture.last());
        self.capture.note(at, pitch, velocity);
        if let Some(t) = &mut self.take {
            t.note_before(node, pitch, velocity, ago);
        }
    }

    /// Queue `p` for the shell; returns the pitch sent (scale lock applied).
    fn send(&mut self, p: Played) -> u8 {
        if self.sent.len() < 128 {
            self.sent = vec![None; 128];
        }
        let slot = usize::from(p.pitch.min(127));
        let pitch = if p.velocity > 0 {
            let to = self.lock.map_or(p.pitch, |l| l.snap(p.pitch));
            self.sent[slot] = Some(to);
            to
        } else {
            self.sent[slot].take().unwrap_or(p.pitch)
        };
        self.queue(pitch, p.velocity);
        pitch
    }

    /// Queue a note for the shell (and capture) on the track being played.
    fn queue(&mut self, pitch: u8, velocity: u8) {
        let p = Played { pitch, velocity };
        let Some(node) = self.node.clone() else {
            return;
        };
        self.capture.note(self.now, pitch, p.velocity);
        if let Some(t) = &mut self.take {
            t.note(&node, pitch, velocity);
        }
        if self.out.len() >= MAX_PENDING {
            // Full: no new notes, and a release only if that pitch isn't
            // already released, so the queue stays bounded.
            if p.velocity > 0 {
                return;
            }
            let last = self
                .out
                .iter()
                .rev()
                .find(|n| n.pitch == p.pitch && n.node == node);
            if last.is_some_and(|n| n.velocity == 0) {
                return;
            }
        }
        self.out.push(LiveNote {
            node,
            pitch: p.pitch,
            velocity: p.velocity,
        });
    }
}

fn step_key(key: &str) -> bool {
    StepInput::length_for(key).is_some() || matches!(key, "Left" | "Right" | "Q")
}

/// A step length as a note value ("1/8"), or in ticks when it isn't one.
pub fn length_name(t: i64) -> String {
    const NAMES: [&str; 6] = ["1/1", "1/2", "1/4", "1/8", "1/16", "1/32"];
    LENGTHS
        .iter()
        .zip(NAMES)
        .find(|((_, l), _)| *l == t)
        .map_or_else(|| format!("{t}t"), |(_, n)| n.to_string())
}

/// Ticks as beats from the clip's start, counted from 1 ("1", "2.5").
fn beats(t: i64) -> String {
    let b = 1.0 + t as f64 / TICKS_PER_QUARTER as f64;
    let s = format!("{b:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn name(key: egui::Key) -> &'static str {
    match key {
        egui::Key::Semicolon => ";",
        k => crate::edit::key_name(k),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_120() -> bl_model::TempoMap {
        bl_model::TempoMap::steady(120.0, Default::default(), 48_000)
    }
    use egui::{Event, Key, Modifiers};

    fn song() -> (bl_web::Session, String) {
        let mut s = bl_web::Session::empty().unwrap();
        s.run("track.add instrument Keys", 0).unwrap();
        s.run("track.add audio Vox", 0).unwrap();
        let id = s.view().nodes[0].id.clone();
        (s, id)
    }

    fn key(k: Key, pressed: bool) -> Event {
        Event::Key {
            key: k,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    /// One frame with these events; the notes stay queued.
    fn feed(live: &mut Live, view: &SongView, sel: Option<&str>, events: Vec<Event>) {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |_| live.frame(&ctx, view, sel));
        out.textures_delta.clear();
    }

    fn run(
        live: &mut Live,
        view: &SongView,
        sel: Option<&str>,
        events: Vec<Event>,
    ) -> Vec<LiveNote> {
        feed(live, view, sel, events);
        live.take()
    }

    #[test]
    fn typing_plays_the_selected_instrument_track() {
        let (s, keys) = song();
        let v = s.view();
        let mut l = Live::default();
        assert!(
            run(&mut l, &v, Some(&keys), vec![key(Key::A, true)]).is_empty(),
            "off by default"
        );
        l.set(Some(true));
        let out = run(
            &mut l,
            &v,
            Some(&keys),
            vec![key(Key::A, true), key(Key::A, false)],
        );
        let got: Vec<_> = out
            .iter()
            .map(|n| (n.node == keys, n.pitch, n.velocity))
            .collect();
        assert_eq!(got, [(true, 60, 100), (true, 60, 0)]);
        assert_eq!(l.status().as_deref(), Some("♪ C4 · 100"));
    }

    #[test]
    fn scale_lock_moves_typed_notes_and_their_releases_follow() {
        let (mut s, keys) = song();
        s.run("scale.lock C major", 0).unwrap();
        let v = s.view();
        let mut l = Live::default();
        l.set(Some(true));
        // W is C#: locked to C major it plays C.
        let out = run(&mut l, &v, Some(&keys), vec![key(Key::W, true)]);
        assert_eq!(out[0].pitch, 60);
        // The lock goes off while the key is held: the release still matches.
        s.run("scale.lock off", 0).unwrap();
        let v = s.view();
        let out = run(&mut l, &v, Some(&keys), vec![key(Key::W, false)]);
        assert_eq!(
            out,
            [LiveNote {
                node: keys.clone(),
                pitch: 60,
                velocity: 0
            }]
        );
        let out = run(&mut l, &v, Some(&keys), vec![key(Key::W, true)]);
        assert_eq!(out[0].pitch, 61);
    }

    #[test]
    fn nothing_plays_without_an_instrument_track_selected() {
        let (s, _) = song();
        let v = s.view();
        let vox = v.nodes[1].id.clone();
        let mut l = Live::default();
        l.set(Some(true));
        assert!(run(&mut l, &v, Some(&vox), vec![key(Key::A, true)]).is_empty());
        assert!(run(&mut l, &v, None, vec![key(Key::S, true)]).is_empty());
    }

    #[test]
    fn held_notes_are_let_go_when_a_release_could_be_missed() {
        let (s, keys) = song();
        let v = s.view();
        let mut l = Live::default();
        l.set(Some(true));
        // Selection moves away.
        run(
            &mut l,
            &v,
            Some(&keys),
            vec![key(Key::A, true), key(Key::D, true)],
        );
        let out = run(&mut l, &v, None, vec![]);
        assert_eq!(out.iter().filter(|n| n.velocity == 0).count(), 2);
        // Focus lost.
        run(&mut l, &v, Some(&keys), vec![key(Key::A, true)]);
        let out = run(&mut l, &v, Some(&keys), vec![Event::WindowFocused(false)]);
        assert_eq!(
            out,
            [LiveNote {
                node: keys.clone(),
                pitch: 60,
                velocity: 0
            }]
        );
        // Turned off.
        run(&mut l, &v, Some(&keys), vec![key(Key::G, true)]);
        l.set(Some(false));
        assert_eq!(
            l.take(),
            [LiveNote {
                node: keys.clone(),
                pitch: 67,
                velocity: 0
            }]
        );
        assert!(!l.on());
    }

    #[test]
    fn edit_keys_with_command_are_left_alone_but_their_releases_still_count() {
        let (s, keys) = song();
        let v = s.view();
        let mut l = Live::default();
        l.set(Some(true));
        assert!(!l.takes(Key::A, Modifiers::COMMAND));
        assert!(l.takes(Key::Semicolon, Modifiers::NONE));
        assert!(
            !l.takes(Key::Space, Modifiers::NONE),
            "space still plays and stops"
        );
        run(&mut l, &v, Some(&keys), vec![key(Key::A, true)]);
        let up = Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        assert_eq!(run(&mut l, &v, Some(&keys), vec![up]).len(), 1);
    }

    #[test]
    fn step_input_writes_chords_rests_and_ties_as_commands() {
        let (mut s, keys) = song();
        s.run("clip.new Keys 0 2s", 0).unwrap();
        let v = s.view();
        let clip = v.nodes[0].clips[0].id.clone();
        let mut l = Live::default();
        l.step_on(clip.clone(), keys.clone(), 0, 480);
        assert!(l.on(), "musical typing comes on with it");
        // A chord: A and D down, both up.
        let out = run(
            &mut l,
            &v,
            Some(&keys),
            vec![
                key(Key::A, true),
                key(Key::D, true),
                key(Key::A, false),
                key(Key::D, false),
            ],
        );
        assert_eq!(out.len(), 4, "the chord sounds as it's written");
        // Length 3 (a quarter), a rest, a tie, a note.
        feed(
            &mut l,
            &v,
            Some(&keys),
            vec![
                key(Key::Num3, true),
                key(Key::ArrowRight, true),
                key(Key::Q, true),
                key(Key::G, true),
                key(Key::G, false),
            ],
        );
        let q = crate::app::quote(&clip);
        assert_eq!(
            l.take_commands(),
            [
                format!("note.step {q} 0t 480t 60,64 --vel 100"),
                format!("note.step {q} 1440t 960t tie"),
                format!("note.step {q} 2400t 960t 67 --vel 100"),
            ]
        );
        for c in [
            format!("note.step {q} 0t 480t 60,64 --vel 100"),
            format!("note.step {q} 2400t 960t 67 --vel 100"),
        ] {
            s.run(&c, 0).unwrap();
        }
        assert!(l.status().unwrap().contains("STEP 1/4 at 4.5"));
        // Moving the selection away ends step input.
        run(&mut l, &v, None, vec![]);
        assert!(!l.stepping() && l.on());
    }

    #[test]
    fn capture_keeps_what_was_played_as_a_clip() {
        let (mut s, keys) = song();
        let v = s.view();
        let mut l = Live::default();
        l.set(Some(true));
        assert!(l.capture_line(&at_120(), 0).is_err(), "no track yet");
        let at = |l: &mut Live, t: f64, events: Vec<Event>| {
            let ctx = egui::Context::default();
            let input = egui::RawInput {
                time: Some(t),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |_| l.frame(&ctx, &v, Some(&keys)));
            out.textures_delta.clear();
        };
        at(&mut l, 1.0, vec![]);
        assert!(l.capture_line(&at_120(), 0).is_err(), "nothing played");
        at(&mut l, 2.0, vec![key(Key::A, true)]);
        at(&mut l, 2.5, vec![key(Key::A, false), key(Key::D, true)]);
        at(&mut l, 3.0, vec![]);
        let line = l.capture_line(&at_120(), 48_000).unwrap();
        assert_eq!(
            line,
            format!(
                "clip.capture {} 48000 60:0:960:100,64:960:960:100",
                crate::app::quote(&keys)
            ),
            "D is still held: it ends now"
        );
        let m = s.run(&line, 0).unwrap();
        assert!(m.contains("captured 2 notes"), "{m}");
        assert!(l.capture_line(&at_120(), 0).is_err(), "taken once");
    }

    #[test]
    fn a_chord_cut_short_by_lost_focus_writes_nothing() {
        let (mut s, keys) = song();
        s.run("clip.new Keys 0 2s", 0).unwrap();
        let v = s.view();
        let clip = v.nodes[0].clips[0].id.clone();
        let mut l = Live::default();
        l.step_on(clip, keys.clone(), 0, 960);
        let out = run(
            &mut l,
            &v,
            Some(&keys),
            vec![key(Key::A, true), Event::WindowFocused(false)],
        );
        assert_eq!(out.last().map(|n| n.velocity), Some(0));
        run(&mut l, &v, Some(&keys), vec![key(Key::A, false)]);
        assert!(l.take_commands().is_empty());
    }

    #[test]
    fn a_flood_of_keys_is_capped_but_releases_get_through() {
        let (s, keys) = song();
        let v = s.view();
        let mut l = Live::default();
        l.set(Some(true));
        // Nobody takes the notes: the shell is stuck.
        let keys_ = [Key::A, Key::S, Key::D, Key::W];
        for i in 0..2000 {
            let k = keys_[i % keys_.len()];
            feed(&mut l, &v, Some(&keys), vec![key(k, true), key(k, false)]);
        }
        assert!(l.out.len() <= MAX_PENDING + 128, "bounded: {}", l.out.len());
        for p in [60, 62, 64, 61] {
            let last = l.out.iter().rev().find(|n| n.pitch == p).unwrap();
            assert_eq!(last.velocity, 0, "pitch {p} ends released");
        }
    }

    #[test]
    fn number_keys_play_chord_pads_without_musical_typing_and_never_stick() {
        let (mut s, keys) = song();
        s.run("scale.lock \"A minor\"", 0).unwrap();
        let v = s.view();
        let mut l = Live::default();
        l.pads_set(None, None, None, None);
        feed(&mut l, &v, Some(&keys), vec![]);
        assert!(l.pads_set(Some(true), None, None, None).contains("A minor"));
        assert!(!l.on(), "pads need no musical typing");
        let out = run(&mut l, &v, Some(&keys), vec![key(Key::Num1, true)]);
        let mut on: Vec<u8> = out.iter().map(|n| n.pitch).collect();
        on.sort_unstable();
        assert_eq!(on, [57, 60, 64], "A minor in octave 3");
        // Voicing changes while held: the release still matches.
        l.pads_set(Some(true), Some(true), Some(2), Some(5));
        let out = run(&mut l, &v, Some(&keys), vec![key(Key::Num1, false)]);
        let mut off: Vec<u8> = out.iter().map(|n| n.pitch).collect();
        off.sort_unstable();
        assert_eq!(off, [57, 60, 64]);
        assert!(out.iter().all(|n| n.velocity == 0));
        // Lost focus and closing let go of every pad.
        run(
            &mut l,
            &v,
            Some(&keys),
            vec![key(Key::Num2, true), key(Key::Num5, true)],
        );
        let out = run(&mut l, &v, Some(&keys), vec![Event::WindowFocused(false)]);
        assert_eq!(
            out.iter().filter(|n| n.velocity == 0).count(),
            8,
            "two sevenths"
        );
        run(&mut l, &v, Some(&keys), vec![key(Key::Num3, true)]);
        l.pads_set(Some(false), None, None, None);
        assert!(l.take().iter().all(|n| n.velocity == 0));
        assert!(!l.takes(Key::Num3, Modifiers::NONE), "closed: keys go back");
        // No instrument track selected: nothing plays.
        l.pads_set(Some(true), None, None, None);
        assert!(run(&mut l, &v, None, vec![key(Key::Num1, true)]).is_empty());
    }

    #[test]
    fn a_pad_writes_its_chord_as_a_step() {
        let (mut s, keys) = song();
        s.run("clip.new Keys 0 2s", 0).unwrap();
        let v = s.view();
        let clip = v.nodes[0].clips[0].id.clone();
        let mut l = Live::default();
        l.pads_set(Some(true), None, None, None);
        l.step_on(clip, keys.clone(), 0, 960);
        run(&mut l, &v, Some(&keys), vec![key(Key::Num8, true)]);
        assert!(l.take_commands().is_empty(), "written when let go");
        run(&mut l, &v, Some(&keys), vec![key(Key::Num8, false)]);
        let lines = l.take_commands();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].contains(" 60,64,67 "),
            "C major an octave up: {}",
            lines[0]
        );
        // 1-6 still set the step length while stepping.
        assert!(!l.takes(Key::Num2, Modifiers::NONE) || l.stepping());
    }
}
