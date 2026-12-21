//! Musical typing in the window (M4): while `keys.musical` is on, the
//! computer keyboard plays the selected instrument track. The key map and
//! the never-stick rules are bl-edit's [`MusicalTyping`]; this file turns
//! the window's key events into notes for the shell to play, and lets go
//! of every held note whenever a release could be missed: typing turned
//! off, the selection moving to another track, the command line taking the
//! keyboard, or the window losing focus.

use bl_edit::capture::Capture;
use bl_edit::musical::{MusicalTyping, Played};
use bl_edit::step::{StepInput, LENGTHS};
use bl_model::TICKS_PER_QUARTER;
use bl_web::SongView;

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
    /// This frame's time, in seconds.
    now: f64,
}

impl Live {
    pub fn on(&self) -> bool {
        self.typing.is_some()
    }

    /// Turn musical typing on, off or over (`None`); the window's answer.
    pub fn set(&mut self, on: Option<bool>) -> String {
        let on = on.unwrap_or(!self.on());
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
    pub fn capture_line(&mut self, bpm: f64, position: i64) -> Result<String, String> {
        let Some(node) = self.node.clone() else {
            return Err("Select an instrument track and play something first".into());
        };
        let notes = self.capture.notes(self.now, bpm);
        if notes.is_empty() {
            return Err("Nothing played on this track in the last minute".into());
        }
        let spec: Vec<String> = notes
            .iter()
            .map(|n| format!("{}:{}:{}:{}", n.pitch, n.start, n.length, n.velocity))
            .collect();
        self.capture.clear();
        Ok(format!(
            "clip.capture {} {} {}",
            crate::app::quote(&node),
            position.max(0),
            spec.join(",")
        ))
    }

    /// Commands for the window to run, oldest first.
    pub fn take_commands(&mut self) -> Vec<String> {
        std::mem::take(&mut self.lines)
    }

    /// Whether musical typing takes this key now (so the edit keys don't).
    pub fn takes(&self, key: egui::Key, m: egui::Modifiers) -> bool {
        self.on()
            && !m.command
            && !m.alt
            && !m.ctrl
            && (MusicalTyping::uses(name(key)) || (self.stepping() && step_key(name(key))))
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
        if !self.on() {
            return;
        }
        self.lock = view.scale_lock;
        self.now = ctx.input(|i| i.time);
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
            let Some(t) = self.typing.as_mut() else {
                return;
            };
            let played = if pressed {
                t.press(name(key))
            } else {
                t.release(name(key))
            };
            let all_up = t.held().next().is_none();
            if let Some(p) = played {
                let sent = self.send(p);
                if let (Some(st), true) = (self.step.as_mut(), p.velocity > 0) {
                    st.input.press(sent, p.velocity);
                }
            }
            if !pressed && all_up {
                if let Some(st) = self.step.as_mut() {
                    if let Some(step) = st.input.all_up() {
                        let line = step.command(&crate::app::quote(&st.clip));
                        self.push_line(line);
                    }
                }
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
        if let Some(s) = self.step.as_mut() {
            s.input.cancel();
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
        let p = Played { pitch, ..p };
        let Some(node) = self.node.clone() else {
            return pitch;
        };
        self.capture.note(self.now, pitch, p.velocity);
        if self.out.len() >= MAX_PENDING {
            // Full: no new notes, and a release only if that pitch isn't
            // already released, so the queue stays bounded.
            if p.velocity > 0 {
                return pitch;
            }
            let last = self
                .out
                .iter()
                .rev()
                .find(|n| n.pitch == p.pitch && n.node == node);
            if last.is_some_and(|n| n.velocity == 0) {
                return pitch;
            }
        }
        self.out.push(LiveNote {
            node,
            pitch: p.pitch,
            velocity: p.velocity,
        });
        pitch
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
        assert!(l.capture_line(120.0, 0).is_err(), "no track yet");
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
        assert!(l.capture_line(120.0, 0).is_err(), "nothing played");
        at(&mut l, 2.0, vec![key(Key::A, true)]);
        at(&mut l, 2.5, vec![key(Key::A, false), key(Key::D, true)]);
        at(&mut l, 3.0, vec![]);
        let line = l.capture_line(120.0, 48_000).unwrap();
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
        assert!(l.capture_line(120.0, 0).is_err(), "taken once");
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
}
