//! MIDI FX behaviour, and the never-strand rule under random input.

use super::*;
use proptest::prelude::*;

const RATE: f64 = 48_000.0;

fn chain(kinds: &[&str]) -> MidiChain {
    let mut c = MidiChain::default();
    for k in kinds {
        assert!(c.push(make_midi_fx(k, RATE).unwrap()));
    }
    c
}

fn run(c: &mut MidiChain, input: &[NoteEvent], frames: u32) -> Vec<NoteEvent> {
    c.process(input, frames).as_slice().to_vec()
}

/// Pitches an instrument would hold after `events` (an off releases the pitch).
fn held_after(held: &mut [bool; 128], events: &[NoteEvent]) {
    for e in events {
        held[usize::from(e.pitch)] = e.is_on();
    }
}

#[test]
fn transpose_moves_notes_and_a_change_while_held_cant_strand_one() {
    let mut c = chain(&["transpose"]);
    c.set(0, 0, 7.0);
    assert_eq!(
        run(&mut c, &[NoteEvent::on(3, 60, 90)], 64),
        [NoteEvent::on(3, 67, 90)]
    );
    c.set(0, 0, -12.0);
    assert_eq!(
        run(&mut c, &[NoteEvent::off(5, 60)], 64),
        [NoteEvent::off(5, 67)]
    );
    // Off the keyboard's ends: nothing sent, nothing to release.
    c.set(0, 0, 48.0);
    assert!(run(&mut c, &[NoteEvent::on(0, 100, 90)], 64).is_empty());
    assert!(run(&mut c, &[NoteEvent::off(0, 100)], 64).is_empty());
    assert_eq!(c.sounding(), 0);
}

#[test]
fn a_chord_plays_its_shape_and_shared_notes_wait_for_both_keys() {
    let mut c = chain(&["chord"]);
    let on: Vec<u8> = run(&mut c, &[NoteEvent::on(0, 60, 100)], 64)
        .iter()
        .map(|e| e.pitch)
        .collect();
    assert_eq!(on, [60, 64, 67], "major by default");
    // C major (60 64 67) and E major (64 68 71) share E.
    run(&mut c, &[NoteEvent::on(0, 64, 100)], 64);
    let off = run(&mut c, &[NoteEvent::off(0, 60)], 64);
    assert!(
        !off.iter().any(|e| e.pitch == 64),
        "E is still held by the second key: {off:?}"
    );
    let off = run(&mut c, &[NoteEvent::off(0, 64)], 64);
    assert!(off.iter().any(|e| e.pitch == 64 && !e.is_on()));
    assert_eq!(c.sounding(), 0);
    // First inversion lifts the root an octave.
    c.set(0, 1, 1.0);
    let on: Vec<u8> = run(&mut c, &[NoteEvent::on(0, 60, 100)], 64)
        .iter()
        .map(|e| e.pitch)
        .collect();
    assert_eq!(on, [72, 64, 67]);
}

#[test]
fn velocity_never_turns_a_note_on_into_an_off() {
    let mut c = chain(&["velocity"]);
    c.set(0, 0, 0.0); // scale to nothing
    c.set(0, 1, -64.0);
    let out = run(&mut c, &[NoteEvent::on(0, 60, 127)], 64);
    assert_eq!(out, [NoteEvent::on(0, 60, 1)]);
    c.set(0, 2, 99.0);
    let out = run(&mut c, &[NoteEvent::on(0, 61, 5)], 64);
    assert_eq!(out, [NoteEvent::on(0, 61, 99)], "fixed wins");
}

#[test]
fn the_arpeggiator_steps_in_time_and_stops_when_the_keys_lift() {
    let mut c = chain(&["arp"]);
    c.set_tempo(120.0); // a 1/16 step is 6,000 frames at 48 kHz
    let mut all = Vec::new();
    let mut base = 0u32;
    let mut feed = |c: &mut MidiChain, input: &[NoteEvent], all: &mut Vec<(u32, NoteEvent)>| {
        for e in run(c, input, 512) {
            all.push((base + e.frame, e));
        }
        base += 512;
    };
    feed(
        &mut c,
        &[NoteEvent::on(10, 64, 100), NoteEvent::on(10, 60, 90)],
        &mut all,
    );
    for _ in 0..60 {
        feed(&mut c, &[], &mut all);
    }
    let ons: Vec<(u32, u8)> = all
        .iter()
        .filter(|(_, e)| e.is_on())
        .map(|(t, e)| (*t, e.pitch))
        .collect();
    assert_eq!(
        &ons[..3],
        &[(10, 60), (6_010, 64), (12_010, 60)],
        "up, from the press"
    );
    feed(
        &mut c,
        &[NoteEvent::off(0, 60), NoteEvent::off(0, 64)],
        &mut all,
    );
    feed(&mut c, &[], &mut all);
    let mut held = [false; 128];
    held_after(&mut held, &all.iter().map(|(_, e)| *e).collect::<Vec<_>>());
    assert!(held.iter().all(|h| !h), "nothing left on");
    assert_eq!(c.sounding(), 0);
}

#[test]
fn up_down_turns_at_the_ends_without_repeating_them() {
    let mut fx = make_midi_fx("arp", RATE).unwrap();
    fx.set(0, 2.0);
    fx.set(1, 5.0); // 1/32: 3,000 frames at 120
    let mut out = Events::default();
    fx.process(
        &[
            NoteEvent::on(0, 60, 100),
            NoteEvent::on(0, 64, 100),
            NoteEvent::on(0, 67, 100),
        ],
        3_000 * 6,
        &mut out,
    );
    let ons: Vec<u8> = out
        .as_slice()
        .iter()
        .filter(|e| e.is_on())
        .map(|e| e.pitch)
        .collect();
    assert_eq!(ons, [60, 64, 67, 64, 60, 64]);
}

#[test]
fn hostile_settings_and_tempos_are_clamped() {
    for k in MIDI_FX.iter().map(|s| s.kind) {
        let mut fx = make_midi_fx(k, f64::NAN).unwrap();
        for i in 0..8 {
            fx.set(i, f32::NAN);
            fx.set(i, f32::INFINITY);
            fx.set(i, -1e30);
        }
        fx.set_tempo(f32::NAN);
        fx.set_tempo(0.0);
        let mut out = Events::default();
        fx.process(&[NoteEvent::on(0, 127, 127)], 0, &mut out);
        fx.process(&[NoteEvent::off(0, 127)], 1, &mut out);
        fx.all_notes_off(&mut out);
        assert_eq!(fx.sounding(), 0, "{k}");
    }
    assert!(make_midi_fx("kazoo", RATE).is_none());
    let mut c = MidiChain::default();
    for _ in 0..MAX_MIDI_FX {
        assert!(c.push(make_midi_fx("transpose", RATE).unwrap()));
    }
    assert!(!c.push(make_midi_fx("transpose", RATE).unwrap()));
}

#[test]
fn a_flood_reports_lost_offs_so_the_instrument_releases_all() {
    let mut c = chain(&["chord"]);
    let flood: Vec<NoteEvent> = (0..MAX_EVENTS as u32)
        .map(|i| NoteEvent::on(i % 64, (i % 120) as u8, 100))
        .collect();
    c.process(&flood, 64);
    let offs: Vec<NoteEvent> = (0..120).map(|p| NoteEvent::off(0, p)).collect();
    // Either every off arrived, or the chain says some were lost.
    let lost = c.process(&offs, 64).lost_off();
    assert!(lost || c.sounding() == 0);
}

#[derive(Debug, Clone)]
enum Step {
    Key(u8, u8),
    Lift(u8),
    Turn(usize, usize, f32),
    Block(u32),
    AllOff,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0u8..128, 0u8..128).prop_map(|(p, v)| Step::Key(p, v)),
        (0u8..128).prop_map(Step::Lift),
        (0usize..4, 0usize..5, -200f32..200.0).prop_map(|(s, i, v)| Step::Turn(s, i, v)),
        (0u32..4096).prop_map(Step::Block),
        Just(Step::AllOff),
    ]
}

proptest! {
    /// Whatever is played and turned, once every key is lifted (or all
    /// notes off), the instrument holds nothing.
    #[test]
    fn no_midi_fx_chain_strands_a_note(
        kinds in proptest::collection::vec(0usize..4, 0..=MAX_MIDI_FX),
        steps in proptest::collection::vec(step(), 0..200),
    ) {
        let names: Vec<&str> = kinds.iter().map(|k| MIDI_FX[*k].kind).collect();
        let mut c = chain(&names);
        c.set_tempo(300.0);
        let mut keys = [false; 128];
        let mut held = [false; 128];
        let mut pending: Vec<NoteEvent> = Vec::new();
        for s in steps {
            match s {
                Step::Key(p, v) => { pending.push(NoteEvent::on(0, p, v)); keys[usize::from(p)] = v > 0; }
                Step::Lift(p) => { pending.push(NoteEvent::off(0, p)); keys[usize::from(p)] = false; }
                Step::Turn(slot, i, v) => c.set(slot, i, v),
                Step::Block(n) => {
                    let out = c.process(&pending, n);
                    if out.lost_off() { held = [false; 128]; } else { held_after(&mut held, out.as_slice()); }
                    pending.clear();
                }
                Step::AllOff => {
                    c.process(&pending, 1);
                    pending.clear();
                    c.all_notes_off();
                    held = [false; 128]; // the instrument releases all too
                    keys = [false; 128];
                }
            }
        }
        for p in 0..128u8 {
            if keys[usize::from(p)] { pending.push(NoteEvent::off(0, p)); }
        }
        // Lift everything, then let any arpeggio finish its last step.
        for n in [64u32, 100_000] {
            let out = c.process(&pending, n);
            if out.lost_off() { held = [false; 128]; } else { held_after(&mut held, out.as_slice()); }
            pending.clear();
        }
        prop_assert!(held.iter().all(|h| !h), "stuck: {:?}", held.iter().positions());
        prop_assert_eq!(c.sounding(), 0);
    }
}

trait Positions {
    fn positions(self) -> Vec<usize>;
}
impl<'a, I: Iterator<Item = &'a bool>> Positions for I {
    fn positions(self) -> Vec<usize> {
        self.enumerate()
            .filter(|(_, h)| **h)
            .map(|(i, _)| i)
            .collect()
    }
}
