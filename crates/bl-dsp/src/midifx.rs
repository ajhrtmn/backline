//! MIDI FX (M4): note events in, note events out, in an instrument track's
//! MIDI FX slots before its instrument. Four stock ones: transpose, chord,
//! velocity and an arpeggiator. All original, all rules (no randomness).
//!
//! The rule every MIDI FX keeps, which the stuck-note fuzz checks: a note
//! it sends is always released, whatever happens in between (a setting
//! turned while keys are held, the same key twice, a flood of events, all
//! notes off). Each one remembers what it sent for every input pitch
//! ([`NoteMap`]), so a note-off releases exactly what its note-on started,
//! and an output pitch two inputs share is released only when both let go.
//!
//! Nothing here allocates once made: events go into fixed [`Events`]
//! buffers of [`MAX_EVENTS`] and the chain ping-pongs between two of them.

use crate::clamped;
use crate::{p, Host, Law, NoteEvent, PluginSpec, MAX_EVENTS};

/// MIDI FX slots on one instrument track.
pub const MAX_MIDI_FX: usize = 4;

/// A fixed-size buffer of note events. A note-off that doesn't fit sets
/// [`Events::lost_off`], and whoever plays the buffer must then release
/// everything (as the bridge does), so a full buffer can't strand a note.
pub struct Events {
    buf: Box<[NoteEvent]>,
    len: usize,
    lost_off: bool,
}

impl Default for Events {
    fn default() -> Self {
        Events {
            buf: vec![NoteEvent::off(0, 0); MAX_EVENTS].into_boxed_slice(),
            len: 0,
            lost_off: false,
        }
    }
}

impl Events {
    pub fn clear(&mut self) {
        self.len = 0;
        self.lost_off = false;
    }
    /// Add an event; false when full (an off that didn't fit is remembered).
    pub fn push(&mut self, e: NoteEvent) -> bool {
        match self.buf.get_mut(self.len) {
            Some(slot) => {
                *slot = e;
                self.len += 1;
                true
            }
            None => {
                if !e.is_on() {
                    self.lost_off = true;
                }
                false
            }
        }
    }
    pub fn as_slice(&self) -> &[NoteEvent] {
        &self.buf[..self.len]
    }
    /// A note-off was dropped: release everything downstream.
    pub fn lost_off(&self) -> bool {
        self.lost_off
    }
    fn sort(&mut self) {
        let s = &mut self.buf[..self.len];
        if !s.windows(2).all(|w| w[0].frame <= w[1].frame) {
            // Stable, in place: an off and an on at one frame keep their order.
            insertion_sort_by_frame(s);
        }
    }
}

/// Stable and allocation-free (std's stable sort allocates).
pub(crate) fn insertion_sort_by_frame(s: &mut [NoteEvent]) {
    for i in 1..s.len() {
        let mut j = i;
        while j > 0 && s[j - 1].frame > s[j].frame {
            s.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// Most output notes one input note may start (a chord's size).
const MAX_FAN: usize = 8;

/// What a MIDI FX sent for each input pitch, and how many inputs hold
/// each output pitch, so offs always match ons.
pub struct NoteMap {
    outs: [[u8; MAX_FAN]; 128],
    fan: [u8; 128],
    count: [u16; 128],
}

impl Default for NoteMap {
    fn default() -> Self {
        NoteMap {
            outs: [[0; MAX_FAN]; 128],
            fan: [0; 128],
            count: [0; 128],
        }
    }
}

impl NoteMap {
    /// Input `pitch` starts the notes `to` (in range only, at most
    /// [`MAX_FAN`]). A second press of a held key releases the first.
    pub fn press(
        &mut self,
        frame: u32,
        pitch: u8,
        velocity: u8,
        to: impl IntoIterator<Item = i32>,
        out: &mut Events,
    ) {
        let i = usize::from(pitch.min(127));
        self.release(frame, pitch, out);
        let mut n = 0;
        for t in to {
            if n >= MAX_FAN {
                break;
            }
            let Ok(t) = u8::try_from(t) else { continue };
            if t > 127 || self.outs[i][..n].contains(&t) {
                continue;
            }
            if out.push(NoteEvent::on(frame, t, velocity.max(1))) {
                self.outs[i][n] = t;
                self.count[usize::from(t)] += 1;
                n += 1;
            }
        }
        self.fan[i] = n as u8;
    }

    /// Input `pitch` let go: release what it started.
    pub fn release(&mut self, frame: u32, pitch: u8, out: &mut Events) {
        let i = usize::from(pitch.min(127));
        for k in 0..usize::from(self.fan[i]) {
            let t = self.outs[i][k];
            let c = &mut self.count[usize::from(t)];
            *c = c.saturating_sub(1);
            if *c == 0 {
                out.push(NoteEvent::off(frame, t));
            }
        }
        self.fan[i] = 0;
    }

    /// Release everything sent, at `frame`.
    pub fn release_all(&mut self, frame: u32, out: &mut Events) {
        for p in 0..128u8 {
            self.release(frame, p, out);
        }
    }

    /// Forget everything without sending (the instrument was silenced).
    pub fn reset(&mut self) {
        self.fan = [0; 128];
        self.count = [0; 128];
    }

    /// Output pitches on now.
    pub fn sounding(&self) -> usize {
        self.count.iter().filter(|c| **c > 0).count()
    }
}

/// A MIDI FX, ready to run on the audio thread.
pub trait MidiFx: Send {
    /// Set parameter `index` (from its [`PluginSpec`]); clamped, unknown ignored.
    fn set(&mut self, index: usize, value: f32);
    /// The song's tempo, for anything timed in beats.
    fn set_tempo(&mut self, _bpm: f32) {}
    /// Turn one block of `frames` frames' `input` (in frame order) into
    /// `out` (cleared by the caller). Audio thread.
    fn process(&mut self, input: &[NoteEvent], frames: u32, out: &mut Events);
    /// Release every note this has sent, at frame 0 (transport stop).
    fn all_notes_off(&mut self, out: &mut Events);
    /// Forget every note without sending anything (after a silence).
    fn reset(&mut self);
    /// Output notes on now.
    fn sounding(&self) -> usize;
}

// ---- transpose -------------------------------------------------------

struct Transpose {
    semis: i32,
    map: NoteMap,
}

impl MidiFx for Transpose {
    fn set(&mut self, index: usize, value: f32) {
        if index == 0 {
            const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::MIDI_FX, "transpose");
            self.semis = clamped(PARAMS, 0, value).round() as i32;
        }
    }
    fn process(&mut self, input: &[NoteEvent], _frames: u32, out: &mut Events) {
        for e in input {
            if e.is_on() {
                let to = i32::from(e.pitch) + self.semis;
                self.map.press(e.frame, e.pitch, e.velocity, [to], out);
            } else {
                self.map.release(e.frame, e.pitch, out);
            }
        }
    }
    fn all_notes_off(&mut self, out: &mut Events) {
        self.map.release_all(0, out);
    }
    fn reset(&mut self) {
        self.map.reset();
    }
    fn sounding(&self) -> usize {
        self.map.sounding()
    }
}

// ---- chord -----------------------------------------------------------

/// Chord shapes, as semitones above the played note.
pub const CHORD_SHAPES: &[&str] = &[
    "Major", "Minor", "Sus2", "Sus4", "Power", "Dom7", "Maj7", "Min7", "Dim", "Aug", "Octaves",
];

fn chord_intervals(shape: usize) -> &'static [i32] {
    match shape {
        0 => &[0, 4, 7],
        1 => &[0, 3, 7],
        2 => &[0, 2, 7],
        3 => &[0, 5, 7],
        4 => &[0, 7, 12],
        5 => &[0, 4, 7, 10],
        6 => &[0, 4, 7, 11],
        7 => &[0, 3, 7, 10],
        8 => &[0, 3, 6],
        9 => &[0, 4, 8],
        _ => &[0, 12],
    }
}

struct Chord {
    shape: usize,
    inversion: usize,
    map: NoteMap,
}

impl Chord {
    fn notes(&self, root: i32) -> impl Iterator<Item = i32> + '_ {
        let iv = chord_intervals(self.shape);
        let inv = self.inversion.min(iv.len() - 1);
        // An inversion lifts the lowest notes an octave.
        iv.iter()
            .enumerate()
            .map(move |(k, s)| root + s + if k < inv { 12 } else { 0 })
    }
}

impl MidiFx for Chord {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::MIDI_FX, "chord");
        let v = clamped(PARAMS, index, value).round() as usize;
        match index {
            0 => self.shape = v,
            1 => self.inversion = v,
            _ => {}
        }
    }
    fn process(&mut self, input: &[NoteEvent], _frames: u32, out: &mut Events) {
        for e in input {
            if e.is_on() {
                let mut to = [0i32; MAX_FAN];
                let mut n = 0;
                for t in self.notes(i32::from(e.pitch)).take(MAX_FAN) {
                    to[n] = t;
                    n += 1;
                }
                self.map
                    .press(e.frame, e.pitch, e.velocity, to[..n].iter().copied(), out);
            } else {
                self.map.release(e.frame, e.pitch, out);
            }
        }
    }
    fn all_notes_off(&mut self, out: &mut Events) {
        self.map.release_all(0, out);
    }
    fn reset(&mut self) {
        self.map.reset();
    }
    fn sounding(&self) -> usize {
        self.map.sounding()
    }
}

// ---- velocity --------------------------------------------------------

struct Velocity {
    scale: f32,
    offset: f32,
    fixed: u8,
    map: NoteMap,
}

impl Velocity {
    fn shape(&self, v: u8) -> u8 {
        if self.fixed > 0 {
            return self.fixed;
        }
        // Never 0: a note-on with velocity 0 would be a note-off.
        (f32::from(v) * self.scale / 100.0 + self.offset)
            .round()
            .clamp(1.0, 127.0) as u8
    }
}

impl MidiFx for Velocity {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::MIDI_FX, "velocity");
        let v = clamped(PARAMS, index, value);
        match index {
            0 => self.scale = v,
            1 => self.offset = v,
            2 => self.fixed = v.round() as u8,
            _ => {}
        }
    }
    fn process(&mut self, input: &[NoteEvent], _frames: u32, out: &mut Events) {
        for e in input {
            if e.is_on() {
                let v = self.shape(e.velocity);
                self.map
                    .press(e.frame, e.pitch, v, [i32::from(e.pitch)], out);
            } else {
                self.map.release(e.frame, e.pitch, out);
            }
        }
    }
    fn all_notes_off(&mut self, out: &mut Events) {
        self.map.release_all(0, out);
    }
    fn reset(&mut self) {
        self.map.reset();
    }
    fn sounding(&self) -> usize {
        self.map.sounding()
    }
}

// ---- arpeggiator -----------------------------------------------------

pub const ARP_MODES: &[&str] = &["Up", "Down", "Up-down", "As played"];
pub const ARP_RATES: &[&str] = &["1/4", "1/8", "1/8T", "1/16", "1/16T", "1/32"];

/// Beats per step for each rate.
fn arp_beats(rate: usize) -> f64 {
    match rate {
        0 => 1.0,
        1 => 0.5,
        2 => 1.0 / 3.0,
        3 => 0.25,
        4 => 1.0 / 6.0,
        _ => 0.125,
    }
}

/// Keys an arpeggiator follows at once; more are ignored (and so are their offs).
const ARP_HELD: usize = 32;

struct Arp {
    sample_rate: f64,
    bpm: f64,
    mode: usize,
    rate: usize,
    octaves: i32,
    gate: f64,
    /// Held keys in the order pressed, with their velocities.
    held: [(u8, u8); ARP_HELD],
    n_held: usize,
    /// The note sounding now, and frames until it ends.
    on: Option<u8>,
    off_in: f64,
    /// Frames until the next step (0 = step now).
    next_in: f64,
    step: usize,
}

impl Arp {
    fn step_frames(&self) -> f64 {
        (arp_beats(self.rate) * 60.0 / self.bpm * self.sample_rate).max(1.0)
    }

    /// The note for step `k` of the current pattern, and its velocity.
    fn note_at(&self, k: usize) -> Option<(i32, u8)> {
        if self.n_held == 0 {
            return None;
        }
        let mut keys = [(0u8, 0u8); ARP_HELD];
        keys[..self.n_held].copy_from_slice(&self.held[..self.n_held]);
        let keys = &mut keys[..self.n_held];
        if self.mode != 3 {
            insertion_sort_keys(keys);
        }
        let n = keys.len() * self.octaves.max(1) as usize;
        let up = |i: usize| {
            let (p, v) = keys[i % keys.len()];
            (i32::from(p) + 12 * (i / keys.len()) as i32, v)
        };
        let len = match self.mode {
            2 if n > 1 => 2 * n - 2,
            _ => n,
        };
        let i = k % len;
        Some(match self.mode {
            1 => up(n - 1 - i),
            2 if i >= n => up(2 * n - 2 - i),
            _ => up(i),
        })
    }

    fn stop(&mut self, frame: u32, out: &mut Events) {
        if let Some(p) = self.on.take() {
            out.push(NoteEvent::off(frame, p));
        }
    }

    fn key(&mut self, e: NoteEvent, out: &mut Events) {
        let at = self.held[..self.n_held]
            .iter()
            .position(|(p, _)| *p == e.pitch);
        if e.is_on() {
            match at {
                Some(i) => self.held[i].1 = e.velocity,
                None if self.n_held < ARP_HELD => {
                    if self.n_held == 0 {
                        // The first key starts the pattern on this frame.
                        self.step = 0;
                        self.next_in = 0.0;
                    }
                    self.held[self.n_held] = (e.pitch, e.velocity);
                    self.n_held += 1;
                }
                None => {}
            }
        } else if let Some(i) = at {
            self.held.copy_within(i + 1..self.n_held, i);
            self.n_held -= 1;
            if self.n_held == 0 {
                self.stop(e.frame, out);
            }
        }
    }
}

fn insertion_sort_keys(s: &mut [(u8, u8)]) {
    for i in 1..s.len() {
        let mut j = i;
        while j > 0 && s[j - 1].0 > s[j].0 {
            s.swap(j - 1, j);
            j -= 1;
        }
    }
}

impl MidiFx for Arp {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::MIDI_FX, "arp");
        let v = clamped(PARAMS, index, value);
        match index {
            0 => self.mode = v.round() as usize,
            1 => self.rate = v.round() as usize,
            2 => self.octaves = v.round() as i32,
            3 => self.gate = f64::from(v) / 100.0,
            _ => {}
        }
    }
    fn set_tempo(&mut self, bpm: f32) {
        if bpm.is_finite() {
            self.bpm = f64::from(bpm).clamp(20.0, 999.0);
        }
    }
    fn process(&mut self, input: &[NoteEvent], frames: u32, out: &mut Events) {
        let end = f64::from(frames);
        let mut t = 0.0f64;
        let mut ev = input.iter().peekable();
        loop {
            // The next thing to happen: an input event, the end of the
            // sounding note, or the next step; inputs first on a tie.
            let next_ev = ev.peek().map(|e| f64::from(e.frame.min(frames)));
            let off_at = self.on.map(|_| t + self.off_in);
            let step_at = (self.n_held > 0).then_some(t + self.next_in);
            let soonest = [next_ev, off_at, step_at]
                .into_iter()
                .flatten()
                .fold(f64::INFINITY, f64::min);
            if soonest >= end && next_ev.is_none() {
                let dt = end - t;
                self.off_in -= dt;
                self.next_in = (self.next_in - dt).max(0.0);
                return;
            }
            let dt = soonest - t;
            self.off_in -= dt;
            self.next_in = (self.next_in - dt).max(0.0);
            t = soonest;
            let frame = (t as u32).min(frames.saturating_sub(1));
            if next_ev == Some(soonest) {
                if let Some(e) = ev.next() {
                    self.key(*e, out);
                }
            } else if off_at == Some(soonest) {
                self.stop(frame, out);
            } else if let Some((p, v)) = self.note_at(self.step) {
                self.stop(frame, out);
                if let Ok(p) = u8::try_from(p) {
                    if p <= 127 && out.push(NoteEvent::on(frame, p, v.max(1))) {
                        self.on = Some(p);
                    }
                }
                let len = self.step_frames();
                self.off_in = (len * self.gate).clamp(1.0, len);
                self.next_in = len;
                self.step = self.step.wrapping_add(1);
            }
        }
    }
    fn all_notes_off(&mut self, out: &mut Events) {
        self.n_held = 0;
        self.stop(0, out);
    }
    fn reset(&mut self) {
        self.n_held = 0;
        self.on = None;
    }
    fn sounding(&self) -> usize {
        usize::from(self.on.is_some())
    }
}

// ---- catalogue and chain ---------------------------------------------

/// The stock MIDI FX, in browser order.
pub const MIDI_FX: &[PluginSpec] = &[
    PluginSpec {
        kind: "transpose",
        name: "Transpose",
        group: "MIDI FX",
        summary: "Moves every note up or down by semitones",
        generator: false,
        host: Host::Backline,
        params: &[p("semis", "Semitones", -48.0, 48.0, 0.0, "st", Law::Linear)],
    },
    PluginSpec {
        kind: "chord",
        name: "Chord",
        group: "MIDI FX",
        summary: "One key plays a whole chord shape",
        generator: false,
        host: Host::Backline,
        params: &[
            p(
                "shape",
                "Shape",
                0.0,
                10.0,
                0.0,
                "",
                Law::Choice(CHORD_SHAPES),
            ),
            p("inversion", "Inversion", 0.0, 3.0, 0.0, "", Law::Linear),
        ],
    },
    PluginSpec {
        kind: "velocity",
        name: "Velocity",
        group: "MIDI FX",
        summary: "Scales, shifts or fixes how hard notes are played",
        generator: false,
        host: Host::Backline,
        params: &[
            p("scale", "Scale", 0.0, 200.0, 100.0, "%", Law::Linear),
            p("offset", "Offset", -64.0, 64.0, 0.0, "", Law::Linear),
            p("fixed", "Fixed", 0.0, 127.0, 0.0, "", Law::Linear),
        ],
    },
    PluginSpec {
        kind: "arp",
        name: "Arpeggiator",
        group: "MIDI FX",
        summary: "Plays held keys one at a time, in time with the song",
        generator: false,
        host: Host::Backline,
        params: &[
            p("mode", "Mode", 0.0, 3.0, 0.0, "", Law::Choice(ARP_MODES)),
            p("rate", "Rate", 0.0, 5.0, 3.0, "", Law::Choice(ARP_RATES)),
            p("octaves", "Octaves", 1.0, 4.0, 1.0, "", Law::Linear),
            p("gate", "Gate", 5.0, 100.0, 50.0, "%", Law::Linear),
        ],
    },
];

pub fn midi_fx_spec(kind: &str) -> Option<&'static PluginSpec> {
    MIDI_FX.iter().find(|s| s.kind == kind)
}

/// Make the MIDI FX for `kind` at `rate` Hz, with its defaults set.
pub fn make_midi_fx(kind: &str, rate: f64) -> Option<Box<dyn MidiFx>> {
    let s = midi_fx_spec(kind)?;
    let mut fx: Box<dyn MidiFx> = match kind {
        "transpose" => Box::new(Transpose {
            semis: 0,
            map: NoteMap::default(),
        }),
        "chord" => Box::new(Chord {
            shape: 0,
            inversion: 0,
            map: NoteMap::default(),
        }),
        "velocity" => Box::new(Velocity {
            scale: 100.0,
            offset: 0.0,
            fixed: 0,
            map: NoteMap::default(),
        }),
        "arp" => Box::new(Arp {
            sample_rate: f64::from(crate::clamp_rate(rate)),
            bpm: 120.0,
            mode: 0,
            rate: 3,
            octaves: 1,
            gate: 0.5,
            held: [(0, 0); ARP_HELD],
            n_held: 0,
            on: None,
            off_in: 0.0,
            next_in: 0.0,
            step: 0,
        }),
        _ => return None,
    };
    for (n, d) in s.defaults().into_iter().enumerate() {
        fx.set(n, d);
    }
    Some(fx)
}

/// An instrument track's MIDI FX in order, made once (off the audio
/// thread) and run block by block on it.
#[derive(Default)]
pub struct MidiChain {
    fx: Vec<Box<dyn MidiFx>>,
    a: Events,
    b: Events,
}

impl MidiChain {
    /// Add a MIDI FX at the end; false past [`MAX_MIDI_FX`]. Not the audio thread.
    pub fn push(&mut self, fx: Box<dyn MidiFx>) -> bool {
        if self.fx.len() >= MAX_MIDI_FX {
            return false;
        }
        self.fx.reserve_exact(MAX_MIDI_FX - self.fx.len());
        self.fx.push(fx);
        true
    }
    pub fn len(&self) -> usize {
        self.fx.len()
    }
    pub fn is_empty(&self) -> bool {
        self.fx.is_empty()
    }
    pub fn set(&mut self, slot: usize, index: usize, value: f32) {
        if let Some(f) = self.fx.get_mut(slot) {
            f.set(index, value);
        }
    }
    pub fn set_tempo(&mut self, bpm: f32) {
        for f in &mut self.fx {
            f.set_tempo(bpm);
        }
    }

    /// Run `input` through every MIDI FX; the result, in frame order.
    /// With no MIDI FX the input is copied through.
    pub fn process(&mut self, input: &[NoteEvent], frames: u32) -> &Events {
        self.a.clear();
        for e in input {
            self.a.push(*e);
        }
        let mut lost = false;
        for f in &mut self.fx {
            self.b.clear();
            f.process(self.a.as_slice(), frames, &mut self.b);
            self.b.sort();
            lost |= self.b.lost_off;
            std::mem::swap(&mut self.a, &mut self.b);
        }
        self.a.lost_off |= lost;
        &self.a
    }

    /// Every MIDI FX releases what it sent; the caller releases every note
    /// in the instrument too (each FX lets go of everything it sent, so the
    /// offs needn't pass through the later ones).
    pub fn all_notes_off(&mut self) {
        for f in &mut self.fx {
            self.b.clear();
            f.all_notes_off(&mut self.b);
        }
        self.a.clear();
        self.b.clear();
    }

    pub fn reset(&mut self) {
        for f in &mut self.fx {
            f.reset();
        }
        self.a.clear();
        self.b.clear();
    }

    /// Output notes on at the end of the chain.
    pub fn sounding(&self) -> usize {
        self.fx.last().map_or(0, |f| f.sounding())
    }
}

#[cfg(test)]
mod tests;
