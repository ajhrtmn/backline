//! What the engine's tests share: songs from commands, and sounds from
//! nowhere. The sound called `a7` is the seventh of its kind, always the same.
#![allow(dead_code)] // each test uses some of it

use bl_commands::{CommandLog, Context};
use bl_engine::{Engine, Feeder, Maker, Mix, Piece, Sounds, Trap, PIECE};
use bl_model::{Clip, NodeKind, Project};
use bl_play::{song_from, EngineSong};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// Every test here plays with it: the audio path that asks for memory panics.
#[global_allocator]
static MEMORY: Trap = Trap;

/// Numbers by chance, the same for the same seed.
pub struct Any(pub u64);

impl Any {
    pub fn up_to(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n.max(1) as u64) as usize
    }
    pub fn of<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.up_to(all.len())]
    }
}

pub fn from_environment(name: &str, usual: u64) -> u64 {
    let v = std::env::var(name).ok();
    v.and_then(|v| v.parse().ok()).unwrap_or(usual)
}

/// Four seconds of each, a low note with some noise on it; one named `m…`
/// has one channel, `n…` has numbers in it that aren't, and `gone` isn't there.
pub struct Waves;

pub const LONG: u64 = 4 * 48_000;

pub fn wave(name: &str, i: u64) -> f32 {
    if i >= LONG {
        return 0.0;
    }
    let seed = name.bytes().fold(7u64, |s, b| s * 31 + u64::from(b));
    let hz = 60.0 + (seed % 700) as f64;
    let noise = (i.wrapping_mul(seed | 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as f64;
    let tone = (i as f64 * hz * std::f64::consts::TAU / 48_000.0).sin();
    let x = (0.12 * tone + 0.04 * (noise / (1u64 << 24) as f64 - 0.5)) as f32;
    match i % 911 {
        0 if name.starts_with('n') => f32::NAN,
        1 if name.starts_with('n') => f32::INFINITY,
        2 if name.starts_with('n') => -3e38,
        _ => x,
    }
}

impl Sounds for Waves {
    fn frames(&mut self, name: &str) -> Option<u64> {
        (name != "gone").then_some(LONG)
    }
    fn read(&mut self, name: &str, at: u64, frames: usize) -> Result<Piece, String> {
        // Made once: the same ones are asked for again and again.
        static MADE: Mutex<BTreeMap<(String, u64), Piece>> = Mutex::new(BTreeMap::new());
        let mut made = MADE.lock().unwrap();
        let piece = made.entry((name.into(), at)).or_insert_with(|| {
            let end = (at + frames as u64).min(LONG);
            let left: Vec<f32> = (at..end).map(|i| wave(name, i)).collect();
            let right = (!name.starts_with('m')).then(|| left.iter().map(|x| -0.5 * x).collect());
            Piece::new(left, right)
        });
        Ok(piece.clone())
    }
}

/// Do these to a song; those it won't have don't count.
pub fn run(p: &mut Project, log: &mut CommandLog, lines: &[String]) -> usize {
    let done = |l: &String| log.run(p, l, &Context { now_ms: 0 }).is_ok();
    lines.iter().map(done).filter(|d| *d).count()
}

pub fn song(lines: &[&str]) -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    let mut log = CommandLog::default();
    for l in lines {
        let done = log.run(&mut p, l, &Context { now_ms: 0 });
        done.unwrap_or_else(|e| panic!("{l}: {e}"));
    }
    p
}

pub fn heard(p: &Project, last: &EngineSong) -> EngineSong {
    let (s, inserts) = (p.snapshot(), p.master_inserts());
    song_from(&s, &inserts, (0, 0), &Default::default(), last)
}

/// An engine that's fed all it needs before every block.
pub struct Fed {
    pub engine: Engine,
    pub feeder: Feeder,
}

impl Fed {
    pub fn new(mix: Box<Mix>) -> Fed {
        let mut feeder = Feeder::default();
        feeder.follow(mix.score());
        let mut engine = Engine::new(mix);
        engine.roll(true);
        Fed { engine, feeder }
    }

    /// From the song's start.
    pub fn of(p: &Project) -> Fed {
        Fed::new(Maker::new().make(&heard(p, &EngineSong::blank()), &mut Waves))
    }

    pub fn put(&mut self, mix: Box<Mix>) {
        self.feeder.follow(mix.score());
        assert!(self.engine.put(mix).is_ok(), "it's the next one");
    }

    pub fn feed(&mut self, frames: usize) {
        let at = self.engine.at();
        let feed = self.feeder.next(at, at + frames as i64 + 1_000);
        for which in feed.go {
            assert!(self.engine.give(which, None).is_some());
        }
        for (which, name) in feed.come {
            let from = u64::from(which.piece) * PIECE as u64;
            let piece = Waves.read(&name, from, PIECE).unwrap();
            assert!(self.engine.give(which, Some(piece)).is_none());
        }
    }

    /// The next `frames`, in blocks of these sizes over and over: left, then
    /// right.
    pub fn play(&mut self, frames: usize, blocks: &[usize]) -> [Vec<f32>; 2] {
        let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
        let mut at = 0;
        for n in blocks.iter().cycle() {
            if at >= frames {
                break;
            }
            let end = (at + n).min(frames);
            self.feed(end - at);
            self.engine.play(&mut l[at..end], &mut r[at..end]);
            at = end;
        }
        [l, r]
    }
}

pub fn farthest(a: &[Vec<f32>; 2], b: &[Vec<f32>; 2]) -> f32 {
    let off = |k: usize| a[k].iter().zip(&b[k]).map(|(x, y)| (x - y).abs());
    off(0)
        .chain(off(1))
        .fold(0.0, |m, x| if x > m || x.is_nan() { x } else { m })
}

pub fn peak(x: &[Vec<f32>; 2]) -> f32 {
    x.iter().flatten().fold(0.0, |m, x| m.max(x.abs()))
}

/// The tracks of [`band`], and what can be done to them.
pub const STRIPS: &[&str] = &[
    "T1", "T2", "T3", "T4", "T5", "Drums", "Gtrs", "Room", "Verb", "Echo",
];

/// Five tracks with clips, two stacks, a folder and two busses.
pub const BAND: &[&str] = &[
    "track.add stack Drums",
    "track.add stack Gtrs --in Drums",
    "track.add folder Room",
    "track.add aux Verb",
    "track.add aux Echo",
    "track.add audio T1 --in Drums",
    "track.add audio T2 --in Drums",
    "track.add audio T3 --in Gtrs",
    "track.add audio T4 --in Room",
    "track.add audio T5",
    "clip.add T1 a1 0s 3s",
    "clip.add T2 a2 0.1s 2s",
    "clip.add T3 m3 0s 3.5s",
    "clip.add T4 a4 0.3s 3s",
    "clip.add T5 a5 0s 4s",
    "clip.loop T2#1 2",
    "clip.fade T1#1 in 0.5s --shape s-curve",
];

/// Something done to a strip's way through the mixer.
pub fn edit(a: &mut Any) -> String {
    let (t, u) = (a.of(STRIPS), a.of(STRIPS));
    let plugin = a.of(&["utility", "gate", "compressor", "limiter", "multiband"]);
    let n = 1 + a.up_to(2);
    match a.up_to(26) {
        0..=2 => format!("send.set {t} {u} -{} {}", a.up_to(20), a.of(&["", "--pre"])),
        3 | 4 => format!("send.remove {t} {u}"),
        5 | 6 => format!("track.output {t} {u}"),
        7 => format!("track.output {t} main"),
        8 => format!(
            "track.move {t} {}",
            a.of(&["--top", "--in Drums", "--in Gtrs", "--in Room"])
        ),
        9 | 10 => format!("insert.add {t} {plugin}"),
        11 => format!("insert.remove {t} {n}"),
        12 => format!("insert.sidechain {t} {n} {u}"),
        13 => format!("insert.bypass {t} {n}"),
        14 => format!("insert.mix {t} {n} {}", a.up_to(101)),
        15 => format!("mute {t}"),
        16 => format!("solo {t}"),
        17 => format!("track.active {t}"),
        18 => format!("fader.set {t} -{}", a.up_to(30)),
        19 => format!("pan.set {t} L{}", a.up_to(100)),
        20 => format!("mono {t}"),
        23 => format!("insert.delta {t} {n}"),
        24 => format!("insert.match {t} {n}"),
        21 => format!("clip.move T{}#1 0.{}s", 1 + a.up_to(5), a.up_to(9)),
        22 => format!("clip.split T{}#1 1.{}s", 1 + a.up_to(5), a.up_to(9)),
        _ => a
            .of(&[
                "undo",
                "redo",
                "master.mono",
                "master.fader -3",
                "insert.add master limiter",
            ])
            .into(),
    }
}

/// `many` tracks that play for four seconds from each of these places, with
/// `plugins` on each, so many to a stack. Made without commands: ten
/// thousand of those take a minute.
pub fn tracks(many: usize, to_a_stack: Option<usize>, plugins: &[&str], starts: &[i64]) -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    let mut stack = None;
    for t in 0..many {
        if to_a_stack.is_some_and(|n| t % n == 0) {
            let made = p.add_node(None, NodeKind::SummingStack, &format!("S{t}"));
            stack = Some(made.unwrap());
        }
        let name = format!("T{t}");
        let id = p.add_node(stack, NodeKind::AudioTrack, &name).unwrap();
        for start in starts {
            let clip = Clip {
                asset: format!("a{}", t % 40),
                start: start * 48_000,
                length: 4 * 48_000,
                ..Default::default()
            };
            p.add_clip(id, &clip).unwrap();
        }
        p.set_fader_db(id, -20.0).unwrap();
        for plugin in plugins {
            p.add_insert(id, None, plugin, &[]).unwrap();
        }
    }
    p
}

/// Some song: the band, and what chance did to it.
pub fn some_song(a: &mut Any, edits: usize) -> (Project, CommandLog) {
    let (mut p, mut log) = (song(BAND), CommandLog::default());
    let lines: Vec<String> = (0..edits).map(|_| edit(a)).collect();
    run(&mut p, &mut log, &lines);
    (p, log)
}
