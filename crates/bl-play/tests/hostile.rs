//! Any run of edits, as musicians and slips of the hand make them: a song
//! worked out from the one before it is the song worked out from nothing,
//! and the steps between them are none.

use bl_commands::{CommandLog, Context};
use bl_model::{Project, TakeId};
use bl_play::{during_take, plan, song_from, EngineSong, Listening, StepKind};
use std::fmt::Write;

/// Numbers by chance, the same for the same seed.
struct Any(u64);

impl Any {
    fn up_to(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n as u64) as usize
    }
    fn of(&mut self, all: &[&str]) -> String {
        all[self.up_to(all.len())].to_string()
    }
    fn track(&mut self) -> String {
        self.of(&[
            "Kick", "Snare", "Bass", "Vox", "Drums", "Gtrs", "Keys", "Pad", "Verb", "Echo", "nope",
        ])
    }
    fn strip(&mut self) -> String {
        if self.up_to(4) == 0 {
            "master".into()
        } else {
            self.track()
        }
    }
    fn place(&mut self) -> String {
        format!("{:.2}s", self.up_to(48) as f64 * 0.25)
    }
    fn clip(&mut self) -> String {
        format!(
            "{}#{}",
            self.of(&["Kick", "Snare", "Vox", "Bass"]),
            1 + self.up_to(4)
        )
    }
    fn keys(&mut self) -> String {
        self.of(&["Keys", "Pad"])
    }
    fn n(&mut self, from: i64, n: usize) -> i64 {
        from + self.up_to(n) as i64
    }
    fn setting(&mut self) -> String {
        self.of(&[
            "fader",
            "fader",
            "pan",
            "mute",
            "send:Verb",
            "send:Echo",
            "1.threshold",
            "1.gain",
            "1.midGain1",
            "2.length",
            "1.wet",
            "2.mix",
            "1.blend",
            "1.blend",
            "2.blend",
            "instrument.cutoff",
            "instrument.level",
            "midi1.rate",
            "midi1.semitones",
        ])
    }
    fn points(&mut self) -> String {
        let n = 1 + self.up_to(4);
        let one = |a: &mut Any| {
            let shape = a.of(&[
                "",
                "",
                ":hold",
                ":fast",
                ":slow:50",
                ":s-curve:-30",
                ":stairs",
                ":linear:80",
            ]);
            format!("{}={}{shape}", a.place(), a.n(-24, 30))
        };
        (0..n).map(|_| one(self)).collect::<Vec<_>>().join(",")
    }
    fn on_off(&mut self) -> String {
        self.of(&["on", "off"])
    }
    fn next(&mut self) -> String {
        let (t, u, s) = (self.track(), self.track(), self.strip());
        let (slot, other) = (self.n(1, 4), self.n(1, 4));
        let (c, at, to) = (self.clip(), self.place(), self.place());
        let (k, bar, bar2) = (self.keys(), self.n(1, 6), self.n(1, 6));
        let db = self.n(-30, 40);
        match self.up_to(78) {
            0 => format!(
                "track.add {} {t}",
                self.of(&["audio", "instrument", "aux", "stack", "folder", "vca"])
            ),
            1 => format!(
                "track.add {} {t} --in {}",
                self.of(&["audio", "instrument", "stack"]),
                self.of(&["Drums", "Gtrs"])
            ),
            2 => format!("track.delete {t}"),
            3 | 4 => format!(
                "track.move {t} {} --at {}",
                self.of(&["--top", "--in Drums", "--in Gtrs"]),
                self.up_to(5)
            ),
            5 => format!("track.rename {t} {u}"),
            6 => format!("fader.set {t} {db}"),
            7 => format!("pan.set {t} {}", self.of(&["L30", "R100", "C"])),
            8 => format!("mute {t}"),
            9 => format!("solo {t}"),
            10 => format!("mono {t}"),
            11 => format!("arm {t}"),
            12 => format!("track.meter {t} {}", self.of(&["pre", "post"])),
            13 => format!("track.active {t} {}", self.on_off()),
            14 | 15 => format!(
                "track.output {t} {}",
                self.of(&["main", "Verb", "Echo", "Drums", "Gtrs"])
            ),
            16 | 17 => format!(
                "send.set {t} {} {db}{}",
                self.of(&["Verb", "Echo", "Kick"]),
                self.of(&["", "", " --pre"])
            ),
            18 => format!("send.remove {t} {}", self.of(&["Verb", "Echo"])),
            19 => format!(
                "send.on {t} {} {}",
                self.of(&["Verb", "Echo"]),
                self.on_off()
            ),
            20..=22 => format!(
                "insert.add {s} {}{}",
                self.of(&[
                    "compressor",
                    "gate",
                    "eq",
                    "limiter",
                    "utility",
                    "delay",
                    "chorus",
                    "reverb",
                    "phaser",
                    "multiband",
                    "stripline",
                    "saturation"
                ]),
                self.of(&["", " 1", " 2"])
            ),
            23 => format!("insert.remove {s} {slot}"),
            24 => format!("insert.move {s} {slot} {other}"),
            25 => format!("insert.bypass {s} {slot}"),
            26 => format!("insert.match {s} {slot}"),
            27 => format!("insert.delta {s} {slot}"),
            28 | 29 => format!(
                "insert.set {s} {slot} {} {}",
                self.of(&[
                    "threshold",
                    "ratio",
                    "mix",
                    "gain",
                    "ceiling",
                    "feedback",
                    "wet",
                    "level"
                ]),
                self.n(-10, 20)
            ),
            30 => format!(
                "insert.sidechain {t} {slot} {}",
                if self.up_to(3) == 0 { "none".into() } else { u }
            ),
            31 => format!(
                "insert.mix {s} {slot} {}",
                self.of(&["0", "30", "50", "99.9", "100"])
            ),
            32 => format!(
                "strip.apply {s} {}",
                self.of(&["vocal", "loud", "empty", "\"drum bus\""])
            ),
            33 => format!(
                "mod.add {t} {slot} lfo {}",
                self.of(&["threshold", "gain", "level"])
            ),
            34 => format!("mod.set {t} {slot} 1 rate {}", self.n(1, 5)),
            35 => format!("mod.remove {t} {slot} 1"),
            36 => format!(
                "mod.target {t} {slot} 1 blend {}",
                self.of(&["40", "-60", "off"])
            ),
            37 => format!(
                "instrument.set {k} {}",
                self.of(&["synth", "keys", "drums"])
            ),
            38 => format!(
                "instrument.param {k} {} {}",
                self.of(&["cutoff", "level", "attack"]),
                self.up_to(100)
            ),
            39 => format!(
                "{} {k}",
                self.of(&["instrument.bypass", "instrument.remove"])
            ),
            40 => format!(
                "midifx.add {k} {}",
                self.of(&["transpose", "chord", "velocity", "arp"])
            ),
            41 => format!("{} {k} 1", self.of(&["midifx.remove", "midifx.bypass"])),
            42 => format!(
                "midifx.param {k} 1 {} {}",
                self.of(&["semitones", "rate", "amount", "octaves"]),
                self.up_to(4)
            ),
            43 | 44 => format!(
                "clip.add {} {} {at} {to}",
                self.of(&["Kick", "Snare", "Vox", "Bass"]),
                self.of(&["tone", "quiet"])
            ),
            45 => format!(
                "clip.move {c} {at}{}{}",
                self.of(&["", "", " --to Bass", " --to Vox"]),
                self.of(&["", " --lanes"])
            ),
            46 => format!("clip.trim {c} {} {at}", self.of(&["start", "end"])),
            47 => format!("clip.split {c} {at}"),
            48 => format!("{} {c}", self.of(&["clip.delete", "clip.mute"])),
            49 => format!(
                "clip.fade {c} {} 0.5s --shape {}",
                self.of(&["in", "out"]),
                self.of(&["linear", "convex", "s-curve", "concave"])
            ),
            50 => format!("clip.gain {c} {db}"),
            51 => format!("clip.line {c}{}", self.of(&["", " 0=0 1s=-12", " 0=-6"])),
            52 => format!("clip.loop {c} {}", self.of(&["2", "3", "off"])),
            53 => format!("clip.new {k} {at} {to}"),
            54 | 55 => format!(
                "note.add {k}#1 {} {} 1/4",
                self.of(&["C4", "E4", "G3"]),
                self.up_to(8)
            ),
            56 => self.of(&[
                "note.remove Keys#1 #1",
                "note.edit Keys#1 #1 --pitch D4",
                "note.quantize Keys#1 1/8",
                "clip.loop Keys#1 3",
                "clip.loop Pad#1 2",
                "clip.split Keys#1 1.25s",
            ]),
            57 => format!("master.fader {db}"),
            58 => self.of(&[
                "master.mono",
                "click off",
                "click always",
                "click recording",
                "countin 0",
                "countin 2",
                "click.level -20",
                "song.key Bb",
            ]),
            59 => self.of(&[
                "song.tempo 90",
                "song.tempo 120",
                "song.meter 3/4",
                "song.meter 6/8",
                "version.save A",
                "version.restore A",
            ]),
            60 | 61 => format!(
                "tempo.add {bar}.1 {}{}",
                self.n(40, 200),
                self.of(&["", "", " --ramp"])
            ),
            62 => format!("tempo.remove {bar}.1"),
            63 => format!("tempo.move {bar}.1 {bar2}.3"),
            64 => format!("meter.add {bar} {}", self.of(&["3/4", "6/8", "7/8", "5/4"])),
            65 => format!("meter.remove {bar}"),
            66 => format!(
                "clip.follow {} {}",
                if self.up_to(2) == 0 {
                    c
                } else {
                    format!("{k}#1")
                },
                self.on_off()
            ),
            67 => format!(
                "clip.stretch {c} {}",
                self.of(&["1.5x", "0.7x", "off", "start 1s", "end 3s"])
            ),
            68 => self.of(&[
                "cycle",
                "cycle on",
                "cycle off",
                "cycle.clear",
                "cycle.set --from 1s --to 3s",
                "cycle.set --from 2.1 --to 3.3",
            ]),
            69 => format!(
                "comp.promote Vox {} --from {at} --to {to}",
                self.of(&["Low", "High", "#1"])
            ),
            70 => format!(
                "clip.crossfade {c} {} {}{}",
                self.of(&["start", "end"]),
                self.of(&["0", "0.02s", "1s"]),
                self.of(&["", " --shape linear"])
            ),
            71..=74 => format!("auto.draw {s} {} {}", self.setting(), self.points()),
            75 => format!(
                "auto.draw {t} {}",
                self.of(&["mute 1s=on,2s=off", "pan 0s=L50,4s=R50", "mute 0s=on"])
            ),
            76 => format!("auto.on {s} {} {}", self.setting(), self.on_off()),
            _ => self.of(&["undo", "undo", "redo", "clip.cut 2s", "clip.join Keys#1"]),
        }
    }
}

const START: &[&str] = &[
    "track.add stack Drums",
    "track.add audio Kick --in Drums",
    "track.add audio Snare --in Drums",
    "track.add folder Gtrs",
    "track.add audio Vox --in Gtrs",
    "track.add audio Bass",
    "track.add instrument Keys",
    "track.add instrument Pad",
    "track.add aux Verb",
    "track.add aux Echo",
    "instrument.set Keys synth",
    "instrument.set Pad keys",
    "insert.add Kick compressor",
    "insert.add Vox eq",
    "insert.add Vox delay",
    "insert.add Verb reverb",
    "send.set Vox Verb -12",
    "clip.add Kick tone 0s 4s",
    "clip.add Kick quiet 5s 2s",
    "clip.add Vox quiet 0s 6s",
    "comp.keep Vox Low",
    "comp.new Vox",
    "clip.add Vox tone 1s 3s",
    "comp.keep Vox High",
    "clip.new Keys 0s 4s",
    "note.add Keys#1 C4 0 1",
    "note.add Keys#1 E4 1 1",
    "midifx.add Keys arp",
    "auto.draw Kick fader 0s=-12,3s=0:s-curve,6s=-6",
    "auto.draw Vox 2.length 0s=100,4s=600",
    "auto.draw Vox send:Verb 1s=-20,2s=0",
    "mod.add Kick 1 lfo threshold",
];

/// All that an engine can ask of a song, in words.
fn told(s: &EngineSong) -> String {
    let mut out = format!("{:?} {:?}\n", s.settings(), (s.rate(), s.alternate()));
    writeln!(out, "{:?} {:?}", s.tempo_steps(), s.meter_steps()).unwrap();
    let rows = (-1..).zip(std::iter::once(None).chain(s.rows().iter().map(Some)));
    for (row, n) in rows {
        writeln!(out, "{n:?} {:?} {:?}", s.gains(row), s.lanes_of(row)).unwrap();
        let slots = n.map_or(s.settings().master_inserts.len(), |n| n.inserts.len());
        let wraps: Vec<_> = (0..slots).map(|k| s.wraps(row, k)).collect();
        let lines: Vec<_> = (0..slots)
            .map(|k| bl_play::lines(s, row, Some(k)))
            .collect();
        writeln!(
            out,
            "{wraps:?} {lines:?} {:?}",
            bl_play::lines(s, row, None)
        )
        .unwrap();
        let (Ok(r), Some(n)) = (usize::try_from(row), n) else {
            continue;
        };
        let ways = (s.return_bus(r), s.send_busses(r), s.output_row(r));
        let sends: Vec<_> = (0..n.sends.len())
            .map(|k| (s.rides(r, k), s.send_gains(r, k)))
            .collect();
        writeln!(out, "{:?} {ways:?} {sends:?}", s.clips_of(r)).unwrap();
    }
    out
}

fn number(name: &str, usual: u64) -> u64 {
    let set = std::env::var(name).ok();
    set.and_then(|v| v.parse().ok()).unwrap_or(usual)
}

/// More songs: `BL_SONGS=5000`; one again: `BL_SEED=<its number> BL_SONGS=1`.
#[test]
fn after_any_run_of_edits_a_song_is_what_it_would_be_from_nothing() {
    // The nightly asks for more, and other ones every night.
    let more = std::env::var("PROPTEST_CASES").is_ok();
    let night = if more {
        number("GITHUB_RUN_NUMBER", 0) * 1000
    } else {
        0
    };
    let from = number("BL_SEED", night + 1);
    let many = number("BL_SONGS", if more { 1000 } else { 40 });
    let (mut done, mut looked) = (0, 0);
    for seed in from..from + many {
        let mut p = Project::new(Some(1)).unwrap();
        let mut log = CommandLog::default();
        let mut run = |p: &mut Project, line: &str| {
            log.run(p, line, &Context { now_ms: 0 })
                .map_err(|e| e.to_string())
        };
        for l in START {
            run(&mut p, l).unwrap_or_else(|e| panic!("{l}: {e}"));
        }
        let mut any = Any(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut listening = Listening::new();
        let mut last = EngineSong::blank();
        for k in 0..80 {
            let line = any.next();
            done += usize::from(run(&mut p, &line).is_ok());
            let s = p.snapshot();
            if any.up_to(12) == 0 {
                // A take is listened to, there or not.
                let vox = s.walk().into_iter().find(|(_, n)| n.name == "Vox");
                if let Some((_, n)) = vox {
                    let take = n.takes.get(any.up_to(3)).map(|t| t.id.clone());
                    listening.insert(n.id, take.unwrap_or(TakeId("nope".into())));
                }
            }
            if any.up_to(3) == 0 {
                continue; // several edits at once
            }
            looked += 1;
            let at = format!("seed {seed}, edit {k}: {line}");
            let inserts = p.master_inserts();
            let cycle = bl_commands::playable_cycle(&s, 0).unwrap_or_default();
            let now = song_from(&s, &inserts, cycle, &listening, &last);
            let anew = song_from(&s, &inserts, cycle, &listening, &EngineSong::blank());
            assert_eq!(told(&now), told(&anew), "{at}");
            assert!(plan(&now, &anew).steps.is_empty(), "{at}");
            // During a take nothing is made or taken away, whatever was asked.
            if !last.is_blank() {
                let armed = s.walk().into_iter().map(|(_, n)| n.id).take(1);
                let held = during_take(&last, &now, &armed.collect::<Vec<_>>());
                let made = |w: StepKind| {
                    matches!(
                        w,
                        StepKind::Add | StepKind::Remove | StepKind::Move | StepKind::Chain
                    )
                };
                let steps = plan(&last, &held).steps;
                assert!(!steps.iter().any(|s| made(s.what)), "{at}: {steps:?}");
            }
            last = now;
        }
    }
    assert!(
        done as u64 > many * 20 && looked as u64 > many * 40,
        "{done} edits, {looked} songs"
    );
}

/// Rows, slots and sends that aren't there are nothing, never a panic.
#[test]
fn what_isnt_in_the_song_is_nothing() {
    let p = Project::new(Some(1)).unwrap();
    let s = song_from(
        &p.snapshot(),
        &[],
        (0, 0),
        &Default::default(),
        &EngineSong::blank(),
    );
    for row in [i32::MIN, -2, 0, 7, i32::MAX] {
        assert!(!s.wraps(row, usize::MAX) && !s.has_plugins(row.max(0), &[], None));
        assert!(bl_play::lines(&s, row, Some(9)).is_empty() && s.insert(row, 9).next().is_none());
        assert!(s.instrument(row).next().is_none() && s.midi_fx(row).next().is_none());
        let _ = (s.gains(row), s.lanes_of(row));
    }
    for row in [0, 7, usize::MAX] {
        assert!(s.clips_of(row).is_empty() && s.send_busses(row).is_empty());
        assert_eq!((s.return_bus(row), s.output_row(row)), (-1, -1));
        assert!(!s.rides(row, 3) && !s.is_rough(row) && s.hurry_copies(row) == Ok(0));
        let _ = s.send_gains(row, 3);
    }
}
