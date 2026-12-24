//! The stock synth (plan §2k): two band-limited oscillators, a resonant
//! low-pass filter with its own envelope, and an amp envelope; 16 voices.
//! An original design with plain controls, made to sound good on a first
//! note and to be cheap: the filter's coefficient is worked out every
//! [`CONTROL`] frames, everything else per sample, and nothing allocates
//! after `new`.
//!
//! Voices: a note-on reuses the voice already on that pitch (so a repeated
//! note never stacks or sticks), else takes a free voice, else steals the
//! oldest releasing voice, else the oldest held one. Attacks start from the
//! voice's current level, so retriggers and steals don't click.

use crate::instrument::{Instrument, NoteEvent};
use crate::{clamp_rate, clamped, coef, db_to_gain};

/// The oscillator shapes, in their parameter's order.
pub(crate) const WAVES: &[&str] = &["Saw", "Square", "Triangle", "Sine"];
const VOICES: usize = 16;
/// Frames between filter coefficient updates.
const CONTROL: usize = 32;
/// A voice below this level (about −80 dB) has finished.
const SILENT: f32 = 1e-4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// Envelope times as per-sample steps and coefficients.
#[derive(Debug, Clone, Copy)]
struct EnvShape {
    attack_step: f32,
    decay: f32,
    sustain: f32,
    release: f32,
}

impl EnvShape {
    fn new(attack_ms: f32, decay_ms: f32, sustain: f32, release_ms: f32, rate: f32) -> Self {
        EnvShape {
            attack_step: 1.0 / (attack_ms.max(0.5) * 0.001 * rate),
            decay: t60(decay_ms, rate),
            sustain: sustain.clamp(0.0, 1.0),
            release: t60(release_ms, rate),
        }
    }
}

/// Per-sample factor that falls 60 dB in `ms`.
fn t60(ms: f32, rate: f32) -> f32 {
    let n = (ms.max(1.0) * 0.001 * rate).max(1.0);
    (0.001f32.ln() / n).exp()
}

#[derive(Debug, Clone, Copy)]
struct Env {
    stage: Stage,
    level: f32,
}

impl Env {
    const IDLE: Env = Env {
        stage: Stage::Idle,
        level: 0.0,
    };

    fn next(&mut self, s: &EnvShape) -> f32 {
        match self.stage {
            Stage::Idle => {}
            Stage::Attack => {
                self.level += s.attack_step;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                self.level = s.sustain + (self.level - s.sustain) * s.decay;
                if (self.level - s.sustain).abs() < 1e-4 {
                    self.level = s.sustain;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Sustain => self.level = s.sustain,
            Stage::Release => {
                self.level *= s.release;
                if self.level < SILENT {
                    *self = Env::IDLE;
                }
            }
        }
        self.level
    }
}

#[derive(Debug, Clone, Copy)]
struct Voice {
    pitch: u8,
    held: bool,
    /// When it started (for stealing the oldest).
    born: u64,
    velocity: f32,
    phase1: f64,
    phase2: f64,
    amp: Env,
    filter: Env,
    // Filter state and coefficients.
    ic1: f32,
    ic2: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
    /// Frames until they're worked out again: counted by the voice, not
    /// from each block's start, so a block's size changes nothing.
    turn: usize,
}

impl Voice {
    const IDLE: Voice = Voice {
        pitch: 0,
        held: false,
        born: 0,
        velocity: 0.0,
        phase1: 0.0,
        phase2: 0.0,
        amp: Env::IDLE,
        filter: Env::IDLE,
        ic1: 0.0,
        ic2: 0.0,
        a1: 0.0,
        a2: 0.0,
        a3: 0.0,
        k: 2.0,
        turn: 0,
    };

    fn active(&self) -> bool {
        self.amp.stage != Stage::Idle
    }

    fn release(&mut self) {
        self.held = false;
        if self.active() {
            self.amp.stage = Stage::Release;
            self.filter.stage = Stage::Release;
        }
    }
}

/// PolyBLEP: smooths a waveform's jump at phase `t` (0–1) moving `dt` a sample.
fn blep(t: f64, dt: f64) -> f64 {
    if t < dt {
        let t = t / dt;
        t + t - t * t - 1.0
    } else if t > 1.0 - dt {
        let t = (t - 1.0) / dt;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

fn wave(shape: u8, t: f64, dt: f64) -> f64 {
    match shape {
        0 => 2.0 * t - 1.0 - blep(t, dt),
        1 => {
            let sq = if t < 0.5 { 1.0 } else { -1.0 };
            sq + blep(t, dt) - blep(crate::wrap64(t + 0.5), dt)
        }
        2 => 1.0 - 4.0 * (t - 0.5).abs(),
        _ => (t * std::f64::consts::TAU).sin(),
    }
}

fn pitch_hz(pitch: f32) -> f64 {
    440.0 * 2f64.powf((f64::from(pitch) - 69.0) / 12.0)
}

/// The stock synth.
pub struct Synth {
    rate: f32,
    voices: [Voice; VOICES],
    clock: u64,
    wave1: u8,
    wave2: u8,
    semis: f32,
    detune: f32,
    mix: f32,
    cutoff: f32,
    reso: f32,
    env_amount: f32,
    // Raw times, so a change to one rebuilds its shape.
    amp_times: [f32; 4],
    filter_times: [f32; 4],
    amp_shape: EnvShape,
    filter_shape: EnvShape,
    level_target: f32,
    level: f32,
    glide: f32,
}

impl Synth {
    pub fn new(rate: f64) -> Self {
        let rate = clamp_rate(rate);
        let amp_times = [2.0, 300.0, 0.7, 250.0];
        let filter_times = [2.0, 400.0, 0.3, 250.0];
        Synth {
            rate,
            voices: [Voice::IDLE; VOICES],
            clock: 0,
            wave1: 0,
            wave2: 1,
            semis: 0.0,
            detune: 7.0,
            mix: 0.5,
            cutoff: 2_400.0,
            reso: 0.2,
            env_amount: 24.0,
            amp_times,
            filter_times,
            amp_shape: shape_of(amp_times, rate),
            filter_shape: shape_of(filter_times, rate),
            level_target: db_to_gain(-12.0),
            level: db_to_gain(-12.0),
            glide: coef(20.0, rate),
        }
    }

    fn note_on(&mut self, pitch: u8, velocity: u8) {
        self.clock += 1;
        let pitch = pitch.min(127);
        let slot = self
            .voices
            .iter()
            .position(|v| v.active() && v.pitch == pitch)
            .or_else(|| self.voices.iter().position(|v| !v.active()))
            .or_else(|| oldest(&self.voices, |v| !v.held))
            .or_else(|| oldest(&self.voices, |_| true))
            .unwrap_or(0);
        let Some(v) = self.voices.get_mut(slot) else {
            return;
        };
        let fresh = !v.active();
        v.pitch = pitch;
        v.held = true;
        v.born = self.clock;
        v.velocity = f32::from(velocity.min(127)) / 127.0;
        v.amp.stage = Stage::Attack;
        v.filter.stage = Stage::Attack;
        if fresh {
            v.phase1 = 0.0;
            v.phase2 = 0.0;
            v.ic1 = 0.0;
            v.ic2 = 0.0;
            v.amp.level = 0.0;
            v.filter.level = 0.0;
        }
        v.turn = 0;
    }

    fn note_off(&mut self, pitch: u8) {
        for v in self
            .voices
            .iter_mut()
            .filter(|v| v.held && v.pitch == pitch)
        {
            v.release();
        }
    }

    /// Work out voice `i`'s filter coefficients from its filter envelope.
    fn update_filter(&mut self, i: usize) {
        let nyquist_safe = self.rate * 0.45;
        let Some(v) = self.voices.get_mut(i) else {
            return;
        };
        let semis = self.env_amount * v.filter.level;
        let fc = (self.cutoff * 2f32.powf(semis / 12.0)).clamp(20.0, nyquist_safe);
        let g = (std::f32::consts::PI * fc / self.rate).tan();
        let k = 2.0 - 1.94 * self.reso;
        v.k = k;
        v.a1 = 1.0 / (1.0 + g * (g + k));
        v.a2 = g * v.a1;
        v.a3 = g * v.a2;
    }

    /// Add voice `i`'s next `n` samples into `out`.
    fn run_voice(&mut self, i: usize, out: &mut [f32]) {
        let rate = f64::from(self.rate);
        let (w1, w2, mix) = (self.wave1, self.wave2, self.mix);
        let (amp_shape, filter_shape) = (self.amp_shape, self.filter_shape);
        let detune = self.semis + self.detune / 100.0;
        let mut done = 0;
        while done < out.len() {
            if self.voices.get(i).is_none_or(|v| !v.active()) {
                return;
            }
            if self.voices[i].turn == 0 {
                self.update_filter(i);
                self.voices[i].turn = CONTROL;
            }
            let v = &mut self.voices[i];
            let dt1 = (pitch_hz(f32::from(v.pitch)) / rate).min(0.5);
            let dt2 = (pitch_hz(f32::from(v.pitch) + detune) / rate).min(0.5);
            let end = (done + v.turn).min(out.len());
            v.turn -= end - done;
            for o in &mut out[done..end] {
                let osc = wave(w1, v.phase1, dt1) * f64::from(1.0 - mix)
                    + wave(w2, v.phase2, dt2) * f64::from(mix);
                v.phase1 = crate::wrap64(v.phase1 + dt1);
                v.phase2 = crate::wrap64(v.phase2 + dt2);
                // Simper's state-variable filter, low-pass output.
                let v3 = osc as f32 - v.ic2;
                let v1 = v.a1 * v.ic1 + v.a2 * v3;
                let v2 = v.ic2 + v.a2 * v.ic1 + v.a3 * v3;
                v.ic1 = 2.0 * v1 - v.ic1;
                v.ic2 = 2.0 * v2 - v.ic2;
                v.filter.next(&filter_shape);
                let a = v.amp.next(&amp_shape);
                *o += v2 * a * v.velocity;
            }
            done = end;
        }
    }

    /// Render one span between events: every voice, then the output level.
    fn render_span(&mut self, out: &mut [f32]) {
        for i in 0..VOICES {
            self.run_voice(i, out);
        }
        for o in out.iter_mut() {
            self.level = self.level_target + (self.level - self.level_target) * self.glide;
            let s = *o * self.level;
            // A last guard: bad state never reaches the speakers.
            *o = if s.is_finite() {
                s.clamp(-4.0, 4.0)
            } else {
                0.0
            };
        }
    }
}

fn shape_of(t: [f32; 4], rate: f32) -> EnvShape {
    EnvShape::new(t[0], t[1], t[2], t[3], rate)
}

/// The oldest voice that `pick` accepts.
fn oldest(voices: &[Voice], pick: impl Fn(&Voice) -> bool) -> Option<usize> {
    voices
        .iter()
        .enumerate()
        .filter(|(_, v)| v.active() && pick(v))
        .min_by_key(|(_, v)| v.born)
        .map(|(i, _)| i)
}

impl Instrument for Synth {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::INSTRUMENTS, "synth");
        let v = clamped(PARAMS, index, value);
        match index {
            0 => self.wave1 = v.round() as u8,
            1 => self.wave2 = v.round() as u8,
            2 => self.semis = v.round(),
            3 => self.detune = v,
            4 => self.mix = v / 100.0,
            5 => self.cutoff = v,
            6 => self.reso = v / 100.0,
            7 => self.env_amount = v,
            8..=10 => {
                self.filter_times[index - 8] = if index == 10 { v / 100.0 } else { v };
                self.filter_shape = shape_of(self.filter_times, self.rate);
            }
            11..=14 => {
                self.amp_times[index - 11] = if index == 13 { v / 100.0 } else { v };
                self.amp_shape = shape_of(self.amp_times, self.rate);
            }
            15 => self.level_target = db_to_gain(v),
            _ => {}
        }
        // The filter envelope releases with the amp.
        self.filter_times[3] = self.amp_times[3];
        self.filter_shape = shape_of(self.filter_times, self.rate);
    }

    fn render(&mut self, events: &[NoteEvent], channels: &mut [&mut [f32]]) {
        let Some((first, rest)) = channels.split_first_mut() else {
            for e in events {
                self.apply(*e);
            }
            return;
        };
        let frames = first.len().min(crate::MAX_BLOCK);
        let out = &mut first[..frames];
        out.fill(0.0);
        let mut at = 0;
        for e in events {
            let f = (e.frame as usize).min(frames.saturating_sub(1));
            if f > at {
                self.render_span(&mut out[at..f]);
                at = f;
            }
            self.apply(*e);
        }
        if at < frames {
            self.render_span(&mut out[at..]);
        }
        for ch in rest.iter_mut() {
            let n = ch.len().min(frames);
            ch[..n].copy_from_slice(&out[..n]);
            ch[n..].fill(0.0);
        }
    }

    fn all_notes_off(&mut self) {
        for v in &mut self.voices {
            v.release();
        }
    }

    fn silence(&mut self) {
        self.voices = [Voice::IDLE; VOICES];
    }

    fn sounding(&self) -> usize {
        self.voices.iter().filter(|v| v.active()).count()
    }

    fn held(&self) -> usize {
        self.voices.iter().filter(|v| v.held).count()
    }
}

impl Synth {
    fn apply(&mut self, e: NoteEvent) {
        if e.is_on() {
            self.note_on(e.pitch, e.velocity);
        } else {
            self.note_off(e.pitch);
        }
    }
}

#[cfg(test)]
mod tests;
