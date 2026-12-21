//! Musical typing in the window (M4): while `keys.musical` is on, the
//! computer keyboard plays the selected instrument track. The key map and
//! the never-stick rules are bl-edit's [`MusicalTyping`]; this file turns
//! the window's key events into notes for the shell to play, and lets go
//! of every held note whenever a release could be missed: typing turned
//! off, the selection moving to another track, the command line taking the
//! keyboard, or the window losing focus.

use bl_edit::musical::{MusicalTyping, Played};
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
            "Musical typing off".into()
        }
    }

    /// Whether musical typing takes this key now (so the edit keys don't).
    pub fn takes(&self, key: egui::Key, m: egui::Modifiers) -> bool {
        self.on() && !m.command && !m.alt && !m.ctrl && MusicalTyping::uses(name(key))
    }

    /// What the transport shows while it's on, e.g. "♪ C4 · 100".
    pub fn status(&self) -> Option<String> {
        self.typing.as_ref().map(|t| {
            format!(
                "♪ {} · {}",
                bl_model::pitch_name(((i16::from(t.octave()) + 1) * 12).clamp(0, 127) as u8),
                t.velocity()
            )
        })
    }

    /// Read this frame's keys. `selected` is the selected track's id.
    pub fn frame(&mut self, ctx: &egui::Context, view: &SongView, selected: Option<&str>) {
        if !self.on() {
            return;
        }
        self.lock = view.scale_lock;
        let target = selected
            .filter(|id| {
                view.nodes
                    .iter()
                    .any(|n| n.id == *id && n.kind == "instrument_track")
            })
            .map(str::to_owned);
        if target != self.node {
            self.let_go();
            self.node = target;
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
            let Some(t) = self.typing.as_mut() else {
                return;
            };
            let played = if pressed {
                t.press(name(key))
            } else {
                t.release(name(key))
            };
            if let Some(p) = played {
                self.send(p);
            }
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
    }

    fn send(&mut self, p: Played) {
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
            return;
        };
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
