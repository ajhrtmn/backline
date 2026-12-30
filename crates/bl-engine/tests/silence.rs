//! "Why can't I hear this?" against the ear (alpha piece 4's exit test): in
//! 300 random songs, a track that can't be heard is given its reasons, one
//! that can isn't given any, and mending all it names makes it heard. The
//! referee knows no rules: it plays the song with the track and without it.

mod common;

use bl_commands::mend::Row;
use bl_commands::why::{sheet, Sheet};
use bl_commands::{CommandLog, Context};
use bl_model::{NodeId, NodeKind, Project};
use common::*;

const RATE: i64 = 48_000;
/// Of a sound that's 0.16 at its loudest: 50 dB down is heard, 80 isn't.
const HEARD: f32 = 1e-4;

/// Something that may silence a track, or let it be heard.
fn silencing(a: &mut Any) -> String {
    let (t, u, n) = (a.of(STRIPS), a.of(STRIPS), 1 + a.up_to(5));
    let far = ["-90", "-144", "-3", "0"];
    match a.up_to(24) {
        0 | 1 => format!("mute {t} on"),
        2 => format!("solo {t}"),
        3 | 4 => format!("track.active {t} off"),
        5 | 6 => format!("fader.set {t} {}", a.of(&far)),
        7 => format!(
            "send.set {t} {u} {} {}",
            a.of(&["-90", "-6"]),
            a.of(&["", "--pre"])
        ),
        8 | 9 => format!("track.output {t} {u}"),
        10 => format!(
            "track.move {t} {}",
            a.of(&["--top", "--in Drums", "--in Gtrs", "--in Room"])
        ),
        11 => lane(a, t, "mute", &["on", "off"]),
        12 => lane(a, t, "fader", &far),
        13 => lane(a, t, &format!("send:{u}"), &["-90", "-3"]),
        14 | 15 => format!("clip.mute T{n}#1"),
        // A clip's gain stops at 48 dB down, and so does its line.
        16 => format!("clip.gain T{n}#1 {}", a.of(&["-48", "-6", "12"])),
        22 | 23 => format!("clip.line T{n}#1 0s={}", a.of(&["-48", "-6"])),
        17 => format!("clip.split T{n}#1 1.{}s", a.up_to(9)),
        18 => format!("clip.add T{n} gone {}s 2s", a.up_to(4)),
        19 => format!("clip.remove T{n}#1"),
        20 => format!("master.fader {}", a.of(&["-100", "0", "0", "0"])),
        _ => format!("clip.move T{n}#1 {}s", a.up_to(8)),
    }
}

/// It changes just after two seconds: every place that's asked about has its second
/// on one side of that.
fn lane(a: &mut Any, t: &str, setting: &str, values: &[&str]) -> String {
    let (v, w) = (a.of(values), a.of(values));
    format!("auto.draw {t} {setting} 0s={v}:hold,2.2s={w}:hold")
}

/// A second of the song from a place.
fn second(p: &Project, at: i64) -> [Vec<f32>; 2] {
    let mut fed = Fed::of(p);
    fed.engine.go_to(at);
    fed.play(RATE as usize, &[512])
}

fn say(p: &mut Project, line: &str) {
    let mut log = CommandLog::default();
    let done = log.run(p, line, &Context { now_ms: 0 });
    done.unwrap_or_else(|e| panic!("{line}: {e}"));
}

/// Whether the song sounds different without it.
fn ear(p: &Project, id: NodeId, at: i64, with: &[Vec<f32>; 2]) -> bool {
    // Its mute lane, if it has one, counts and not the switch.
    let mut p = p.fork_now(None).unwrap();
    let mut log = CommandLog::default();
    run(&mut p, &mut log, &[format!("auto.on {id} mute off")]);
    say(&mut p, &format!("mute {id} on"));
    let without = second(&p, at);
    farthest(with, &without) > HEARD
}

fn asked(p: &Project, id: NodeId, at: i64) -> Sheet {
    sheet(&p.snapshot(), id, at, &|sound| sound == "gone").unwrap()
}

/// Do what the first way to mend each thing says, until nothing is left but
/// `leave`. What a line can't do by itself is done as a person would.
fn mend(p: &mut Project, id: NodeId, at: &mut i64, leave: Option<&str>, story: &str) {
    for _ in 0..40 {
        let sheet = asked(p, id, *at);
        let left = |r: &&Row| Some(r.says.as_str()) != leave;
        let Some(row) = sheet.rows.iter().find(left) else {
            return;
        };
        if std::env::var_os("BL_TELL").is_some() {
            println!(
                "  {} -> {:?}",
                brief(&sheet),
                row.fixes.first().map(|f| &f.line)
            );
        }
        match row.fixes.first().map(|f| f.line.as_str()) {
            None => {
                assert!(
                    row.says.starts_with("Nothing plays into"),
                    "{story}\n{sheet:?}"
                );
                let s = p.snapshot();
                let bus = s.find(id).unwrap();
                let name = row.says["Nothing plays into ".len()..]
                    .split(':')
                    .next()
                    .unwrap();
                let bus = if bus.name == name { id } else { named(p, name) };
                say(p, "track.add audio Fresh");
                say(p, &format!("clip.add Fresh a9 {at} 2s"));
                let kind = p.snapshot().find(bus).unwrap().kind;
                match kind {
                    NodeKind::AuxTrack => say(p, &format!("track.output Fresh {bus}")),
                    _ => say(p, &format!("track.move Fresh --in {bus}")),
                }
                let fresh = named(p, "Fresh");
                say(p, &format!("track.rename {fresh} \"Was fresh\""));
            }
            Some("mend.window") => {
                let s = p.snapshot();
                let walk = s.walk();
                let clips = walk.iter().flat_map(|(_, n)| n.clips.iter());
                let lost: Vec<_> = clips.filter(|c| c.asset == "gone").collect();
                assert!(!lost.is_empty(), "{story}");
                for c in lost {
                    say(p, &format!("clip.remove {}", c.id));
                    let on = walk.iter().find(|(_, n)| n.clips.contains(c)).unwrap().1.id;
                    say(p, &format!("clip.add {on} a9 {} 2s", c.start));
                }
            }
            // With one thing left, it's asked at the same place.
            Some(l) if l.starts_with("transport.goto ") && leave.is_some() => {
                let on = named(p, row.says.split(" has nothing").next().unwrap());
                say(p, &format!("clip.add {on} a9 {at} 2s"));
            }
            Some(l) if l.starts_with("transport.goto ") => {
                *at = l["transport.goto ".len()..].parse().unwrap();
            }
            Some(l) if l.starts_with("arm ") => {
                // There's nobody to sing here.
                let on = l.split(' ').nth(1).unwrap().to_owned();
                say(p, &format!("clip.add {on} a9 {at} 2s"));
            }
            Some(l) => {
                let l = l.to_owned();
                say(p, &l);
            }
        }
    }
    panic!("it's never done: {story}\n{:?}", asked(p, id, *at));
}

fn named(p: &Project, name: &str) -> NodeId {
    let s = p.snapshot();
    let walk = s.walk();
    let found = walk.iter().find(|(_, n)| n.name == name);
    found.unwrap_or_else(|| panic!("no {name}")).1.id
}

fn brief(sheet: &Sheet) -> String {
    let says: Vec<_> = sheet.rows.iter().map(|r| r.says.as_str()).collect();
    format!("{}: {}", sheet.name, says.join("; "))
}

/// A third of them. The nightly plays new ones: BL_SEED=<its number>
/// BL_SONGS=1 plays one again.
fn songs(third: u64) {
    let many = from_environment("BL_SONGS", 300).div_ceil(3);
    let first = from_environment("BL_SEED", 1) + third * many;
    let (mut silent, mut heard, mut wrong) = (0, 0, Vec::new());
    for seed in first..first + many {
        let mut a = Any(seed * 0x9E37_79B9 + 5);
        let (mut p, mut log) = (song(BAND), CommandLog::default());
        let lines: Vec<String> = (0..8).map(|_| silencing(&mut a)).collect();
        run(&mut p, &mut log, &lines);
        let at = [0, RATE, 5 * RATE / 2, 5 * RATE][a.up_to(4)];
        let story = format!("song {seed} at {at}: {lines:?}");
        let with = second(&p, at);
        let ids: Vec<NodeId> = p.snapshot().walk().iter().map(|(_, n)| n.id).collect();
        for &id in &ids {
            let told = asked(&p, id, at);
            let truth = ear(&p, id, at, &with);
            if told.rows.is_empty() != truth {
                wrong.push(format!("heard: {truth}, told: {}\n  {story}", brief(&told)));
                continue;
            }
            if truth {
                heard += 1;
                continue;
            }
            silent += 1;
            let (mut q, mut there) = (p.fork_now(None).unwrap(), at);
            mend(&mut q, id, &mut there, None, &story);
            let now = second(&q, there);
            if !ear(&q, id, there, &now) {
                wrong.push(format!("mended, not heard: {}\n  {story}", brief(&told)));
            }
            // And with one of them left, it still isn't: none is made up.
            if told.rows.len() > 1 {
                let one = told.rows[a.up_to(told.rows.len())].says.as_str();
                let (mut q, mut there) = (p.fork_now(None).unwrap(), at);
                mend(&mut q, id, &mut there, Some(one), &story);
                let now = second(&q, there);
                if ear(&q, id, there, &now) {
                    wrong.push(format!(
                        "heard without mending \"{one}\": {}\n  {story}",
                        brief(&told)
                    ));
                }
            }
        }
    }
    let some = wrong[..wrong.len().min(8)].join("\n");
    assert!(
        wrong.is_empty(),
        "{} wrong of {silent} silent and {heard} heard:\n{some}",
        wrong.len()
    );
    println!("{silent} silent tracks named right, {heard} heard ones left alone");
    assert!(
        many < 50 || silent > 2 * many && heard > many,
        "{silent} silent, {heard} heard"
    );
}

#[test]
fn a_hundred_songs_say_why_a_track_is_silent_and_mend_it() {
    songs(0);
}

#[test]
fn another_hundred_say_why_a_track_is_silent_and_mend_it() {
    songs(1);
}

#[test]
fn a_third_hundred_say_why_a_track_is_silent_and_mend_it() {
    songs(2);
}
