//! Modulators (plan §2d): an LFO, an envelope and a level follower that
//! move a plugin's settings while it plays.
//!
//! A [`ModRack`] belongs to one plugin. It's set up before the plugin plays
//! (that may allocate); then, on the audio thread, whoever runs the plugin
//! cuts each block into control steps of [`MOD_STEP`] frames and, for each,
//! tells the rack what was heard, takes the moved settings and runs the
//! plugin. No allocation, locks or panics.
//!
//! An LFO and a beat-triggered envelope are worked out from the song
//! position, not from how long they've been running, so the same bar always
//! sounds the same: live, after a jump, in a freeze and in a bounce. Steps
//! line up with the song position too, so the buffer size makes no
//! difference. While the song is stopped they run on by themselves.
//!
//! Depth is a share of a setting's travel (its control law), so an LFO on a
//! frequency sweeps evenly in pitch. Several modulators on one setting add
//! up, and the sum stays within the setting's range.

use crate::{p, Host, Law, ParamSpec, PluginSpec};

/// Frames between looks at the modulators (0.7 ms at 48 kHz).
pub const MOD_STEP: usize = 32;

/// Note lengths a modulator can follow, and their length in quarter notes
/// (0 or less: that many bars, by the song's meter).
const DIVISIONS: &[(&str, f64)] = &[
    ("4 bars", -4.0),
    ("2 bars", -2.0),
    ("1 bar", -1.0),
    ("1/2", 2.0),
    ("1/4 dotted", 1.5),
    ("1/4", 1.0),
    ("1/4 triplet", 2.0 / 3.0),
    ("1/8 dotted", 0.75),
    ("1/8", 0.5),
    ("1/8 triplet", 1.0 / 3.0),
    ("1/16", 0.25),
    ("1/32", 0.125),
];

pub const MOD_LENGTHS: &[&str] = &[
    DIVISIONS[0].0,
    DIVISIONS[1].0,
    DIVISIONS[2].0,
    DIVISIONS[3].0,
    DIVISIONS[4].0,
    DIVISIONS[5].0,
    DIVISIONS[6].0,
    DIVISIONS[7].0,
    DIVISIONS[8].0,
    DIVISIONS[9].0,
    DIVISIONS[10].0,
    DIVISIONS[11].0,
];

const SHAPES: &[&str] = &[
    "Sine", "Triangle", "Saw up", "Saw down", "Square", "Random", "Drift",
];

/// What starts an envelope. "Notes" needs an instrument.
pub const MOD_TRIGGERS: &[&str] = &["Sound", "Beat", "Notes"];

const fn length_choice(default: f32) -> ParamSpec {
    p(
        "length",
        "Length",
        0.0,
        (DIVISIONS.len() - 1) as f32,
        default,
        "",
        Law::Choice(MOD_LENGTHS),
    )
}

const fn modulator(
    kind: &'static str,
    name: &'static str,
    summary: &'static str,
    params: &'static [ParamSpec],
) -> PluginSpec {
    PluginSpec {
        kind,
        name,
        group: "Modulators",
        summary,
        generator: false,
        host: Host::Backline,
        params,
    }
}

/// The modulators there are, in menu order.
pub const MODULATORS: &[PluginSpec] = &[
    modulator(
        "lfo",
        "LFO",
        "Moves settings up and down over and over, in time with the song or freely",
        &[
            p("shape", "Shape", 0.0, 6.0, 0.0, "", Law::Choice(SHAPES)),
            p("sync", "Sync", 0.0, 1.0, 1.0, "", Law::Switch),
            length_choice(5.0),
            p("rate", "Rate", 0.01, 20.0, 1.0, "Hz", Law::Log),
            p("phase", "Phase", 0.0, 360.0, 0.0, "°", Law::Linear),
            p(
                "way",
                "Way",
                0.0,
                1.0,
                0.0,
                "",
                Law::Choice(&["Both ways", "One way"]),
            ),
        ],
    ),
    modulator(
        "envelope",
        "Envelope",
        "Moves settings once each time it's set off: by the sound, the beat or a note",
        &[
            p(
                "trigger",
                "Trigger",
                0.0,
                2.0,
                0.0,
                "",
                Law::Choice(MOD_TRIGGERS),
            ),
            p(
                "threshold",
                "Threshold",
                -60.0,
                0.0,
                -30.0,
                "dB",
                Law::Linear,
            ),
            length_choice(5.0),
            p("attack", "Attack", 0.5, 5_000.0, 5.0, "ms", Law::Log),
            p("decay", "Decay", 5.0, 10_000.0, 300.0, "ms", Law::Log),
            p("sustain", "Sustain", 0.0, 100.0, 0.0, "%", Law::Linear),
            p("release", "Release", 5.0, 10_000.0, 300.0, "ms", Law::Log),
        ],
    ),
    modulator(
        "follower",
        "Follower",
        "Moves settings with the level of the sound: louder moves them further",
        &[
            p("low", "From", -80.0, 0.0, -40.0, "dB", Law::Linear),
            p("high", "To", -80.0, 0.0, -6.0, "dB", Law::Linear),
            p("attack", "Attack", 0.5, 500.0, 10.0, "ms", Law::Log),
            p("release", "Release", 10.0, 5_000.0, 200.0, "ms", Law::Log),
        ],
    ),
];

/// A modulator's spec by kind.
pub fn modulator_spec(kind: &str) -> Option<&'static PluginSpec> {
    MODULATORS.iter().find(|s| s.kind == kind)
}

impl ParamSpec {
    /// Whether a modulator can move it: knobs only. A switch or a choice
    /// has no travel in between.
    pub fn can_modulate(&self) -> bool {
        matches!(self.law, Law::Linear | Law::Log)
    }

    /// Where a value sits along the setting's travel (0..=1).
    pub fn to_pos(&self, v: f32) -> f32 {
        let v = self.clamp(v);
        let pos = match self.law {
            Law::Log if self.min > 0.0 => (v / self.min).ln() / (self.max / self.min).ln(),
            _ => (v - self.min) / (self.max - self.min),
        };
        pos.clamp(0.0, 1.0)
    }

    /// The value at a point of the travel.
    pub fn from_pos(&self, pos: f32) -> f32 {
        let pos = if pos.is_finite() {
            pos.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.clamp(match self.law {
            Law::Log if self.min > 0.0 => self.min * (self.max / self.min).powf(pos),
            _ => self.min + pos * (self.max - self.min),
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Attack,
    Decay,
    Release,
}

/// What one modulator remembers between steps.
#[derive(Clone, Copy)]
struct Memory {
    value: f32,
    stage: Stage,
    /// The envelope's gate, and the beat-length it was last set off in.
    gate: bool,
    cycle: Option<i64>,
}

const AT_REST: Memory = Memory {
    value: 0.0,
    stage: Stage::Release,
    gate: false,
    cycle: None,
};

enum Kind {
    Lfo {
        shape: usize,
        /// Cycle length in quarter notes, or None for `hz`.
        length: Option<usize>,
        hz: f64,
        phase: f64,
        one_way: bool,
        seed: u64,
    },
    Envelope {
        trigger: usize,
        threshold: f32,
        length: usize,
        attack: f32,
        decay: f32,
        sustain: f32,
        release: f32,
    },
    Follower {
        low: f32,
        high: f32,
        attack: f32,
        release: f32,
    },
}

struct Running {
    kind: Kind,
    memory: Memory,
}

/// A setting at least one modulator moves.
struct Moved {
    index: usize,
    spec: &'static ParamSpec,
    /// Its depth from each modulator in the rack.
    depths: Vec<f32>,
    pos: f32,
}

/// A place in the song counted in quarter notes and in bars, whatever the
/// tempo and meter did on the way there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beats {
    pub quarters: f64,
    pub bars: f64,
}

impl Beats {
    /// In a song of one tempo and bar length.
    pub fn steady(seconds: f64, bpm: f64, quarters_per_bar: f64) -> Beats {
        let quarters = seconds * bpm / 60.0;
        Beats {
            quarters,
            bars: quarters / quarters_per_bar,
        }
    }
}

/// What a step knows that every modulator shares.
struct Now {
    frames: f32,
    seconds: f64,
    beats: Beats,
    level_db: f32,
    note_on: bool,
    held: bool,
}

pub struct ModRack {
    rate: f64,
    mods: Vec<Running>,
    moved: Vec<Moved>,
    /// Song position of the next frame.
    sample: i64,
    /// Peak level heard, falling slowly enough to bridge a bass note's cycles.
    level: f32,
    held: usize,
    note_on: bool,
}

/// How slowly the level heard falls between peaks, ms.
const LEVEL_FALL_MS: f32 = 50.0;
/// The sound trigger lets go this far under its threshold.
const HYSTERESIS_DB: f32 = 6.0;
/// Decay and release times are to within 1% of where they're going.
const TIME_TO_SETTLE: f32 = 4.605;

impl ModRack {
    pub fn new(rate: f64) -> Self {
        ModRack {
            rate: f64::from(crate::clamp_rate(rate)),
            mods: Vec::new(),
            moved: Vec::new(),
            sample: 0,
            level: 0.0,
            held: 0,
            note_on: false,
        }
    }

    /// Nothing moves: the plugin can run whole blocks.
    pub fn is_empty(&self) -> bool {
        self.moved.is_empty()
    }

    /// Whether it moves this setting.
    pub fn moves(&self, index: usize) -> bool {
        self.moved.iter().any(|m| m.index == index)
    }

    /// Before it plays (allocates): add a modulator moving settings of a
    /// plugin with `params`. `values` are in catalogue order; `targets` are
    /// setting indexes with depths (-1..=1). Targets that can't move are
    /// left out. False for a kind this Backline doesn't know.
    pub fn add(
        &mut self,
        params: &'static [ParamSpec],
        kind: &str,
        values: &[f32],
        targets: &[(usize, f32)],
    ) -> bool {
        self.add_to(|i| params.get(i), kind, values, targets)
    }

    /// The same for an insert, which has a blend after its own settings.
    pub fn add_to_insert(
        &mut self,
        params: &'static [ParamSpec],
        kind: &str,
        values: &[f32],
        targets: &[(usize, f32)],
    ) -> bool {
        let setting = |i| crate::insert_setting(params, i);
        self.add_to(setting, kind, values, targets)
    }

    fn add_to(
        &mut self,
        setting: impl Fn(usize) -> Option<&'static ParamSpec>,
        kind: &str,
        values: &[f32],
        targets: &[(usize, f32)],
    ) -> bool {
        let Some(spec) = modulator_spec(kind) else {
            return false;
        };
        let v = |id: &str| {
            spec.param(id).map_or(0.0, |(i, p)| {
                p.clamp(values.get(i).copied().unwrap_or(p.default))
            })
        };
        let kind = match spec.kind {
            "lfo" => Kind::Lfo {
                shape: v("shape") as usize,
                length: (v("sync") >= 0.5).then_some(v("length") as usize),
                hz: f64::from(v("rate")),
                phase: f64::from(v("phase")) / 360.0,
                one_way: v("way") >= 0.5,
                seed: self.mods.len() as u64,
            },
            "envelope" => Kind::Envelope {
                trigger: v("trigger") as usize,
                threshold: v("threshold"),
                length: v("length") as usize,
                attack: v("attack"),
                decay: v("decay"),
                sustain: v("sustain") / 100.0,
                release: v("release"),
            },
            _ => Kind::Follower {
                low: v("low"),
                high: v("high").max(v("low") + 1.0),
                attack: v("attack"),
                release: v("release"),
            },
        };
        let me = self.mods.len();
        self.mods.push(Running {
            kind,
            memory: AT_REST,
        });
        for m in &mut self.moved {
            m.depths.push(0.0);
        }
        for &(index, depth) in targets {
            let Some(spec) = setting(index).filter(|p| p.can_modulate()) else {
                continue;
            };
            if !depth.is_finite() {
                continue;
            }
            let at = match self.moved.iter().position(|m| m.index == index) {
                Some(at) => at,
                None => {
                    self.moved.push(Moved {
                        index,
                        spec,
                        depths: vec![0.0; self.mods.len()],
                        pos: 0.0,
                    });
                    self.moved.len() - 1
                }
            };
            self.moved[at].depths[me] = depth.clamp(-1.0, 1.0);
        }
        true
    }

    /// Where the song is at the start of a block. Not called while it's
    /// stopped, so the modulators run on.
    pub fn place(&mut self, sample: i64) {
        // About 2,900 years at 48 kHz: sums below can't overflow.
        self.sample = sample.clamp(-(1 << 52), 1 << 52);
    }

    /// Frames until the next step, at most `left`.
    pub fn step_len(&self, left: usize) -> usize {
        let into = self.sample.rem_euclid(MOD_STEP as i64) as usize;
        left.min(MOD_STEP - into)
    }

    /// The loudest sample just heard (`frames` of sound).
    pub fn hear(&mut self, peak: f32, frames: usize) {
        let fall = settle(1.0, LEVEL_FALL_MS, frames as f32, self.rate as f32);
        self.level *= fall;
        if peak.is_finite() && peak.abs() > self.level {
            self.level = peak.abs();
        }
    }

    /// A note starting (`true`) or ending in the coming step.
    pub fn note(&mut self, on: bool) {
        if on {
            self.held = self.held.saturating_add(1);
            self.note_on = true;
        } else {
            self.held = self.held.saturating_sub(1);
        }
    }

    /// Every note let go (a stop, the panic button).
    pub fn notes_off(&mut self) {
        self.held = 0;
        self.note_on = false;
    }

    /// Work out the next `frames` frames (from [`step_len`](Self::step_len)):
    /// `set` gets each moved setting's index and value. `base` gives a
    /// setting's own value, where its knob stands; `beats` turns a time in
    /// the song, in seconds, into its beats.
    pub fn step(
        &mut self,
        frames: usize,
        beats: impl Fn(f64) -> Beats,
        base: impl Fn(usize) -> f32,
        mut set: impl FnMut(usize, f32),
    ) {
        // As of the step line this is on or after, so a block that ends in
        // the middle of a step doesn't change what the step plays.
        let line = self.sample - self.sample.rem_euclid(MOD_STEP as i64);
        let seconds = line as f64 / self.rate;
        let now = Now {
            frames: frames as f32,
            seconds,
            beats: beats(seconds),
            level_db: 20.0 * self.level.max(1e-6).log10(),
            note_on: self.note_on,
            held: self.held > 0,
        };
        let rate = self.rate as f32;
        for m in &mut self.mods {
            m.memory.value = m.kind.advance(&mut m.memory, &now, rate);
        }
        for t in &mut self.moved {
            let push: f32 = t
                .depths
                .iter()
                .zip(&self.mods)
                .map(|(d, m)| d * m.memory.value)
                .sum();
            t.pos = (t.spec.to_pos(base(t.index)) + push).clamp(0.0, 1.0);
            set(t.index, t.spec.from_pos(t.pos));
        }
        self.note_on = false;
        self.sample = self.sample.saturating_add(frames as i64);
    }

    /// The moved settings and where each stands on its travel now.
    pub fn positions(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.moved.iter().map(|m| (m.index, m.pos))
    }

    /// Forget what was heard and where the envelopes were (a jump).
    pub fn reset(&mut self) {
        for m in &mut self.mods {
            m.memory = AT_REST;
        }
        self.level = 0.0;
        self.notes_off();
    }
}

/// What's left of a distance after `frames` of a `ms` time, `speed` times
/// over.
fn settle(speed: f32, ms: f32, frames: f32, rate: f32) -> f32 {
    (-speed * frames / (ms.max(0.01) * 0.001 * rate)).exp()
}

/// Which cycle of a length the song is in, and how far into it (0..1).
fn cycle(at: Beats, length: usize) -> (i64, f64) {
    let q = DIVISIONS.get(length).map_or(1.0, |d| d.1);
    split(if q <= 0.0 {
        at.bars / -q
    } else {
        at.quarters / q
    })
}

fn split(turns: f64) -> (i64, f64) {
    let whole = turns.floor();
    (whole as i64, (turns - whole).clamp(0.0, 1.0))
}

/// A steady pseudo-random value (-1..=1) for a cycle: the same song
/// position always gives the same one.
fn chance(seed: u64, cycle: i64) -> f32 {
    let mut x = (cycle as u64)
        .wrapping_add(seed.wrapping_mul(0xD1B5_4A32_D192_ED03))
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    ((x >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
}

/// An LFO's output (-1..=1) at `f` (0..1) of a cycle.
fn wave(shape: usize, f: f64, cycle: i64, seed: u64) -> f32 {
    let x = f as f32;
    match shape {
        0 => (x * std::f32::consts::TAU).sin(),
        // From the middle, up first, as the sine.
        1 => 1.0 - 4.0 * ((x + 0.25).fract() - 0.5).abs(),
        2 => 2.0 * x - 1.0,
        3 => 1.0 - 2.0 * x,
        4 => {
            if x < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        5 => chance(seed, cycle),
        _ => {
            // From this cycle's value to the next one's, easing in and out.
            let (a, b) = (chance(seed, cycle), chance(seed, cycle.wrapping_add(1)));
            a + (b - a) * x * x * (3.0 - 2.0 * x)
        }
    }
}

impl Kind {
    /// This modulator's value for the step: an LFO's -1..=1 (or 0..=1 one
    /// way), the others' 0..=1.
    fn advance(&self, mem: &mut Memory, now: &Now, rate: f32) -> f32 {
        match *self {
            Kind::Lfo {
                shape,
                length,
                hz,
                phase,
                one_way,
                seed,
            } => {
                let (whole, f) = match length {
                    Some(l) => cycle(now.beats, l),
                    None => split(now.seconds * hz),
                };
                let (more, f) = split(f + phase);
                let v = wave(shape, f, whole.wrapping_add(more), seed);
                if one_way {
                    (v + 1.0) * 0.5
                } else {
                    v
                }
            }
            Kind::Envelope {
                trigger,
                threshold,
                length,
                attack,
                decay,
                sustain,
                release,
            } => {
                let (start, gate) = match trigger {
                    0 => {
                        let gate = now.level_db >= threshold
                            || (mem.gate && now.level_db >= threshold - HYSTERESIS_DB);
                        (gate && !mem.gate, gate)
                    }
                    1 => {
                        let (whole, f) = cycle(now.beats, length);
                        let start = mem.cycle != Some(whole);
                        mem.cycle = Some(whole);
                        (start, f < 0.5)
                    }
                    _ => (now.note_on, now.held),
                };
                mem.gate = gate;
                if start {
                    mem.stage = Stage::Attack;
                } else if !gate {
                    mem.stage = Stage::Release;
                }
                let v = match mem.stage {
                    Stage::Attack => {
                        let v = mem.value + now.frames / (attack * 0.001 * rate);
                        if v >= 1.0 {
                            mem.stage = Stage::Decay;
                        }
                        v.min(1.0)
                    }
                    Stage::Decay => {
                        sustain
                            + (mem.value - sustain)
                                * settle(TIME_TO_SETTLE, decay, now.frames, rate)
                    }
                    Stage::Release => mem.value * settle(TIME_TO_SETTLE, release, now.frames, rate),
                };
                if v < 1e-5 {
                    0.0
                } else {
                    v
                }
            }
            Kind::Follower {
                low,
                high,
                attack,
                release,
            } => {
                let to = ((now.level_db - low) / (high - low)).clamp(0.0, 1.0);
                let ms = if to > mem.value { attack } else { release };
                let v = to + (mem.value - to) * settle(1.0, ms, now.frames, rate);
                if v < 1e-5 {
                    0.0
                } else {
                    v
                }
            }
        }
    }
}

/// The loudest sample of a step's sound.
pub fn peak_of(channels: &[&mut [f32]]) -> f32 {
    channels
        .iter()
        .flat_map(|c| c.iter())
        .fold(0.0f32, |m, x| m.max(x.abs()))
}

#[cfg(test)]
#[path = "modulate_tests.rs"]
mod tests;
