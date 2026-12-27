//! Something to play: eight bars at 120, 16 tracks, played on our own
//! instruments from patterns written by hand. Goes round without a seam.

use crate::engine::TRACKS;
use bl_dsp::{make_instrument, NoteEvent};

pub const NAMES: [&str; TRACKS] = [
    "Kick",
    "Snare",
    "Clap",
    "Hats",
    "Open hat",
    "Toms",
    "Ride",
    "Bass",
    "Sub",
    "Keys left",
    "Keys right",
    "Pad",
    "Strings",
    "Arp",
    "Lead",
    "Bells",
];
const BARS: usize = 8;
/// Roots and thirds' kinds: Am F C G, Am F Dm E.
const CHORDS: [(u8, bool); BARS] = [
    (57, false),
    (53, true),
    (60, true),
    (55, true),
    (57, false),
    (53, true),
    (50, false),
    (52, true),
];
const LEAD: [&[(usize, u8)]; 4] = [
    &[(0, 76), (6, 74), (8, 72)],
    &[(0, 69), (4, 72), (10, 77)],
    &[(0, 76), (6, 79), (12, 74)],
    &[(0, 71), (8, 74)],
];

/// Frames once round.
pub fn frames(rate: f64) -> usize {
    (rate * 2.0) as usize * BARS
}

/// (sixteenth in the bar, pitch, velocity, sixteenths long) for one bar.
fn bar(track: usize, bar: usize) -> Vec<(usize, u8, u8, usize)> {
    let hits = |steps: &str, pitch: u8, loud: u8| -> Vec<(usize, u8, u8, usize)> {
        let at = steps.bytes().enumerate();
        at.filter(|(_, c)| *c != b'.')
            .map(|(i, c)| (i, pitch, if c == b'X' { loud } else { loud / 2 }, 1))
            .collect()
    };
    let (root, major) = CHORDS[bar % BARS];
    let third = root + if major { 4 } else { 3 };
    let chord = [root, third, root + 7, root + 12];
    let last = bar % 4 == 3;
    match track {
        0 => hits(
            if last {
                "X.....X...X...X."
            } else {
                "X.....X...X....."
            },
            36,
            115,
        ),
        1 => hits(
            if last {
                "....X..x....X.xx"
            } else {
                "....X..x....X..."
            },
            38,
            100,
        ),
        2 => hits("............X...", 39, 80),
        3 => hits("X.x.X.x.X.x.X.x.", 42, 80),
        4 => hits(
            if bar % 2 == 1 {
                "..............X."
            } else {
                "......X........."
            },
            46,
            70,
        ),
        5 if last => [(8, 48), (10, 48), (12, 45), (14, 41)]
            .map(|(s, p)| (s, p, 95, 1))
            .to_vec(),
        5 => vec![],
        6 => hits("X...x...X...x...", 51, 60),
        7 => [0, 3, 6, 8, 11, 14]
            .map(|s| (s, root - 24 + if s == 14 { 12 } else { 0 }, 100, 2))
            .to_vec(),
        8 => vec![(0, root - 24, 90, 14)],
        9 => vec![(0, root - 12, 80, 7), (8, root - 5, 70, 7)],
        10 => [2, 7, 10]
            .iter()
            .flat_map(|s| chord[..3].iter().map(|p| (*s, *p, 75, 2)))
            .collect(),
        11 => chord[..3].iter().map(|p| (0, *p, 70, 15)).collect(),
        12 => vec![(0, root + 12, 60, 15), (0, root + 19, 60, 15)],
        13 => (0..16)
            .map(|s| (s, chord[[0, 1, 2, 3, 2, 1][s % 6]] + 12, 60, 1))
            .collect(),
        14 => LEAD[bar % 4].iter().map(|(s, p)| (*s, *p, 85, 4)).collect(),
        _ => vec![(4, third + 24, 60, 4), (12, root + 24, 50, 4)],
    }
}

/// Track `t`, once round: left, right, left, …
pub fn track(t: usize, rate: f64) -> Vec<f32> {
    let (kind, sets, level): (&str, &[(usize, f32)], f32) = match t {
        0..=6 => ("drums", &[], 0.8),
        7 => ("synth", &[(5, 700.0), (13, 40.0)], 0.7),
        8 => ("synth", &[(0, 3.0), (1, 3.0), (3, 0.0)], 0.7),
        9 | 10 => ("keys", &[], 0.7),
        11 => ("synth", &[(5, 900.0), (11, 600.0), (14, 900.0)], 0.35),
        12 => ("synth", &[(5, 1_800.0), (11, 900.0), (14, 900.0)], 0.3),
        13 => ("synth", &[(0, 1.0), (12, 120.0), (13, 0.0)], 0.35),
        14 => ("synth", &[(3, 12.0), (14, 300.0)], 0.4),
        _ => ("keys", &[(1, 90.0)], 0.5),
    };
    let len = frames(rate);
    let mut out = vec![0.0f32; len * 2];
    let Some(mut player) = make_instrument(kind, rate) else {
        return out;
    };
    for (i, v) in sets {
        player.set(*i, *v);
    }
    let step = rate * 0.125;
    let mut events: Vec<(usize, u8, u8)> = vec![];
    for b in 0..BARS {
        for (s, pitch, velocity, long) in bar(t, b) {
            let at = |s: usize| ((b * 16 + s) as f64 * step) as usize;
            events.push((at(s), pitch, velocity));
            events.push((at(s + long) - 1, pitch, 0));
        }
    }
    events.sort_by_key(|e| (e.0, e.2));
    // Twice round, keeping the second: what rang over the end rings into the start.
    const BLOCK: usize = 512;
    let pan = [
        0.0, 0.0, 0.2, -0.3, 0.3, 0.1, 0.4, 0.0, 0.0, -0.4, 0.4, 0.0, 0.0, -0.5, 0.1, 0.5,
    ][t % TRACKS];
    let (mut l, mut r) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
    for round in 0..2 {
        let mut at = 0;
        while at < len {
            let n = BLOCK.min(len - at);
            let now: Vec<NoteEvent> = events
                .iter()
                .filter(|e| (at..at + n).contains(&e.0))
                .map(|e| NoteEvent::on((e.0 - at) as u32, e.1, e.2))
                .collect();
            player.render(&now, &mut [&mut l[..n], &mut r[..n]]);
            if round == 1 {
                for i in 0..n {
                    out[(at + i) * 2] = l[i] * level * (1.0 - pan);
                    out[(at + i) * 2 + 1] = r[i] * level * (1.0 + pan);
                }
            }
            at += n;
        }
    }
    out
}
