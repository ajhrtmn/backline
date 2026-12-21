//! Instruments: notes in, sound out (M4). The second kind of built-in
//! beside [`crate::Processor`]. An instrument sits in an instrument track's
//! instrument slot; the engine hands it each block's notes as a slice of
//! [`NoteEvent`]s, already in frame order, and it renders the block.
//!
//! The rules every instrument keeps, which the stuck-note fuzz checks:
//! - a note-on at frame *n* sounds from frame *n* (no added latency);
//! - a note-off releases every voice playing that pitch;
//! - [`Instrument::all_notes_off`] releases everything, and
//!   [`Instrument::silence`] stops everything now;
//! - once every note is released and the release time has passed,
//!   [`Instrument::sounding`] is 0 and the output is silent.

use crate::{p, Host, Law, PluginSpec};

/// One note event inside a block. A velocity of 0 is a note-off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoteEvent {
    /// Frame in the block (events past the block's end land on its last frame).
    pub frame: u32,
    pub pitch: u8,
    pub velocity: u8,
}

impl NoteEvent {
    pub const fn on(frame: u32, pitch: u8, velocity: u8) -> Self {
        NoteEvent {
            frame,
            pitch,
            velocity,
        }
    }
    pub const fn off(frame: u32, pitch: u8) -> Self {
        NoteEvent {
            frame,
            pitch,
            velocity: 0,
        }
    }
    pub fn is_on(self) -> bool {
        self.velocity > 0
    }
}

/// Most note events one block may carry; the engine drops the rest (and
/// counts them), so a flood of MIDI can't take the audio thread down.
pub const MAX_EVENTS: usize = 1024;

/// A built-in instrument, ready to run.
pub trait Instrument: Send {
    /// Set parameter `index` (from its [`PluginSpec`]); out-of-range values
    /// are clamped and unknown indexes ignored.
    fn set(&mut self, index: usize, value: f32);
    /// Render one block into `channels` (one or two of equal length, at most
    /// [`crate::MAX_BLOCK`] frames), overwriting them, playing `events` at
    /// their frames. Events must be in frame order. Audio thread.
    fn render(&mut self, events: &[NoteEvent], channels: &mut [&mut [f32]]);
    /// Release every note, as if each got its note-off (transport stop).
    fn all_notes_off(&mut self);
    /// Stop every voice now, no release (a jump, the panic button).
    fn silence(&mut self);
    /// Voices making sound now, including ones in their release.
    fn sounding(&self) -> usize;
    /// Notes held: on, with no off yet.
    fn held(&self) -> usize;
}

/// The stock instruments (plan §2k), in browser order.
pub const INSTRUMENTS: &[PluginSpec] = &[PluginSpec {
    kind: "synth",
    name: "Synth",
    group: "Instruments",
    summary: "Two oscillators, a resonant low-pass filter and two envelopes; 16 voices",
    generator: false,
    host: Host::Backline,
    params: &[
        p(
            "osc1",
            "Osc 1",
            0.0,
            3.0,
            0.0,
            "",
            Law::Choice(crate::synth::WAVES),
        ),
        p(
            "osc2",
            "Osc 2",
            0.0,
            3.0,
            1.0,
            "",
            Law::Choice(crate::synth::WAVES),
        ),
        p("semis", "Osc 2 pitch", -24.0, 24.0, 0.0, "st", Law::Linear),
        p(
            "detune",
            "Osc 2 detune",
            -50.0,
            50.0,
            7.0,
            "ct",
            Law::Linear,
        ),
        p("mix", "Osc mix", 0.0, 100.0, 50.0, "%", Law::Linear),
        p("cutoff", "Cutoff", 20.0, 20_000.0, 2_400.0, "Hz", Law::Log),
        p("reso", "Resonance", 0.0, 100.0, 20.0, "%", Law::Linear),
        p("envamt", "Filter env", -48.0, 48.0, 24.0, "st", Law::Linear),
        p(
            "fattack",
            "Filter attack",
            0.5,
            5_000.0,
            2.0,
            "ms",
            Law::Log,
        ),
        p(
            "fdecay",
            "Filter decay",
            5.0,
            10_000.0,
            400.0,
            "ms",
            Law::Log,
        ),
        p(
            "fsustain",
            "Filter sustain",
            0.0,
            100.0,
            30.0,
            "%",
            Law::Linear,
        ),
        p("attack", "Attack", 0.5, 5_000.0, 2.0, "ms", Law::Log),
        p("decay", "Decay", 5.0, 10_000.0, 300.0, "ms", Law::Log),
        p("sustain", "Sustain", 0.0, 100.0, 70.0, "%", Law::Linear),
        p("release", "Release", 5.0, 10_000.0, 250.0, "ms", Law::Log),
        p("level", "Level", -48.0, 6.0, -12.0, "dB", Law::Linear),
    ],
},
PluginSpec {
    kind: "keys",
    name: "Keys",
    group: "Instruments",
    summary: "An electric piano: a struck, bell-edged tone that rings while held; 16 voices",
    generator: false,
    host: Host::Backline,
    params: &[
        p("tone", "Tone", 0.0, 100.0, 45.0, "%", Law::Linear),
        p("bell", "Bell", 0.0, 100.0, 20.0, "%", Law::Linear),
        p("decay", "Decay", 200.0, 20_000.0, 3_500.0, "ms", Law::Log),
        p("release", "Release", 5.0, 2_000.0, 180.0, "ms", Law::Log),
        p("veltone", "Velocity to tone", 0.0, 100.0, 60.0, "%", Law::Linear),
        p("tremolo", "Tremolo", 0.0, 100.0, 0.0, "%", Law::Linear),
        p("level", "Level", -48.0, 6.0, -10.0, "dB", Law::Linear),
    ],
},
PluginSpec {
    kind: "drums",
    name: "Drums",
    group: "Instruments",
    summary: "A synthesized kit on the usual drum notes: kick 36, snare 38, hats 42/46, toms, cymbals",
    generator: false,
    host: Host::Backline,
    params: &[
        p("tune", "Tune", -12.0, 12.0, 0.0, "st", Law::Linear),
        p("decay", "Decay", 25.0, 400.0, 100.0, "%", Law::Log),
        p("tone", "Tone", 0.0, 100.0, 50.0, "%", Law::Linear),
        p("level", "Level", -48.0, 6.0, -8.0, "dB", Law::Linear),
    ],
}];

/// A stock instrument's spec by kind.
pub fn instrument_spec(kind: &str) -> Option<&'static PluginSpec> {
    INSTRUMENTS.iter().find(|s| s.kind == kind)
}

/// Make the instrument for `kind` at `rate` Hz, with its defaults set.
pub fn make_instrument(kind: &str, rate: f64) -> Option<Box<dyn Instrument>> {
    let s = instrument_spec(kind)?;
    let mut i: Box<dyn Instrument> = match kind {
        "synth" => Box::new(crate::synth::Synth::new(rate)),
        "keys" => Box::new(crate::keys::Keys::new(rate)),
        "drums" => Box::new(crate::drums::Drums::new(rate)),
        _ => return None,
    };
    for (n, d) in s.defaults().into_iter().enumerate() {
        i.set(n, d);
    }
    Some(i)
}

#[cfg(test)]
#[path = "instrument_tests.rs"]
mod tests;
