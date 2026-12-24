//! Drums (plan §2k): a synthesized kit on the usual drum-map notes, so
//! a drum part written anywhere plays: kick 35–36, snare 38/40, clap 39,
//! toms 41–50, closed hat 42/44 (they choke the open hat, 46), crash
//! 49/52/55/57, ride 51/53/59. Other notes are silent. Every hit is a
//! one-shot: a note-off doesn't cut it, it rings out within its own decay
//! (at most a few seconds). An original design: sines with pitch sweeps for
//! the drums, filtered seeded noise for snares, claps and cymbals.

use crate::instrument::{Instrument, NoteEvent};
use crate::{clamp_rate, clamped, coef, db_to_gain};
use std::f32::consts::TAU;

const VOICES: usize = 16;
const SILENT: f32 = 1e-4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece {
    Kick,
    Snare,
    Clap,
    ClosedHat,
    OpenHat,
    Tom(u8),
    Crash,
    Ride,
}

/// The piece a note plays, if any.
fn piece(pitch: u8) -> Option<Piece> {
    Some(match pitch {
        35 | 36 => Piece::Kick,
        38 | 40 => Piece::Snare,
        39 => Piece::Clap,
        42 | 44 => Piece::ClosedHat,
        46 => Piece::OpenHat,
        41 | 43 => Piece::Tom(0),
        45 | 47 => Piece::Tom(1),
        48 | 50 => Piece::Tom(2),
        49 | 52 | 55 | 57 => Piece::Crash,
        51 | 53 | 59 => Piece::Ride,
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy)]
struct Voice {
    piece: Option<Piece>,
    pitch: u8,
    held: bool,
    born: u64,
    t: u32,
    amp: f32,
    decay: f32,
    /// The body's frequency, sweeping from `hz` down to `hz_end`.
    hz: f32,
    hz_end: f32,
    sweep: f32,
    phase: f32,
    /// The noise part's level and decay.
    noise: f32,
    noise_decay: f32,
    lp: f32,
    lp2: f32,
}

impl Voice {
    const IDLE: Voice = Voice {
        piece: None,
        pitch: 0,
        held: false,
        born: 0,
        t: 0,
        amp: 0.0,
        decay: 0.0,
        hz: 0.0,
        hz_end: 0.0,
        sweep: 0.0,
        phase: 0.0,
        noise: 0.0,
        noise_decay: 0.0,
        lp: 0.0,
        lp2: 0.0,
    };

    fn active(&self) -> bool {
        self.piece.is_some()
    }
}

pub struct Drums {
    rate: f32,
    voices: [Voice; VOICES],
    clock: u64,
    tune: f32,
    decay: f32,
    tone: f32,
    seed: u32,
    level_target: f32,
    level: f32,
    glide: f32,
}

fn t60(ms: f32, rate: f32) -> f32 {
    let n = (ms.max(1.0) * 0.001 * rate).max(1.0);
    (0.001f32.ln() / n).exp()
}

impl Drums {
    pub fn new(rate: f64) -> Self {
        let rate = clamp_rate(rate);
        Drums {
            rate,
            voices: [Voice::IDLE; VOICES],
            clock: 0,
            tune: 1.0,
            decay: 1.0,
            tone: 0.5,
            seed: 0x2545_F491,
            level_target: db_to_gain(-8.0),
            level: db_to_gain(-8.0),
            glide: coef(20.0, rate),
        }
    }

    fn noise(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    fn note_on(&mut self, pitch: u8, velocity: u8) {
        let Some(p) = piece(pitch) else {
            return;
        };
        self.clock += 1;
        if p == Piece::ClosedHat {
            // A closed hat chokes an open one.
            let choke = t60(25.0, self.rate);
            for v in self
                .voices
                .iter_mut()
                .filter(|v| v.piece == Some(Piece::OpenHat))
            {
                v.decay = v.decay.min(choke);
                v.noise_decay = v.noise_decay.min(choke);
            }
        }
        let slot = self
            .voices
            .iter()
            .position(|v| v.active() && v.pitch == pitch)
            .or_else(|| self.voices.iter().position(|v| !v.active()))
            .or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.born)
                    .map(|(i, _)| i)
            })
            .unwrap_or(0);
        let vel = f32::from(velocity.min(127)) / 127.0;
        let (rate, d, t) = (self.rate, self.decay, self.tune);
        // (body Hz, end Hz, sweep ms, body decay ms, noise level, noise decay ms)
        let (hz, hz_end, sweep_ms, body_ms, noise, noise_ms) = match p {
            Piece::Kick => (150.0, 48.0, 40.0, 450.0, 0.08, 15.0),
            Piece::Snare => (190.0, 170.0, 20.0, 120.0, 0.9, 220.0),
            Piece::Clap => (0.0, 0.0, 1.0, 1.0, 1.0, 260.0),
            Piece::ClosedHat => (0.0, 0.0, 1.0, 1.0, 0.7, 60.0),
            Piece::OpenHat => (0.0, 0.0, 1.0, 1.0, 0.7, 450.0),
            Piece::Tom(k) => {
                let f = [85.0, 115.0, 155.0][usize::from(k.min(2))];
                (f * 1.4, f, 60.0, 380.0, 0.05, 30.0)
            }
            Piece::Crash => (0.0, 0.0, 1.0, 1.0, 0.6, 1_400.0),
            Piece::Ride => (0.0, 0.0, 1.0, 1.0, 0.45, 900.0),
        };
        let Some(v) = self.voices.get_mut(slot) else {
            return;
        };
        let peak = 0.15 + 0.85 * vel.powf(1.5);
        *v = Voice {
            piece: Some(p),
            pitch,
            held: true,
            born: self.clock,
            t: 0,
            amp: if hz > 0.0 { peak } else { 0.0 },
            decay: t60(body_ms * d, rate),
            hz: (hz * t).min(rate * 0.45),
            hz_end: (hz_end * t).min(rate * 0.45),
            sweep: coef(sweep_ms, rate),
            phase: 0.0,
            noise: noise * peak,
            noise_decay: t60(noise_ms * d, rate),
            lp: 0.0,
            lp2: 0.0,
        };
    }

    fn render_span(&mut self, out: &mut [f32]) {
        let rate = self.rate;
        let burst = (0.011 * rate) as u32;
        // Brighter tone opens the noise filters.
        let hat_g = 1.0 - (-TAU * (3_000.0 + 6_000.0 * self.tone) / rate).exp();
        let snare_g = 1.0 - (-TAU * (1_200.0 + 2_500.0 * self.tone) / rate).exp();
        for o in out.iter_mut() {
            self.level = self.level_target + (self.level - self.level_target) * self.glide;
            let mut sum = 0.0;
            for i in 0..VOICES {
                if !self.voices[i].active() {
                    continue;
                }
                let n = self.noise();
                let v = &mut self.voices[i];
                let mut s = 0.0;
                if v.amp > 0.0 {
                    v.hz = v.hz_end + (v.hz - v.hz_end) * v.sweep;
                    v.phase = crate::wrap(v.phase + v.hz / rate);
                    s += (TAU * v.phase).sin() * v.amp;
                    v.amp *= v.decay;
                }
                if v.noise > 0.0 {
                    let x = match v.piece {
                        Some(Piece::ClosedHat | Piece::OpenHat | Piece::Crash | Piece::Ride) => {
                            // High-passed: the noise minus its low part.
                            v.lp += (n - v.lp) * hat_g;
                            n - v.lp
                        }
                        Some(Piece::Clap) => {
                            // Band-passed, in three quick bursts then a tail.
                            v.lp += (n - v.lp) * snare_g;
                            v.lp2 += (v.lp - v.lp2) * 0.15;
                            let b = if v.t < burst * 3 {
                                (-((v.t % burst) as f32) / (burst as f32 * 0.2)).exp()
                            } else {
                                1.0
                            };
                            (v.lp - v.lp2) * 2.5 * b
                        }
                        _ => {
                            v.lp += (n - v.lp) * snare_g;
                            v.lp
                        }
                    };
                    s += x * v.noise;
                    v.noise *= v.noise_decay;
                }
                v.t = v.t.saturating_add(1);
                if v.amp < SILENT && v.noise < SILENT {
                    *v = Voice::IDLE;
                }
                sum += s;
            }
            *o = sum * self.level;
        }
    }

    fn apply(&mut self, e: NoteEvent) {
        if e.is_on() {
            self.note_on(e.pitch, e.velocity);
        } else {
            // One-shots: the hit rings out; the note just isn't held.
            for v in self.voices.iter_mut().filter(|v| v.pitch == e.pitch) {
                v.held = false;
            }
        }
    }
}

impl Instrument for Drums {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::INSTRUMENTS, "drums");
        let v = clamped(PARAMS, index, value);
        match index {
            0 => self.tune = 2f32.powf(v / 12.0),
            1 => self.decay = v / 100.0,
            2 => self.tone = v / 100.0,
            3 => self.level_target = db_to_gain(v),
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
