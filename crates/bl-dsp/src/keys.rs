//! Keys (plan §2k): a two-operator FM electric piano. Each voice is a sine
//! carrier whose phase is pushed by a sine at the same pitch (the "tone",
//! brighter with velocity and fading fast, like a struck tine) plus a short
//! high partial (the "bell"). A held note decays on its own, faster up the
//! keyboard; a released one fades in the release time. An original design,
//! 16 voices, nothing allocated after `new`.

use crate::instrument::{Instrument, NoteEvent};
use crate::{clamp_rate, clamped, coef, db_to_gain};
use std::f32::consts::TAU;

const VOICES: usize = 16;
const SILENT: f32 = 1e-4;
/// The bell partial, in multiples of the note's pitch.
const BELL_RATIO: f32 = 7.0;
const TREMOLO_HZ: f32 = 4.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Attack,
    Ring,
    Release,
}

#[derive(Debug, Clone, Copy)]
struct Voice {
    pitch: u8,
    held: bool,
    born: u64,
    stage: Stage,
    level: f32,
    peak: f32,
    /// Per-sample decay while held (pitch-dependent).
    ring: f32,
    phase: f32,
    step: f32,
    mod_env: f32,
    bell_env: f32,
    index: f32,
}

impl Voice {
    const IDLE: Voice = Voice {
        pitch: 0,
        held: false,
        born: 0,
        stage: Stage::Idle,
        level: 0.0,
        peak: 0.0,
        ring: 1.0,
        phase: 0.0,
        step: 0.0,
        mod_env: 0.0,
        bell_env: 0.0,
        index: 0.0,
    };

    fn active(&self) -> bool {
        self.stage != Stage::Idle
    }
}

pub struct Keys {
    rate: f32,
    voices: [Voice; VOICES],
    clock: u64,
    tone: f32,
    bell: f32,
    decay_ms: f32,
    release: f32,
    vel_tone: f32,
    tremolo: f32,
    lfo: f32,
    attack_step: f32,
    mod_decay: f32,
    bell_decay: f32,
    level_target: f32,
    level: f32,
    glide: f32,
}

fn t60(ms: f32, rate: f32) -> f32 {
    let n = (ms.max(1.0) * 0.001 * rate).max(1.0);
    (0.001f32.ln() / n).exp()
}

impl Keys {
    pub fn new(rate: f64) -> Self {
        let rate = clamp_rate(rate);
        Keys {
            rate,
            voices: [Voice::IDLE; VOICES],
            clock: 0,
            tone: 0.45,
            bell: 0.2,
            decay_ms: 3_500.0,
            release: t60(180.0, rate),
            vel_tone: 0.6,
            tremolo: 0.0,
            lfo: 0.0,
            attack_step: 1.0 / (0.002 * rate),
            mod_decay: t60(900.0, rate),
            bell_decay: t60(140.0, rate),
            level_target: db_to_gain(-10.0),
            level: db_to_gain(-10.0),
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
        let vel = f32::from(velocity.min(127)) / 127.0;
        let hz = 440.0 * 2f32.powf((f32::from(pitch) - 69.0) / 12.0);
        // Higher notes ring shorter, as on a struck instrument.
        let ring_ms = self.decay_ms * 2f32.powf(-(f32::from(pitch) - 60.0) / 24.0);
        let Some(v) = self.voices.get_mut(slot) else {
            return;
        };
        if !v.active() {
            v.phase = 0.0;
            v.level = 0.0;
        }
        v.pitch = pitch;
        v.held = true;
        v.born = self.clock;
        v.stage = Stage::Attack;
        v.peak = 0.2 + 0.8 * vel.powf(1.4);
        v.ring = t60(ring_ms, self.rate);
        // Above Nyquist/8 the bell would alias: it fades out up there.
        v.step = (hz / self.rate).min(0.5);
        v.mod_env = 1.0;
        v.bell_env = if hz * BELL_RATIO < self.rate * 0.4 {
            1.0
        } else {
            0.0
        };
        v.index = 3.0 * self.tone * (1.0 - self.vel_tone + self.vel_tone * vel);
    }

    fn note_off(&mut self, pitch: u8) {
        for v in self
            .voices
            .iter_mut()
            .filter(|v| v.held && v.pitch == pitch)
        {
            v.held = false;
            if v.active() {
                v.stage = Stage::Release;
            }
        }
    }

    fn render_span(&mut self, out: &mut [f32]) {
        let lfo_step = TREMOLO_HZ / self.rate;
        for o in out.iter_mut() {
            self.level = self.level_target + (self.level - self.level_target) * self.glide;
            self.lfo = crate::wrap(self.lfo + lfo_step);
            let trem = 1.0 - self.tremolo * 0.5 * (1.0 + (TAU * self.lfo).sin());
            let mut sum = 0.0;
            for v in self.voices.iter_mut().filter(|v| v.active()) {
                match v.stage {
                    Stage::Attack => {
                        v.level += self.attack_step * v.peak;
                        if v.level >= v.peak {
                            v.level = v.peak;
                            v.stage = Stage::Ring;
                        }
                    }
                    Stage::Ring => v.level *= v.ring,
                    Stage::Release => v.level *= self.release,
                    Stage::Idle => {}
                }
                if v.stage != Stage::Attack && v.level < SILENT {
                    v.stage = Stage::Idle;
                    v.level = 0.0;
                    continue;
                }
                v.phase = crate::wrap(v.phase + v.step);
                let m = (TAU * v.phase).sin() * v.index * v.mod_env;
                let s = (TAU * v.phase + m).sin()
                    + self.bell
                        * 0.35
                        * v.bell_env
                        * (TAU * crate::wrap(v.phase * BELL_RATIO)).sin();
                v.mod_env *= self.mod_decay;
                v.bell_env *= self.bell_decay;
                sum += s * v.level;
            }
            *o = sum * self.level * trem;
        }
    }

    fn apply(&mut self, e: NoteEvent) {
        if e.is_on() {
            self.note_on(e.pitch, e.velocity);
        } else {
            self.note_off(e.pitch);
        }
    }
}

fn oldest(voices: &[Voice], pick: impl Fn(&Voice) -> bool) -> Option<usize> {
    voices
        .iter()
        .enumerate()
        .filter(|(_, v)| pick(v))
        .min_by_key(|(_, v)| v.born)
        .map(|(i, _)| i)
}

impl Instrument for Keys {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::INSTRUMENTS, "keys");
        let v = clamped(PARAMS, index, value);
        match index {
            0 => self.tone = v / 100.0,
            1 => self.bell = v / 100.0,
            2 => self.decay_ms = v,
            3 => self.release = t60(v, self.rate),
            4 => self.vel_tone = v / 100.0,
            5 => self.tremolo = v / 100.0,
            6 => self.level_target = db_to_gain(v),
            _ => {}
        }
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
            v.held = false;
            if v.active() {
                v.stage = Stage::Release;
            }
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
