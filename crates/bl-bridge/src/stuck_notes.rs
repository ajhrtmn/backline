//! M4's exit test: no stuck notes in an hour of hostile MIDI.
//!
//! Each stock instrument, behind each of several MIDI FX chains, gets an
//! hour (simulated, seeded, so a failure replays exactly) of what the
//! engine and a player can throw at [`Instr`] through the same calls the
//! engine makes: clip notes in random blocks (out of order, past the
//! block's end, out of range, duplicate ons, offs for nothing, floods past
//! [`bl_dsp::MAX_EVENTS`]), live notes through `play_live` (including a
//! full queue), setting and MIDI FX changes mid-note (NaN and infinities
//! too), tempo changes, transport stops and jumps, odd block sizes and no
//! output at all. Every block's output must be finite. At every checkpoint
//! the test releases what it pressed, the way the engine would (offs, a
//! transport stop, or live offs): then no note may stay held and, once the
//! longest release has passed, nothing may sound.
//!
//! The full hour is `#[ignore]`d (run it in release:
//! `cargo test --release -p bl-bridge stuck_notes -- --ignored --nocapture`);
//! a short case of the same stream runs in CI.

use super::instrument::{instrument_new, midi_fx_new, Instr};
use crate::ffi::BridgeNoteEvent;

const RATE: f64 = 48_000.0;
/// Longest possible tail: the synth's 10 s release falls to silence in
/// under 14 s; drums' longest cymbal at 400% decay in about 6 s.
const TAIL_SECONDS: usize = 16;
/// "installed": MIDI FX alone in front of an installed synth, modelled
/// here by the notes it was sent.
const KINDS: &[&str] = &["synth", "keys", "drums", "installed"];

/// The engine notes go to: Backline's instrument, or the MIDI FX alone
/// with `down` the notes an installed synth would be holding.
struct Player {
    i: Box<Instr>,
    down: Option<std::cell::Cell<[bool; 128]>>,
}

impl std::ops::Deref for Player {
    type Target = Instr;
    fn deref(&self) -> &Instr {
        &self.i
    }
}

impl Player {
    fn held_now(&self) -> u32 {
        match &self.down {
            Some(d) => d.get().iter().filter(|h| **h).count() as u32,
            None => self.i.held(),
        }
    }
}
/// MIDI FX chains to play through (empty: straight to the instrument).
const CHAINS: &[&[&str]] = &[
    &[],
    &["transpose", "velocity"],
    &["chord", "arp"],
    &["arp", "chord", "transpose", "velocity"],
];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, one_in: u64) -> bool {
        self.below(one_in) == 0
    }
    /// A setting value: usually in a sane range, sometimes hostile.
    fn value(&mut self) -> f32 {
        match self.below(12) {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => -1e30,
            _ => (self.below(40_000) as f32 - 20_000.0) / 10.0,
        }
    }
}

/// What the test pressed and hasn't released (pitches as the bridge sees
/// them, clamped to 127); `unsure` after a block whose events may have been
/// dropped, so the next checkpoint releases every pitch.
struct Pressed {
    held: [bool; 128],
    unsure: bool,
}

struct Run {
    blocks: u64,
    events: u64,
    live: u64,
    checkpoints: u64,
    frames: u64,
    peak_sounding: u32,
}

fn render(
    i: &Player,
    events: &[BridgeNoteEvent],
    frames: usize,
    buf: &mut [Vec<f32>; 2],
    no_output: bool,
) {
    let (l, r) = buf.split_at_mut(1);
    let (l, r) = (&mut l[0], &mut r[0]);
    l.resize(frames.max(1), 0.0);
    r.resize(frames.max(1), 0.0);
    let (lp, rp) = if no_output {
        (std::ptr::null_mut(), std::ptr::null_mut())
    } else {
        (l.as_mut_ptr(), r.as_mut_ptr())
    };
    if let Some(d) = &i.down {
        // As the engine's MIDI FX plugin: the notes go on to the synth.
        let mut out = [BridgeNoteEvent {
            frame: 0,
            pitch: 0,
            velocity: 0,
        }; 1024];
        // SAFETY: this thread is the only "audio thread".
        let r = unsafe { i.rt_midi(events, &mut out, frames as u32) };
        let out = &out[..r.count as usize];
        assert!(
            out.windows(2).all(|w| w[0].frame <= w[1].frame),
            "notes out of order"
        );
        assert!(
            out.iter()
                .all(|e| e.frame < frames.max(1) as u32 && e.pitch < 128),
            "a note past the block"
        );
        let mut h = d.get();
        if r.release_first {
            h = [false; 128];
        }
        for e in out {
            h[usize::from(e.pitch)] = e.velocity > 0;
        }
        if r.release_after {
            h = [false; 128];
        }
        d.set(h);
        return;
    }
    // SAFETY: this thread is the only "audio thread"; both buffers hold
    // at least `frames` samples.
    unsafe { i.rt_render(events, lp, rp, frames as u32) };
    if !no_output {
        assert!(
            l[..frames]
                .iter()
                .chain(&r[..frames])
                .all(|x| x.is_finite()),
            "a block's output wasn't finite"
        );
    }
}

/// Release everything pressed, as the engine would, then check.
fn checkpoint(
    i: &Player,
    rng: &mut Rng,
    p: &mut Pressed,
    buf: &mut [Vec<f32>; 2],
    what: &str,
    run: &mut Run,
) {
    let all = p.unsure;
    let pitches: Vec<u8> = (0..128u8)
        .filter(|&k| all || p.held[usize::from(k)])
        .collect();
    match rng.below(3) {
        0 => {
            let offs: Vec<BridgeNoteEvent> = pitches
                .iter()
                .map(|&pitch| BridgeNoteEvent {
                    frame: rng.below(256) as u32,
                    pitch,
                    velocity: 0,
                })
                .collect();
            for chunk in offs.chunks(bl_dsp::MAX_EVENTS) {
                render(i, chunk, 256, buf, false);
            }
        }
        1 => i.all_notes_off_soon(),
        _ => {
            for &k in &pitches {
                while !i.play_live(k, 0) {
                    render(i, &[], 64, buf, false); // drain the queue
                }
            }
        }
    }
    // Let the MIDI FX finish what they hold (an arp's last step, a gate).
    for _ in 0..(RATE as usize / 2 / 256) {
        render(i, &[], 256, buf, false);
    }
    assert_eq!(i.held_now(), 0, "{what}: a note stayed held after release");
    for _ in 0..(TAIL_SECONDS * RATE as usize / 4_096) {
        render(i, &[], 4_096, buf, false);
    }
    assert_eq!(i.sounding(), 0, "{what}: a voice sounded past its release");
    *p = Pressed {
        held: [false; 128],
        unsure: false,
    };
    run.checkpoints += 1;
}

/// `seconds` of hostile MIDI through `kind` behind `chain`.
fn fuzz(kind: &str, chain: &[&str], seconds: u64, every: u64, seed: u64) -> Run {
    let what = format!("{kind} behind {chain:?} (seed {seed:#x})");
    let mut i = if kind == "installed" {
        Player {
            i: midi_fx_new(RATE),
            down: Some(std::cell::Cell::new([false; 128])),
        }
    } else {
        Player {
            i: instrument_new(kind, RATE).unwrap(),
            down: None,
        }
    };
    let clock = crate::clock::song_clock_new();
    i.i.set_clock(&clock);
    for fx in chain {
        i.i.add_midi_fx(fx, &[]).unwrap();
    }
    let params = bl_dsp::instrument_spec(kind).map_or(0, |s| s.params.len() as u64);
    let fx_specs: Vec<_> = chain
        .iter()
        .map(|k| bl_dsp::midi_fx_spec(k).unwrap())
        .collect();
    let mut rng = Rng(seed | 1);
    let mut p = Pressed {
        held: [false; 128],
        unsure: false,
    };
    let mut buf = [Vec::with_capacity(8_192), Vec::with_capacity(8_192)];
    let mut run = Run {
        blocks: 0,
        events: 0,
        live: 0,
        checkpoints: 0,
        frames: 0,
        peak_sounding: 0,
    };
    let total = seconds * RATE as u64;
    let mut next_check = every * RATE as u64;
    let mut events = Vec::with_capacity(4 * bl_dsp::MAX_EVENTS);
    while run.frames < total {
        let frames = match rng.below(20) {
            0 => 0,
            1 => 1 + rng.below(8) as usize,
            2 => 4_096,
            3 => 1 + rng.below(8_192) as usize,
            _ => [64, 128, 256, 512][rng.below(4) as usize],
        };
        // Clip notes from the engine.
        events.clear();
        let n = match rng.below(200) {
            0 => bl_dsp::MAX_EVENTS + rng.below(2 * bl_dsp::MAX_EVENTS as u64) as usize,
            1..=60 => 0,
            _ => rng.below(6) as usize,
        };
        if n > bl_dsp::MAX_EVENTS / 2 {
            p.unsure = true; // some may be dropped
        }
        for _ in 0..n {
            let raw = rng.below(140) as u8; // a few past 127
            let pitch = raw.min(127);
            let on = rng.chance(2);
            let velocity = if on { 1 + rng.below(140) as u8 } else { 0 };
            let frame = if rng.chance(30) {
                frames as u32 + rng.below(9_999) as u32
            } else {
                rng.below(frames.max(1) as u64) as u32
            };
            events.push(BridgeNoteEvent {
                frame,
                pitch: raw,
                velocity,
            });
            p.held[usize::from(pitch)] = on;
        }
        if rng.chance(10) {
            // Now and then not in order: the bridge sorts them, and a note
            // pressed and released on one frame may then land either way.
            p.unsure = true;
        } else {
            events.sort_by_key(|e| e.frame);
        }
        // A player on a keyboard or the typing keys.
        for _ in 0..(if rng.chance(4) { rng.below(4) } else { 0 }) {
            let pitch = rng.below(128) as u8;
            let on = rng.chance(2);
            if i.play_live(pitch, if on { 1 + rng.below(127) as u8 } else { 0 }) {
                p.held[usize::from(pitch)] = on;
                run.live += 1;
            } else {
                p.unsure = true;
            }
        }
        if rng.chance(5_000) {
            for _ in 0..600 {
                if !i.play_live(rng.below(128) as u8, 100) {
                    break;
                }
            }
            p.unsure = true; // a flood of live notes, some dropped
        }
        // Knobs turned while notes play.
        if rng.chance(300) {
            i.set_param(rng.below(params + 2) as u32, rng.value());
        }
        if !fx_specs.is_empty() && rng.chance(200) {
            let slot = rng.below(fx_specs.len() as u64 + 1);
            let n = fx_specs
                .get(slot as usize)
                .map_or(1, |s| s.params.len() as u64 + 1);
            i.set_fx_param(slot as u32, rng.below(n) as u32, rng.value());
        }
        if rng.chance(1_000) {
            let bpm = 20.0 + f64::from(rng.value()).abs() % 900.0;
            clock.set(bl_model::TempoMap::steady(bpm, Default::default(), 48_000).into());
        }
        // Transport stops and jumps.
        if rng.chance(2_000) {
            i.all_notes_off_soon();
            p.unsure = true; // the arp or a chord may re-sound later notes
        }
        if rng.chance(3_000) {
            i.silence_soon();
        }
        render(&i, &events, frames, &mut buf, rng.chance(100));
        run.blocks += 1;
        run.events += events.len() as u64;
        run.frames += frames as u64;
        run.peak_sounding = run.peak_sounding.max(i.sounding());
        if run.frames >= next_check {
            checkpoint(&i, &mut rng, &mut p, &mut buf, &what, &mut run);
            next_check = run.frames + every * RATE as u64;
        }
    }
    checkpoint(&i, &mut rng, &mut p, &mut buf, &what, &mut run);
    run
}

fn all(seconds_each: u64, every: u64) {
    let t = std::time::Instant::now();
    let mut seed = 0x5EED_0004_u64;
    let (mut blocks, mut events, mut live, mut checks, mut frames) = (0, 0, 0, 0, 0);
    for kind in KINDS {
        for chain in CHAINS {
            seed = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1);
            let r = fuzz(kind, chain, seconds_each, every, seed);
            eprintln!(
                "  {kind:<6} behind {chain:?}: {} blocks, {} clip events, {} live notes, {} checkpoints, at most {} voices",
                r.blocks, r.events, r.live, r.checkpoints, r.peak_sounding
            );
            blocks += r.blocks;
            events += r.events;
            live += r.live;
            checks += r.checkpoints;
            frames += r.frames;
        }
    }
    eprintln!(
        "stuck-note fuzz: {:.1} simulated hours, {blocks} blocks, {events} clip events, {live} live notes, {checks} checkpoints, none stuck, in {:.0} s",
        frames as f64 / RATE / 3_600.0,
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn a_short_run_of_hostile_midi_leaves_no_note_stuck() {
    all(10, 3);
}

#[test]
#[ignore = "the hour: run in release with --ignored"]
fn an_hour_of_hostile_midi_leaves_no_note_stuck() {
    // An hour for each instrument, split across the MIDI FX chains.
    all(3_600 / CHAINS.len() as u64, 60);
}
