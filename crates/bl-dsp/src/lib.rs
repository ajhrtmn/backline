//! Backline's own built-in plugins (plan §2k): what they are, their
//! parameters, and their DSP.
//!
//! Every processor is made for a rate and a largest block once (that may
//! allocate), then [`Processor::process`] runs on the audio thread: no
//! allocation, locks or panics. Parameters are plain values the caller sets
//! between blocks; gain-like ones are smoothed inside so moves never click.
//!
//! The [`CATALOG`] is the one list the model (validation), the commands,
//! the GUI (browser and controls) and the engine read.

mod drums;
mod dynamics;
mod gen;
mod instrument;
mod keys;
mod synth;
mod utility;

pub use dynamics::{Compressor, Gate, Limiter};
pub use gen::{Noise, Tone};
pub use instrument::{
    instrument_spec, make_instrument, Instrument, NoteEvent, INSTRUMENTS, MAX_EVENTS,
};
pub use synth::Synth;
pub use utility::Utility;

mod blend;
pub use blend::{insert_setting, wetness, DryLine, Fade, BLEND};
pub mod deck;
mod gainmatch;
pub mod hits;
mod multiband;
pub mod preview;
pub mod stretch;
pub mod stretcher;
pub mod time_map;
pub use multiband::Multiband;
mod airwindows;
pub mod bench;
mod hosted;
pub use airwindows::AIRWINDOWS;
pub use gainmatch::GainMatch;
pub use hosted::{engine_setting, hosted_id, hosted_kind, HostedId, HOSTED_PREFIX};
pub mod mend;
mod midifx;
pub use midifx::{
    make_midi_fx, midi_fx_spec, Events, MidiChain, MidiFx, NoteMap, ARP_MODES, ARP_RATES,
    CHORD_SHAPES, MAX_MIDI_FX, MIDI_FX,
};

pub mod automation;
mod gain_stage;
pub mod guard;
pub mod hands;
pub mod taper;
pub use gain_stage::{GainStage, StripGains};
mod modulate;
pub mod note_slot;
pub mod slot;
pub use modulate::{
    modulator_spec, peak_of, Beats, ModRack, MODULATORS, MOD_LENGTHS, MOD_STEP, MOD_TRIGGERS,
};

/// Who runs a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    /// Backline's own DSP, here in bl-dsp.
    Backline,
    /// One of the engine's (Tracktion's) built-in effects, by its type name.
    Engine(&'static str),
    /// A separately installed plugin, found by name (Stripline).
    External(&'static str),
}

/// How a parameter's travel maps to its value (the control law, plan §2p).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Law {
    Linear,
    /// Logarithmic: frequencies and times.
    Log,
    /// An on/off switch (0 or 1).
    Switch,
    /// One of the named choices (0, 1, 2…).
    Choice(&'static [&'static str]),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub unit: &'static str,
    pub law: Law,
}

impl ParamSpec {
    /// A value forced into range (NaN becomes the default; switches and
    /// choices snap to whole steps).
    pub fn clamp(&self, v: f32) -> f32 {
        if !v.is_finite() {
            return self.default;
        }
        let v = v.clamp(self.min, self.max);
        match self.law {
            Law::Switch | Law::Choice(_) => v.round(),
            _ => v,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PluginSpec {
    /// Stored in songs: never change one once shipped.
    pub kind: &'static str,
    pub name: &'static str,
    /// The browser's group.
    pub group: &'static str,
    pub summary: &'static str,
    /// Makes sound of its own (replaces the input).
    pub generator: bool,
    pub host: Host,
    pub params: &'static [ParamSpec],
}

impl PluginSpec {
    pub fn param(&self, id: &str) -> Option<(usize, &'static ParamSpec)> {
        self.params.iter().enumerate().find(|(_, p)| p.id == id)
    }

    pub fn defaults(&self) -> Vec<f32> {
        self.params.iter().map(|p| p.default).collect()
    }
}

pub(crate) const fn p(
    id: &'static str,
    name: &'static str,
    min: f32,
    max: f32,
    default: f32,
    unit: &'static str,
    law: Law,
) -> ParamSpec {
    ParamSpec {
        id,
        name,
        min,
        max,
        default,
        unit,
        law,
    }
}

/// Nothing a generator makes starts louder than this (plan §2k).
pub const GENERATOR_START_DBFS: f32 = -18.0;

pub const CATALOG: &[PluginSpec] = &[
    PluginSpec {
        kind: "tone",
        name: "Tone",
        group: "Utility",
        summary: "A sine at any frequency, or a log sweep, for levels, routing and calibration",
        generator: true,
        host: Host::Backline,
        params: &[
            p("on", "On", 0.0, 1.0, 1.0, "", Law::Switch),
            p(
                "level",
                "Level",
                -96.0,
                0.0,
                GENERATOR_START_DBFS,
                "dBFS",
                Law::Linear,
            ),
            p("freq", "Frequency", 20.0, 20_000.0, 1_000.0, "Hz", Law::Log),
            p(
                "shape",
                "Shape",
                0.0,
                1.0,
                0.0,
                "",
                Law::Choice(&["Sine", "Sweep"]),
            ),
            p("sweep", "Sweep time", 1.0, 60.0, 10.0, "s", Law::Log),
        ],
    },
    PluginSpec {
        kind: "noise",
        name: "Noise",
        group: "Utility",
        summary: "White or pink noise for levels, routing and calibration",
        generator: true,
        host: Host::Backline,
        params: &[
            p("on", "On", 0.0, 1.0, 1.0, "", Law::Switch),
            p(
                "level",
                "Level",
                -96.0,
                0.0,
                GENERATOR_START_DBFS,
                "dBFS",
                Law::Linear,
            ),
            p(
                "colour",
                "Colour",
                0.0,
                1.0,
                1.0,
                "",
                Law::Choice(&["White", "Pink"]),
            ),
        ],
    },
    PluginSpec {
        kind: "utility",
        name: "Utility",
        group: "Utility",
        summary: "Gain, polarity, width, channel swap, mid/side and a DC filter",
        generator: false,
        host: Host::Backline,
        params: &[
            p("gain", "Gain", -48.0, 24.0, 0.0, "dB", Law::Linear),
            p("flip_l", "Polarity L", 0.0, 1.0, 0.0, "", Law::Switch),
            p("flip_r", "Polarity R", 0.0, 1.0, 0.0, "", Law::Switch),
            p("width", "Width", 0.0, 200.0, 100.0, "%", Law::Linear),
            p("swap", "Swap L/R", 0.0, 1.0, 0.0, "", Law::Switch),
            p(
                "ms",
                "Mid/side",
                0.0,
                2.0,
                0.0,
                "",
                Law::Choice(&["Off", "Encode", "Decode"]),
            ),
            p("dc", "DC filter", 0.0, 1.0, 0.0, "", Law::Switch),
        ],
    },
    PluginSpec {
        kind: "gate",
        name: "Gate",
        group: "Dynamics",
        summary: "Closes below a threshold; a sidechain high-pass keeps lows from opening it",
        generator: false,
        host: Host::Backline,
        params: &[
            p(
                "threshold",
                "Threshold",
                -80.0,
                0.0,
                -45.0,
                "dB",
                Law::Linear,
            ),
            p("range", "Range", -80.0, 0.0, -60.0, "dB", Law::Linear),
            p("attack", "Attack", 0.05, 50.0, 0.5, "ms", Law::Log),
            p("hold", "Hold", 0.0, 500.0, 20.0, "ms", Law::Linear),
            p("release", "Release", 5.0, 2_000.0, 120.0, "ms", Law::Log),
            p(
                "sc_hpf",
                "Sidechain HPF",
                20.0,
                2_000.0,
                20.0,
                "Hz",
                Law::Log,
            ),
        ],
    },
    PluginSpec {
        kind: "compressor",
        name: "Compressor",
        group: "Dynamics",
        summary: "Feed-forward, soft knee, auto make-up",
        generator: false,
        host: Host::Backline,
        params: &[
            p(
                "threshold",
                "Threshold",
                -60.0,
                0.0,
                -18.0,
                "dB",
                Law::Linear,
            ),
            p("ratio", "Ratio", 1.0, 20.0, 4.0, ":1", Law::Log),
            p("knee", "Knee", 0.0, 24.0, 6.0, "dB", Law::Linear),
            p("attack", "Attack", 0.1, 100.0, 10.0, "ms", Law::Log),
            p("release", "Release", 10.0, 2_000.0, 120.0, "ms", Law::Log),
            p("makeup", "Make-up", -12.0, 24.0, 0.0, "dB", Law::Linear),
            p("auto", "Auto make-up", 0.0, 1.0, 1.0, "", Law::Switch),
        ],
    },
    PluginSpec {
        kind: "limiter",
        name: "Limiter",
        group: "Dynamics",
        summary: "True-peak brickwall with look-ahead; the ceiling is in dBTP",
        generator: false,
        host: Host::Backline,
        params: &[
            p("ceiling", "Ceiling", -12.0, 0.0, -1.0, "dBTP", Law::Linear),
            p("gain", "Input gain", 0.0, 24.0, 0.0, "dB", Law::Linear),
            p("release", "Release", 1.0, 1_000.0, 60.0, "ms", Law::Log),
        ],
    },
    PluginSpec {
        kind: "multiband",
        name: "Multiband",
        group: "Dynamics",
        summary: "Three bands, each pulled down when loud and lifted when quiet: dense and loud",
        generator: false,
        host: Host::Backline,
        params: &[
            p("depth", "Depth", 0.0, 100.0, 100.0, "%", Law::Linear),
            p("time", "Time", 0.1, 10.0, 1.0, "x", Law::Log),
            p(
                "down_threshold",
                "Down threshold",
                -60.0,
                0.0,
                -30.0,
                "dB",
                Law::Linear,
            ),
            p("down_ratio", "Down ratio", 1.0, 50.0, 10.0, ":1", Law::Log),
            p(
                "up_threshold",
                "Up threshold",
                -80.0,
                0.0,
                -40.0,
                "dB",
                Law::Linear,
            ),
            p("up_ratio", "Up ratio", 1.0, 10.0, 3.0, ":1", Law::Log),
            p("up_max", "Most lift", 0.0, 36.0, 24.0, "dB", Law::Linear),
            p("low_gain", "Low", -24.0, 24.0, 0.0, "dB", Law::Linear),
            p("mid_gain", "Mid", -24.0, 24.0, 0.0, "dB", Law::Linear),
            p("high_gain", "High", -24.0, 24.0, 0.0, "dB", Law::Linear),
            p(
                "xover_low",
                "Low split",
                40.0,
                1_000.0,
                88.0,
                "Hz",
                Law::Log,
            ),
            p(
                "xover_high",
                "High split",
                1_000.0,
                16_000.0,
                2_500.0,
                "Hz",
                Law::Log,
            ),
            p("output", "Output", -24.0, 24.0, 0.0, "dB", Law::Linear),
        ],
    },
    hosted::EQ,
    hosted::REVERB,
    hosted::DELAY,
    hosted::CHORUS,
    hosted::PHASER,
    hosted::PITCH,
    hosted::STRIPLINE,
];

pub fn spec(kind: &str) -> Option<&'static PluginSpec> {
    every_effect().find(|s| s.kind == kind)
}

/// Every effect and generator that can go in a slot: Backline's and
/// Tracktion's (`CATALOG`), then the Airwindows set (`AIRWINDOWS`).
pub fn every_effect() -> impl Iterator<Item = &'static PluginSpec> {
    CATALOG.iter().chain(AIRWINDOWS.iter())
}

/// One of the Airwindows effects: settings are set by position (the
/// engine has no names for them).
pub fn is_airwindows(kind: &str) -> bool {
    kind.starts_with("airwindows_") && AIRWINDOWS.iter().any(|s| s.kind == kind)
}

/// Whether a plugin of ours can listen to another track's sound (a key).
pub fn takes_key(kind: &str) -> bool {
    matches!(kind, "compressor" | "gate")
}

/// Rates and block sizes every processor accepts (others are clamped).
pub const RATE_MIN: f64 = 8_000.0;
pub const RATE_MAX: f64 = 768_000.0;
pub const MAX_BLOCK: usize = 1 << 16;

pub(crate) fn clamp_rate(rate: f64) -> f32 {
    (if rate.is_finite() { rate } else { 48_000.0 }).clamp(RATE_MIN, RATE_MAX) as f32
}

/// `x.fract()`, bit for bit, for a wave's place in its cycle (anything up to
/// two thousand million). `fract` can be a call into the system's maths library
/// (our x86 builds don't assume newer instructions), too dear for something
/// done for every note and sample.
#[inline(always)]
pub(crate) fn wrap(x: f32) -> f32 {
    x - (x as i32) as f32
}

/// [`wrap`] in double precision.
#[inline(always)]
pub(crate) fn wrap64(x: f64) -> f64 {
    x - f64::from(x as i32)
}

pub(crate) fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// What's far too small to hear is nothing. Next to zero a processor takes up
/// to a hundred times as long over each number, and what feeds back into
/// itself is full of those once the sound has gone; most never get to zero.
/// Whoever feeds back does this once a block: it can't get that far in one.
pub(crate) fn faded(x: f32) -> f32 {
    if x.abs() < 1e-15 {
        0.0
    } else {
        x
    }
}

/// One-pole smoothing coefficient for a time constant in milliseconds.
pub(crate) fn coef(ms: f32, rate: f32) -> f32 {
    if ms <= 0.0 {
        0.0
    } else {
        (-1.0 / (ms * 0.001 * rate)).exp()
    }
}

/// A built-in plugin, ready to run.
pub trait Processor: Send {
    /// Set parameter `index` (from its [`PluginSpec`]); out-of-range values
    /// are clamped and unknown indexes ignored.
    fn set(&mut self, index: usize, value: f32);
    /// Process up to [`MAX_BLOCK`] frames in place: one (mono) or two
    /// channels of equal length. Audio thread.
    fn process(&mut self, channels: &mut [&mut [f32]]);
    /// As [`process`](Self::process), listening to `key` (another track's
    /// sound, as long as `channels`) instead of its input: a sidechain.
    /// Plugins without one ignore the key. Audio thread.
    fn process_keyed(&mut self, channels: &mut [&mut [f32]], key: &[&[f32]]) {
        let _ = key;
        self.process(channels);
    }
    /// Whether [`process_keyed`](Self::process_keyed) listens to its key.
    fn keyed(&self) -> bool {
        false
    }
    /// Samples of delay this adds (the engine compensates).
    fn latency(&self) -> usize {
        0
    }
    /// Gain reduction now, in dB (0 or negative), for the GR meter.
    fn reduction_db(&self) -> f32 {
        0.0
    }
    /// Forget state (meters, envelopes, delay lines): a transport jump.
    fn reset(&mut self);
}

/// Make the processor for `kind` at `rate` Hz, with its defaults set.
pub fn make(kind: &str, rate: f64) -> Option<Box<dyn Processor>> {
    let s = spec(kind)?;
    let mut p: Box<dyn Processor> = match kind {
        "tone" => Box::new(Tone::new(rate)),
        "noise" => Box::new(Noise::new(rate)),
        "utility" => Box::new(Utility::new(rate)),
        "gate" => Box::new(Gate::new(rate)),
        "compressor" => Box::new(Compressor::new(rate)),
        "limiter" => Box::new(Limiter::new(rate)),
        "multiband" => Box::new(Multiband::new(rate)),
        _ => return None,
    };
    for (i, d) in s.defaults().into_iter().enumerate() {
        p.set(i, d);
    }
    Some(p)
}

/// The settings of a plugin of ours, found while Backline is compiled: a lane
/// sets one hundreds of times a second, with no time to look it up by name.
/// Won't compile for a kind that isn't in the list.
pub(crate) const fn params_of(list: &'static [PluginSpec], kind: &str) -> &'static [ParamSpec] {
    let mut i = 0;
    while i < list.len() {
        let (a, b) = (list[i].kind.as_bytes(), kind.as_bytes());
        let mut same = a.len() == b.len();
        let mut k = 0;
        while same && k < a.len() {
            same = a[k] == b[k];
            k += 1;
        }
        if same {
            return list[i].params;
        }
        i += 1;
    }
    panic!("no plugin of this kind")
}

/// A value inside its setting's range. On the audio thread.
pub(crate) fn clamped(params: &'static [ParamSpec], index: usize, v: f32) -> f32 {
    params.get(index).map_or(0.0, |p| p.clamp(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn airwindows_entries_are_sound_and_unique() {
        assert_eq!(AIRWINDOWS.len(), 186);
        let mut kinds = std::collections::HashSet::new();
        for s in every_effect() {
            assert!(kinds.insert(s.kind), "{} twice", s.kind);
            let mut ids = std::collections::HashSet::new();
            for p in s.params {
                assert!(ids.insert(p.id), "{}: {} twice", s.kind, p.id);
                assert!(
                    !p.id.is_empty() && p.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                );
                assert!(
                    p.min <= p.default && p.default <= p.max,
                    "{}: {}",
                    s.kind,
                    p.id
                );
            }
        }
        for s in AIRWINDOWS {
            assert!(is_airwindows(s.kind) && !s.generator);
            assert_eq!(s.host, Host::Engine(s.kind));
            assert!(s.group.starts_with("Airwindows · "));
            assert!(make(s.kind, 48_000.0).is_none(), "the engine runs them");
        }
        assert_eq!(spec("airwindows_air").unwrap().params.len(), 5);
        assert!(!is_airwindows("airwindows_nothing") && !is_airwindows("compressor"));
    }

    #[test]
    fn every_effect_of_ours_plays_a_block_of_any_size_the_same() {
        const LONG: usize = 40_000;
        for kind in [
            "tone",
            "noise",
            "utility",
            "gate",
            "compressor",
            "limiter",
            "multiband",
        ] {
            let play = |block: usize| {
                let mut p = make(kind, 48_000.0).unwrap();
                // Bursts of a chord, so what follows the level moves.
                let mut l: Vec<f32> = (0..LONG)
                    .map(|i| {
                        let t = i as f32 / 48_000.0 * std::f32::consts::TAU;
                        let loud = if i / 5_000 % 2 == 0 { 0.4 } else { 0.01 };
                        loud * ((t * 110.0).sin() + (t * 3_330.0).sin())
                    })
                    .collect();
                let mut r = l.clone();
                for (l, r) in l.chunks_mut(block).zip(r.chunks_mut(block)) {
                    p.process(&mut [l, r]);
                }
                l
            };
            let whole = play(512);
            for block in [1, 32, 77, 2_048] {
                let off = whole.iter().zip(play(block)).map(|(a, b)| (a - b).abs());
                let off = off.fold(0.0, f32::max);
                assert!(off < 1e-6, "{kind} at {block}: {off}");
            }
        }
    }

    /// A burst that fades in and out, with a low note in it.
    fn swell(i: usize) -> f32 {
        let t = i as f32 / 48_000.0;
        let loud = (t * 3.0 * std::f32::consts::PI).sin().max(0.0).powi(2);
        let note = |hz: f32| (t * hz * std::f32::consts::TAU).sin();
        0.3 * loud * (note(70.0) + 0.5 * note(431.0) + 0.2 * note(6_100.0))
    }

    #[test]
    fn a_change_in_the_last_digit_is_never_heard() {
        // What two engines hand a plugin differs by that much. A filter that
        // counts too coarsely makes other noise of it.
        const LONG: usize = 72_000;
        for kind in ["utility", "gate", "compressor", "limiter", "multiband"] {
            let play = |nudge: bool| {
                let mut p = make(kind, 48_000.0).unwrap();
                let one = |i: usize| match swell(i) {
                    x if nudge && i.is_multiple_of(3) => f32::from_bits(x.to_bits() + 1),
                    x => x,
                };
                let mut l: Vec<f32> = (0..LONG).map(one).collect();
                let mut r = l.clone();
                for (l, r) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
                    p.process(&mut [l, r]);
                }
                l
            };
            let (a, b) = (play(false), play(true));
            let off = a.iter().zip(&b).map(|(a, b)| (a - b).abs());
            let off = off.fold(0.0, f32::max);
            println!("{kind}: {:.1} dB", 20.0 * off.max(1e-10).log10());
            assert!(off < 3e-7, "{kind}: {off:e}");
        }
    }

    #[test]
    fn only_those_that_listen_to_a_key_take_one() {
        for s in CATALOG {
            let listens = make(s.kind, 48_000.0).is_some_and(|p| p.keyed());
            assert_eq!(takes_key(s.kind), listens, "{}", s.kind);
        }
    }

    #[test]
    fn the_catalog_is_sound() {
        let mut kinds = std::collections::HashSet::new();
        for s in CATALOG {
            assert!(kinds.insert(s.kind), "duplicate kind {}", s.kind);
            let mut ids = std::collections::HashSet::new();
            for p in s.params {
                assert!(ids.insert(p.id), "{}: duplicate param {}", s.kind, p.id);
                assert!(
                    p.min < p.max && (p.min..=p.max).contains(&p.default),
                    "{}.{}",
                    s.kind,
                    p.id
                );
                if let Law::Log = p.law {
                    assert!(
                        p.min > 0.0,
                        "{}.{}: log needs a positive range",
                        s.kind,
                        p.id
                    );
                }
                if let Law::Choice(c) = p.law {
                    assert_eq!(c.len() as f32 - 1.0, p.max, "{}.{}", s.kind, p.id);
                }
            }
            // Only Backline runs its own; the engine makes the rest.
            assert_eq!(
                make(s.kind, 48_000.0).is_some(),
                s.host == Host::Backline,
                "{}",
                s.kind
            );
            if s.generator {
                let (_, l) = s.param("level").unwrap();
                assert!(l.default <= GENERATOR_START_DBFS, "{} starts quiet", s.kind);
            }
        }
        assert!(make("nope", 48_000.0).is_none());
    }

    /// Hostile everything: odd rates, NaN params, NaN audio, huge and empty
    /// blocks, mono and stereo. Nothing panics and output stays finite.
    #[test]
    fn every_processor_survives_hostile_input() {
        let mut buf_l = vec![0.0f32; MAX_BLOCK];
        let mut buf_r = vec![0.0f32; MAX_BLOCK];
        for s in CATALOG.iter().filter(|s| s.host == Host::Backline) {
            for rate in [f64::NAN, 0.0, 1.0, 44_100.0, 1e12] {
                let mut p = make(s.kind, rate).unwrap();
                for i in 0..s.params.len() + 2 {
                    for v in [f32::NAN, f32::INFINITY, -1e30, 1e30, 0.5] {
                        p.set(i, v);
                    }
                }
                for (n, fill) in [
                    (0usize, 0.0f32),
                    (1, f32::NAN),
                    (64, 1e30),
                    (MAX_BLOCK, 0.7),
                ] {
                    for (i, x) in buf_l[..n].iter_mut().enumerate() {
                        *x = if i % 3 == 0 { fill } else { -fill };
                    }
                    buf_r[..n].copy_from_slice(&buf_l[..n]);
                    p.process(&mut [&mut buf_l[..n], &mut buf_r[..n]]);
                    p.process(&mut [&mut buf_l[..n]]);
                    assert!(
                        buf_l[..n].iter().chain(&buf_r[..n]).all(|x| x.is_finite()),
                        "{} at {rate}: finite out",
                        s.kind
                    );
                }
                p.reset();
            }
        }
    }
}

#[cfg(test)]
mod wrap_tests {
    use super::{wrap, wrap64};

    #[test]
    fn wrapping_a_phase_is_fract_bit_for_bit() {
        let mut x = 0.0f64;
        while x < 9.0 {
            assert_eq!(
                wrap(x as f32).to_bits(),
                (x as f32).fract().to_bits(),
                "{x}"
            );
            assert_eq!(wrap64(x).to_bits(), x.fract().to_bits(), "{x}");
            x += 0.000_013_7;
        }
        for x in [
            1.0f32,
            0.999_999_94,
            1.000_000_1,
            6.999_999_5,
            7.0,
            65_536.5,
        ] {
            assert_eq!(wrap(x).to_bits(), x.fract().to_bits(), "{x}");
        }
        assert!(wrap(f32::NAN).is_nan() && wrap64(f64::NAN).is_nan());
    }
}
