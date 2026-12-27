//! 16 streamed tracks, each with a compressor, and two instruments, into a
//! limiter. Everything is made once; `process` and `push` allocate nothing.

use bl_dsp::{make, make_instrument, Instrument, NoteEvent, Processor};

pub const TRACKS: usize = 16;
/// Most frames one call renders. Browsers ask for 128.
pub const MAX_FRAMES: usize = 1024;
/// Frames a track can hold ahead: 5.5 s at 48 kHz.
pub const RING: usize = 1 << 18;
const NOTES: usize = 64;

struct Track {
    ring: Vec<f32>,
    written: u64,
    comp: Option<Box<dyn Processor>>,
    fader: f32,
    muted: bool,
    now: f32,
    peak: f32,
}

struct Player {
    made: Option<Box<dyn Instrument>>,
    notes: [NoteEvent; NOTES],
    waiting: usize,
}

pub struct Engine {
    tracks: Vec<Track>,
    players: [Player; 2],
    limiter: Option<Box<dyn Processor>>,
    playing: bool,
    read: u64,
    starved: u32,
    smooth: f32,
    out: [[f32; MAX_FRAMES]; 2],
}

impl Engine {
    pub fn new(rate: f64) -> Self {
        let rate = if rate.is_finite() {
            rate.clamp(8_000.0, 192_000.0)
        } else {
            48_000.0
        };
        let player = |kind| Player {
            made: make_instrument(kind, rate),
            notes: [NoteEvent::off(0, 0); NOTES],
            waiting: 0,
        };
        Engine {
            tracks: (0..TRACKS)
                .map(|_| Track {
                    ring: vec![0.0; RING * 2],
                    written: 0,
                    comp: make("compressor", rate),
                    fader: 0.7,
                    muted: false,
                    now: 0.0,
                    peak: 0.0,
                })
                .collect(),
            players: [player("keys"), player("drums")],
            limiter: make("limiter", rate),
            playing: false,
            read: 0,
            starved: 0,
            smooth: 1.0 - (-1.0 / (0.005 * rate as f32)).exp(),
            out: [[0.0; MAX_FRAMES]; 2],
        }
    }

    /// Take sound (left, right, left, …) for a track: the frames it had room for.
    pub fn push(&mut self, track: usize, sound: &[f32]) -> usize {
        let read = self.read;
        let Some(t) = self.tracks.get_mut(track) else {
            return 0;
        };
        let room = RING - (t.written - read) as usize;
        let frames = (sound.len() / 2).min(room);
        for (i, f) in sound.chunks_exact(2).take(frames).enumerate() {
            let at = ((t.written as usize + i) % RING) * 2;
            for (o, s) in t.ring[at..at + 2].iter_mut().zip(f) {
                *o = if s.is_finite() {
                    s.clamp(-8.0, 8.0)
                } else {
                    0.0
                };
            }
        }
        t.written += frames as u64;
        frames
    }

    pub fn play(&mut self, on: bool) {
        self.playing = on;
    }

    pub fn gain(&mut self, track: usize, gain: f32) {
        if let Some(t) = self.tracks.get_mut(track) {
            if gain.is_finite() {
                t.fader = gain.clamp(0.0, 2.0);
            }
        }
    }

    pub fn mute(&mut self, track: usize, on: bool) {
        if let Some(t) = self.tracks.get_mut(track) {
            t.muted = on;
        }
    }

    /// A pad: 0 is keys, 1 drums. A velocity of 0 lets go.
    pub fn note(&mut self, player: usize, pitch: u8, velocity: u8) {
        if let Some(p) = self.players.get_mut(player) {
            if p.waiting < NOTES {
                p.notes[p.waiting] = NoteEvent::on(0, pitch.min(127), velocity.min(127));
                p.waiting += 1;
            }
        }
    }

    /// Frames of the song played so far.
    pub fn position(&self) -> u64 {
        self.read
    }
    /// Blocks in which the song had to wait for sound from storage.
    pub fn starved(&self) -> u32 {
        self.starved
    }
    /// A track's loudest sample since this was last asked.
    pub fn peak(&mut self, track: usize) -> f32 {
        self.tracks
            .get_mut(track)
            .map_or(0.0, |t| std::mem::take(&mut t.peak))
    }

    /// The next `frames` of sound, left and right. Audio thread.
    pub fn process(&mut self, frames: usize) -> (&[f32], &[f32]) {
        let n = frames.min(MAX_FRAMES);
        let [left, right] = &mut self.out;
        let (left, right) = (&mut left[..n], &mut right[..n]);
        left.fill(0.0);
        right.fill(0.0);
        let (mut l, mut r) = ([0.0f32; MAX_FRAMES], [0.0f32; MAX_FRAMES]);
        let (l, r) = (&mut l[..n], &mut r[..n]);

        let ready = self
            .tracks
            .iter()
            .all(|t| t.written - self.read >= n as u64);
        if self.playing && !ready {
            self.starved += 1;
        }
        if self.playing && ready {
            for t in &mut self.tracks {
                for (i, (a, b)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
                    let at = ((self.read as usize + i) % RING) * 2;
                    *a = t.ring[at];
                    *b = t.ring[at + 1];
                }
                if let Some(c) = &mut t.comp {
                    c.process(&mut [&mut *l, &mut *r]);
                }
                let to = if t.muted { 0.0 } else { t.fader };
                for (i, (a, b)) in l.iter().zip(r.iter()).enumerate() {
                    t.now += (to - t.now) * self.smooth;
                    let (a, b) = (a * t.now, b * t.now);
                    left[i] += a;
                    right[i] += b;
                    t.peak = t.peak.max(a.abs()).max(b.abs());
                }
            }
            self.read += n as u64;
        }
        for p in &mut self.players {
            if let Some(i) = &mut p.made {
                i.render(&p.notes[..p.waiting], &mut [&mut *l, &mut *r]);
                p.waiting = 0;
                for (o, s) in left
                    .iter_mut()
                    .zip(l.iter())
                    .chain(right.iter_mut().zip(r.iter()))
                {
                    *o += s;
                }
            }
        }
        if let Some(m) = &mut self.limiter {
            m.process(&mut [&mut *left, &mut *right]);
        }
        for s in left.iter_mut().chain(right.iter_mut()) {
            *s = if s.is_finite() {
                s.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
        (left, right)
    }
}
