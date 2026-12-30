//! Fuzzing everything the GUI can do: random sequences of commands, some
//! well-formed, some garbled, checking after every step that
//! - nothing panics,
//! - the song stays within the model's limits,
//! - it saves and loads back to the same song,
//! - replaying the log of what changed gives the same song.
//!
//! Raise the case count with `PROPTEST_CASES` (the nightly job does).

use bl_commands::{quote, run, CommandLog, Context};
use bl_model::{limits, Clip, NewTake, Project, ProjectSnapshot, Recordings, TakePart};
use proptest::prelude::*;

mod common;

const CTX: Context = Context {
    now_ms: 1_766_000_000_000,
};

fn name() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => prop::sample::select(vec!["Kick", "Snare", "Bass", "Vox", "Drums", "Gtrs", "Keys"]).prop_map(String::from),
        1 => prop::sample::select(vec!["Drums/Kick", "Gtrs/Vox", "0@1", "3@1", "kick", ""]).prop_map(String::from),
        1 => ".{0,12}",
    ]
}

fn number() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => (-150.0f64..20.0).prop_map(|v| format!("{v:.2}")),
        1 => prop::sample::select(vec!["-inf", "nan", "inf", "1e308", "-0", "L30", "R100", "C", "x", ""]).prop_map(String::from),
    ]
}

/// Positions as people type them, plus nonsense.
fn pos() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => (0.0f64..12.0).prop_map(|v| format!("{v:.3}s")),
        2 => (0i64..600_000).prop_map(|v| v.to_string()),
        1 => prop::sample::select(vec!["0", "-1s", "1:02.5", "99:99", "1e30s", "nan", "", "x"]).prop_map(String::from),
    ]
}

/// A clip: mostly <track>#<n>, sometimes a bad name.
fn clip_ref() -> impl Strategy<Value = String> {
    prop_oneof![
        5 => (prop::sample::select(vec!["Kick", "Snare", "Vox", "Bass"]), 1usize..5).prop_map(|(t, n)| format!("{}#{n}", quote(t))),
        1 => prop::sample::select(vec!["Drums#1", "Kick#0", "Kick#", "nope", "1@1", ""]).prop_map(String::from),
    ]
}

fn mode() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "",
        "",
        " --mode grid",
        " --mode shuffle",
        " --mode spot",
        " --mode grid --grid 1/16",
        " --mode shuffle --grid 1/8t",
        " --mode bogus",
        " --grid bar",
    ])
}

fn beat() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => (0.0f64..16.0).prop_map(|v| format!("{v:.2}")),
        2 => prop::sample::select(vec!["1/4", "3/8", "1/16", "480t", "1t"]).prop_map(String::from),
        1 => prop::sample::select(vec!["0", "-1", "1/0", "nan", "1e300", "", "x", "999999999999t"]).prop_map(String::from),
    ]
}

fn note_command() -> impl Strategy<Value = String> {
    let pitch = prop_oneof![
        3 => (0u8..128).prop_map(|p| p.to_string()),
        2 => prop::sample::select(vec!["C4", "F#3", "Eb5", "G9", "C-1"]).prop_map(String::from),
        1 => prop::sample::select(vec!["128", "-1", "H2", "", "C99"]).prop_map(String::from),
    ];
    let clip = prop_oneof![
        5 => (1usize..4).prop_map(|n| format!("Keys#{n}")),
        1 => prop::sample::select(vec!["Kick#1", "Keys#0", "nope"]).prop_map(String::from),
    ];
    let note = prop_oneof![
        4 => (1usize..12).prop_map(|n| format!("#{n}")),
        1 => prop::sample::select(vec!["#0", "#", "n1@1", "", "#1,#2,#3"]).prop_map(String::from),
    ];
    let vel = prop::sample::select(vec![
        "",
        " --vel 1",
        " --vel 127",
        " --vel 64",
        " --vel 0",
        " --vel 300",
    ]);
    let timing = prop_oneof![
        Just(String::new()),
        prop::sample::select(vec![" 1/8", " 1/16t", " bar", " 1/7", " 0"]).prop_map(String::from),
        prop::sample::select(vec![
            " --strength 50",
            " --strength 101",
            " --swing 66",
            " --swing 40",
            " --ends",
            " --notes #1,#2",
            " --notes #99"
        ])
        .prop_map(String::from),
        prop::sample::select(vec![
            " --time 30t",
            " --time 2",
            " --vel 20",
            " --vel 200",
            " --seed 5",
            " --seed x"
        ])
        .prop_map(String::from),
    ];
    prop_oneof![
        2 => (pos(), pos()).prop_map(|(at, len)| format!("clip.new Keys {} {}", quote(&at), quote(&len))),
        1 => prop::sample::select(vec!["scale.lock", "scale.lock off", "scale.lock D dorian", "scale.lock Bbm", "scale.lock X"]).prop_map(String::from),
        1 => clip.clone().prop_map(|c| format!("note.toscale {c}")),
        1 => (clip.clone(), timing.clone()).prop_map(|(c, f)| format!("note.quantize {c}{f}")),
        1 => (clip.clone(), timing).prop_map(|(c, f)| format!("note.humanize {c}{f}")),
        6 => (clip.clone(), pitch.clone(), beat(), beat(), vel.clone())
            .prop_map(|(c, p, b, l, v)| format!("note.add {c} {} {} {}{v}", quote(&p), quote(&b), quote(&l))),
        3 => (clip.clone(), note.clone(), pitch, beat(), vel)
            .prop_map(|(c, n, p, b, v)| format!("note.edit {c} {} --pitch {} --at {}{v}", quote(&n), quote(&p), quote(&b))),
        2 => (clip.clone(), note).prop_map(|(c, n)| format!("note.remove {c} {}", quote(&n))),
        1 => clip.prop_map(|c| format!("note.list {c}")),
        2 => (prop::sample::select(vec!["cutoff", "reso", "osc1", "osc2", "level", "attack", "nope", ""]), number())
            .prop_map(|(k, v)| format!("instrument.param Keys {} {}", quote(k), quote(&v))),
        1 => prop::sample::select(vec!["instrument.set Keys synth", "instrument.set Keys kazoo", "instrument.remove Keys", "instrument.bypass Keys", "instrument.set Kick synth"]).prop_map(String::from),
    ]
}

/// What a window renders: here only planned (`planned`).
fn print_command() -> impl Strategy<Value = String> {
    let flag = prop::sample::select(vec!["", " on", " off", " maybe"]);
    let clips = prop::sample::select(vec![
        "Keys#1",
        "Kick#1,Kick#2",
        "Kick#1,Kick#1",
        "Kick#1,Vox#1",
        "nope",
        "",
        ",",
    ]);
    prop_oneof![
        3 => name().prop_map(|n| format!("track.bounce {}", quote(&n))),
        2 => (name(), flag).prop_map(|(n, w)| format!("track.freeze {}{w}", quote(&n))),
        2 => clips.prop_map(|c| format!("clip.bounce {}", quote(c))),
        2 => (pos(), pos(), name()).prop_map(|(a, b, n)| format!("range.bounce --from {} --to {} --tracks {}", quote(&a), quote(&b), quote(&n))),
    ]
}

/// A bounce or freeze line comes to a job that can be made, or says why not,
/// and changes nothing by itself.
fn planned(p: &Project, line: &str) -> Result<(), TestCaseError> {
    use bl_commands::{to_print, ToPrint};
    use bl_model::PrintJob;
    match to_print(p, line) {
        Err(e) => prop_assert!(!e.to_string().is_empty()),
        Ok(ToPrint::Said(said)) => prop_assert!(!said.is_empty()),
        Ok(ToPrint::Line(line)) => prop_assert!(line.starts_with("track.unfreeze ")),
        Ok(ToPrint::Job(PrintJob::Bounce(of), said)) => {
            let songs = p.plan_bounce(&of).map(|b| b.songs().len());
            prop_assert!(songs.is_ok_and(|n| n > 0), "{line}: {said}");
        }
        Ok(ToPrint::Job(..)) => {}
    }
    Ok(())
}

/// Whether automation follows the clips.
fn lanes() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec!["", " --lanes"])
}

fn clip_command() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => note_command(),
        3 => (prop::sample::select(vec!["Kick", "Snare", "Vox", "Bass", "Drums"]), pos(), pos())
            .prop_map(|(t, at, len)| format!("clip.add {} take {} {}", quote(t), quote(&at), quote(&len))),
        2 => (clip_ref(), pos(), proptest::option::of(prop::sample::select(vec!["Kick", "Vox", "Drums", "Bass"])), lanes())
            .prop_map(|(c, at, to, l)| match to {
                Some(t) => format!("clip.move {c} {} --to {}{l}", quote(&at), quote(t)),
                None => format!("clip.move {c} {}{l}", quote(&at)),
            }),
        2 => (clip_ref(), prop::sample::select(vec!["start", "end", "middle"]), pos())
            .prop_map(|(c, e, at)| format!("clip.trim {c} {e} {}", quote(&at))),
        2 => (clip_ref(), prop::sample::select(vec!["start", "end"]), pos(), mode())
            .prop_map(|(c, e, at, m)| format!("clip.trim {c} {e} {}{m}", quote(&at))),
        2 => (clip_ref(), prop::sample::select(vec!["start", "end"]), pos(), mode())
            .prop_map(|(c, e, at, m)| format!("clip.stretch {c} {e} {}{m}", quote(&at))),
        1 => (clip_ref(), prop::sample::select(vec!["2x", "0.5x", "0.99x", "4x", "off", "0x", "-1x", "nanx", "1e9x", "x"]), mode())
            .prop_map(|(c, k, m)| format!("clip.stretch {c} {k}{m}")),
        2 => (clip_ref(), pos(), mode(), lanes()).prop_map(|(c, at, m, l)| format!("clip.move {c} {}{m}{l}", quote(&at))),
        2 => (clip_ref(), pos(), mode()).prop_map(|(c, at, m)| format!("clip.split {c} {}{m}", quote(&at))),
        2 => (clip_ref(), clip_ref(), prop::sample::select(vec!["left", "right", "up"]), 0i64..4, mode(), lanes())
            .prop_map(|(a, b, d, n, m, l)| format!("clip.nudge {a},{b} {d} {n}{m}{l}")),
        1 => (clip_ref(), 0i64..4, lanes()).prop_map(|(c, n, l)| format!("clip.duplicate {c} {n}{l}")),
        2 => (clip_ref(), pos(), mode()).prop_map(|(c, at, m)| format!("clip.loop {c} --to {}{m}", quote(&at))),
        1 => (clip_ref(), prop::sample::select(vec!["2", "4", "1000", "1001", "0", "off", "x", ""]), mode())
            .prop_map(|(c, n, m)| format!("clip.loop {c} {n}{m}")),
        1 => (clip_ref(), mode(), lanes()).prop_map(|(c, m, l)| format!("clip.delete {c}{m}{l}")),
        2 => (clip_ref(), prop::sample::select(vec!["in", "out", "up"]), pos(), prop::sample::select(vec!["", " --shape linear", " --shape convex", " --shape s-curve", " --shape wobbly"]))
            .prop_map(|(c, e, len, sh)| format!("clip.fade {c} {e} {}{sh}", quote(&len))),
        1 => (clip_ref(), number()).prop_map(|(c, v)| format!("clip.gain {c} {}", quote(&v))),
        1 => (clip_ref(), proptest::collection::vec((pos(), number()), 0..5))
            .prop_map(|(c, pts)| {
                let mut s = format!("clip.line {c}");
                for (at, db) in pts {
                    s.push_str(&format!(" {}", quote(&format!("{at}={db}"))));
                }
                s
            }),
        2 => (pos(), prop::sample::select(vec!["", "", " --tracks Kick..Bass", " --tracks Drums", " --tracks nope"]), mode())
            .prop_map(|(at, t, m)| format!("clip.cut {}{t}{m}", quote(&at))),
        3 => (clip_ref(), prop::option::of(clip_ref())).prop_map(|(a, b)| match b {
            Some(b) => format!("clip.join {}", quote(&format!("{a},{b}"))),
            None => format!("clip.join {}", quote(&a)),
        }),
        2 => (1usize..4).prop_map(|n| format!("clip.join Keys#{n}")),
        1 => (clip_ref(), pos(), pos()).prop_map(|(c, a, b)| format!("clip.smooth {c} {} {}", quote(&a), quote(&b))),
        1 => (clip_ref(), pos(), number()).prop_map(|(c, at, v)| format!("clip.patch {c} {}", quote(&format!("{at}={v}")))),
        1 => (clip_ref(), prop::option::of((pos(), pos()))).prop_map(|(c, r)| match r {
            Some((a, b)) => format!("clip.patch {c} off {} {}", quote(&a), quote(&b)),
            None => format!("clip.patch {c} off"),
        }),
        1 => Just("clip.list".to_string()),
    ]
}

/// Tempo and meter changes, and clips that follow them or don't.
fn tempo_command() -> impl Strategy<Value = String> {
    let place = || {
        prop_oneof![
            3 => (1i64..24, 1i64..5).prop_map(|(bar, beat)| format!("{bar}.{beat}")),
            2 => pos(),
        ]
    };
    let change = || {
        prop_oneof![
            3 => (0usize..6).prop_map(|n| format!("#{n}")),
            1 => place(),
            1 => prop::sample::select(vec!["start", "", "x", "#", "#99999999999999999999"]).prop_map(String::from),
        ]
    };
    let bpm = || {
        prop_oneof![
            4 => (10.0f64..1_100.0).prop_map(|v| format!("{v:.2}")),
            1 => number(),
        ]
    };
    let switch = || prop::sample::select(vec!["", " on", " off", " maybe"]);
    prop_oneof![
        5 => (place(), bpm(), any::<bool>()).prop_map(|(at, v, r)| {
            format!("tempo.add {} {}{}", quote(&at), quote(&v), if r { " --ramp" } else { "" })
        }),
        2 => (change(), place()).prop_map(|(c, at)| format!("tempo.move {} {}", quote(&c), quote(&at))),
        1 => change().prop_map(|c| format!("tempo.remove {}", quote(&c))),
        2 => (change(), switch()).prop_map(|(c, on)| format!("tempo.ramp {}{on}", quote(&c))),
        2 => (0i64..20, prop::sample::select(vec!["3/4", "7/8", "6/8", "1/32", "32/1", "4/3", "x"]))
            .prop_map(|(b, m)| format!("meter.add {b} {m}")),
        1 => (0i64..20).prop_map(|b| format!("meter.remove {b}")),
        3 => (clip_ref(), switch()).prop_map(|(c, on)| format!("clip.follow {c}{on}")),
        2 => (20.0f64..400.0).prop_map(|v| format!("song.tempo {v:.1}")),
        1 => Just("tempo.list".to_string()),
    ]
}

/// Sections: few names, so some are there more than once, and places on bars
/// and off them.
fn section_command() -> impl Strategy<Value = String> {
    let place = || {
        prop_oneof![
            6 => (0i64..20).prop_map(|bar| bar.to_string()),
            1 => (1i64..20, 1i64..5).prop_map(|(bar, beat)| format!("{bar}.{beat}")),
            1 => (0i64..80_000).prop_map(|t| format!("{t}t")),
            1 => pos(),
        ]
    };
    let which = || {
        prop_oneof![
            6 => (0usize..5).prop_map(|n| format!("#{n}")),
            2 => prop::sample::select(vec!["A", "b", "", "#", "#99999999999999999999"]).prop_map(String::from),
        ]
    };
    prop_oneof![
        6 => (prop::sample::select(vec!["A", "B", ""]), 1i64..12, 1i64..6)
            .prop_map(|(n, a, long)| format!("section.add {} {a} {}", quote(n), a + long)),
        1 => (name(), place(), place())
            .prop_map(|(n, a, b)| format!("section.add {} {} {}", quote(&n), quote(&a), quote(&b))),
        6 => (which(), place()).prop_map(|(s, at)| format!("section.move {} {}", quote(&s), quote(&at))),
        2 => (which(), which(), any::<bool>()).prop_map(|(s, o, b)| {
            format!("section.move {} --{} {}", quote(&s), if b { "before" } else { "after" }, quote(&o))
        }),
        3 => which().prop_map(|s| format!("section.duplicate {}", quote(&s))),
        2 => which().prop_map(|s| format!("section.delete {}", quote(&s))),
        2 => (name(), place(), 0i64..6)
            .prop_map(|(n, at, bars)| format!("section.insert {} {} {bars}", quote(&n), quote(&at))),
        1 => (which(), place(), place())
            .prop_map(|(s, a, b)| format!("section.resize {} {} {}", quote(&s), quote(&a), quote(&b))),
        1 => (which(), name()).prop_map(|(s, n)| format!("section.rename {} {}", quote(&s), quote(&n))),
        1 => (which(), 0u8..8).prop_map(|(s, c)| format!("section.colour {} {c}", quote(&s))),
        1 => which().prop_map(|s| format!("section.remove {}", quote(&s))),
        1 => Just("section.list".to_string()),
    ]
}

/// Automation: lanes of settings that are there and some that aren't,
/// points in and out of range, and points that don't exist.
fn lane_command() -> impl Strategy<Value = String> {
    let strip = || {
        prop::sample::select(vec![
            "Kick", "Vox", "Bass", "Keys", "Drums", "Gtrs", "master", "nope",
        ])
    };
    let setting = || {
        prop::sample::select(vec![
            "fader",
            "fader",
            "pan",
            "mute",
            "send:Bass",
            "send:Kick",
            "1.gain",
            "1.ratio",
            "1.threshold",
            "2.level",
            "1.blend",
            "2.blend",
            "1.shape",
            "instrument.cutoff",
            "midi1.rate",
            "plugin/1@1/gain",
            "send/3@1",
            "9.x",
            "",
            "wah",
            "1.",
        ])
    };
    let place = || {
        prop_oneof![
            4 => (1i64..20, 1i64..5).prop_map(|(bar, beat)| format!("{bar}.{beat}")),
            2 => pos(),
            1 => (0i64..9_000_000_000).prop_map(|g| format!("{g}g")),
            1 => prop::sample::select(vec!["-5g", "99999999999999999g", "9223372036854775808g", "g"]).prop_map(String::from),
        ]
    };
    let shape = || {
        prop::sample::select(vec![
            "",
            "",
            ":fast",
            ":slow:50",
            ":s-curve:-100",
            ":hold",
            ":stairs",
            ":stairs8:20",
            ":stairs0",
            ":stairs999",
            ":fast3",
            ":wobbly",
            ":fast:nan",
            ":fast:101",
            ":fast:1:1",
        ])
    };
    let which = || prop::sample::select(vec!["#1", "#2", "#1,#3", "all", "#0", "#", "x", ""]);
    prop_oneof![
        8 => (strip(), setting(), proptest::collection::vec((place(), number(), shape()), 1..5)).prop_map(|(t, s, pts)| {
            let pts: Vec<String> = pts.iter().map(|(at, v, sh)| format!("{at}={v}{sh}")).collect();
            format!("auto.draw {t} {} {}", quote(s), quote(&pts.join(",")))
        }),
        3 => (strip(), setting(), place(), place(), place(), number()).prop_map(|(t, s, a, b, at, v)| {
            format!("auto.draw {t} {} {} --from {} --to {}", quote(s), quote(&format!("{at}={v}")), quote(&a), quote(&b))
        }),
        3 => (strip(), setting(), which(), place()).prop_map(|(t, s, w, at)| format!("auto.point {t} {} {} --at {}", quote(s), quote(w), quote(&at))),
        2 => (strip(), setting(), which(), number(), prop::sample::select(vec!["", " --shape stairs3", " --bend -20", " --shape x"]))
            .prop_map(|(t, s, w, v, x)| format!("auto.point {t} {} {} --value {}{x}", quote(s), quote(w), quote(&v))),
        1 => (strip(), setting(), which()).prop_map(|(t, s, w)| format!("auto.point.remove {t} {} {}", quote(s), quote(w))),
        2 => (prop::sample::select(vec!["auto.add", "auto.remove", "auto.on", "auto.points"]), strip(), setting())
            .prop_map(|(c, t, s)| format!("{c} {t} {}", quote(s))),
        1 => (strip(), setting(), place()).prop_map(|(t, s, at)| format!("auto.value {t} {} {}", quote(s), quote(&at))),
        3 => (strip(), setting(), proptest::collection::vec(place(), 1..4))
            .prop_map(|(t, s, at)| format!("auto.split {t} {} {}", quote(s), quote(&at.join(",")))),
        5 => (prop::sample::select(vec!["copy", "move", "duplicate", "cut", "fill"]), strip(), setting(), (place(), place(), place()), prop::option::of(strip()), prop::option::of(setting()), number())
            .prop_map(|(c, t, s, (a, b, at), on, to, v)| {
                let on = on.map_or(String::new(), |o| format!(" --on {o}"));
                let to = to.map_or(String::new(), |o| format!(" --for {}", quote(o)));
                let (value, rest) = match c {
                    "fill" => (format!(" {}", quote(&v)), String::new()),
                    "copy" | "move" => (String::new(), format!(" --at {}{on}{to}", quote(&at))),
                    _ => Default::default(),
                };
                format!("auto.{c} {t} {}{value} --from {} --to {}{rest}", quote(s), quote(&a), quote(&b))
            }),
        2 => (strip(), setting(), which(), prop::sample::select(vec!["--offset 20", "--tilt -40 --scale 50", "--scale -100 --around 0", "--offset 101", "--scale nan"]))
            .prop_map(|(t, s, w, x)| format!("auto.transform {t} {} {} {x}", quote(s), quote(w))),
        // What Backline writes itself, by somebody else.
        3 => (prop::sample::select(vec!["paste", "write"]), strip(), setting(), written(), place()).prop_map(|(c, t, s, w, at)| {
            let at = if c == "paste" { format!(" --at {}", quote(&at)) } else { String::new() };
            format!("auto.{c} {t} {} {}{at}", quote(s), quote(&w))
        }),
        1 => strip().prop_map(|t| format!("auto.list {t}")),
    ]
}

/// Stretches of points as one word, good and bad.
fn written() -> impl Strategy<Value = String> {
    let g = || prop_oneof![5 => 0..40i64 * bl_model::GRAINS_PER_QUARTER, 1 => -9..9i64, 1 => any::<i64>()];
    let part = prop_oneof![
        3 => Just(None),
        1 => (-0.1..1.1f64, -0.1..1.1f64).prop_map(|(a, b)| Some([a, b])),
        1 => Just(Some([f64::NAN, 1.0])),
    ];
    let value = prop_oneof![5 => -80.0..12.0f64, 1 => any::<f64>()];
    let point = (g(), value, 0usize..6, -1.0..1.0f64, any::<u8>(), part).prop_map(
        |(at, value, shape, bend, steps, part)| bl_model::LanePoint {
            at,
            value,
            shape: bl_model::LineShape::ALL[shape],
            bend,
            steps,
            part,
            ..Default::default()
        },
    );
    prop_oneof![
        8 => (g(), proptest::collection::vec(point, 0..90), any::<bool>()).prop_map(|(long, mut points, sort)| {
            if sort {
                points.sort_by_key(|p| p.at);
                points.dedup_by_key(|p| p.at);
            }
            bl_commands::paste_word(long, points)
        }),
        1 => "[A-Za-z0-9+/]{0,40}",
    ]
}

/// The time selection's commands, over tracks, runs of tracks and stacks.
fn range_command() -> impl Strategy<Value = String> {
    (
        prop::sample::select(vec!["split", "delete", "duplicate"]),
        prop_oneof![4 => pos(), 1 => prop::sample::select(vec!["1.1", "2.3", "0.0", "9.9"]).prop_map(String::from)],
        pos(),
        prop::sample::select(vec![
            "", "", " --tracks all", " --tracks Kick..Bass", " --tracks Bass..Drums",
            " --tracks Drums", " --tracks Kick,Keys", " --tracks ..", " --tracks nope..Kick",
            " --tracks ,", " --tracks Kick..Bass..Vox",
        ]),
        lanes(),
    )
        .prop_map(|(verb, a, b, t, l)| format!("range.{verb} --from {} --to {}{t}{l}", quote(&a), quote(&b)))
}

/// Comping: takes that are there and some that aren't.
fn comp_command() -> impl Strategy<Value = String> {
    let track = || prop::sample::select(vec!["Kick", "Snare", "Vox", "Bass", "Keys", "nope"]);
    let take = || {
        prop::sample::select(vec![
            "#1",
            "#1",
            "#2",
            "#3",
            "#5",
            "#0",
            "#",
            "\"Take, pass 0\"",
            "Before",
            "\"Comp 1\"",
            "x",
        ])
    };
    prop_oneof![
        6 => (track(), take(), pos(), pos())
            .prop_map(|(n, t, a, b)| format!("comp.promote {n} {t} --from {} --to {}", quote(&a), quote(&b))),
        2 => (track(), take()).prop_map(|(n, t)| format!("comp.promote {n} {t}")),
        3 => (track(), take()).prop_map(|(n, t)| format!("comp.swap {n} {t}")),
        1 => (prop::sample::select(vec!["comp.new", "comp.keep", "takes"]), track()).prop_map(|(c, n)| format!("{c} {n}")),
        1 => (track(), take(), name()).prop_map(|(n, t, w)| format!("take.rename {n} {t} {}", quote(&w))),
        1 => (track(), take(), prop::sample::select(vec!["green", "0", "6", "7", "pink"]))
            .prop_map(|(n, t, c)| format!("take.colour {n} {t} {c}")),
        2 => (clip_ref(), prop::sample::select(vec!["start", "end", "middle"]), pos(), prop::sample::select(vec!["", " --shape linear", " --shape no"]))
            .prop_map(|(c, e, n, s)| format!("clip.crossfade {c} {e} {}{s}", quote(&n))),
    ]
}

/// The cycle, the punch range, the rolls and the takes.
fn taking_command() -> impl Strategy<Value = String> {
    let place = || {
        prop_oneof![
            4 => pos(),
            2 => (0i64..40, 0i64..6).prop_map(|(b, q)| format!("{b}.{q}")),
        ]
    };
    let bars = prop::sample::select(vec!["0", "1", "2", "16", "17", "-1", "1.5", "nan", "x"]);
    prop_oneof![
        4 => (prop::sample::select(vec!["cycle.set", "punch.set"]), place(), place())
            .prop_map(|(c, a, b)| format!("{c} --from {} --to {}", quote(&a), quote(&b))),
        3 => prop::sample::select(vec!["cycle", "cycle on", "cycle off", "punch", "punch on", "punch off",
            "cycle.clear", "punch.clear", "cycle maybe", "punch.set", "cycle.set --from 1.1"]).prop_map(String::from),
        2 => (prop::sample::select(vec!["preroll", "postroll"]), bars).prop_map(|(c, n)| format!("{c} {n}")),
        1 => name().prop_map(|n| format!("takes {}", quote(&n))),
        8 => comp_command(),
    ]
}

/// A recording on a track: which one, where, how many passes of what length,
/// the latency before the first, and which plays.
type Recorded = (usize, i64, usize, i64, i64, usize);

fn recorded() -> impl Strategy<Value = Recorded> {
    let place = prop_oneof![4 => 0i64..2_000_000, 1 => prop::sample::select(vec![-5, i64::MAX, 0])];
    let length = prop_oneof![4 => 1i64..400_000, 1 => prop::sample::select(vec![0, -1, i64::MAX])];
    (0usize..8, place, 0usize..5, length, 0i64..5_000, 0usize..6)
}

fn record(p: &mut Project, (track, at, passes, length, lead, play): &Recorded) {
    let song = p.snapshot();
    let all = song.walk();
    let Some((_, n)) = all.get(track % all.len().max(1)) else {
        return;
    };
    let take = |k: usize| NewTake {
        name: format!("Take, pass {k}"),
        pass: k as u32 + 1,
        parts: vec![TakePart {
            clip: Clip {
                asset: "sha256-of-a-recording".into(),
                start: *at,
                length: *length,
                offset: lead.saturating_add((k as i64).saturating_mul(*length)),
                ..Default::default()
            },
            lead: (k as i64).saturating_mul(*length),
        }],
    };
    let new = Recordings {
        takes: (0..*passes).map(take).collect(),
        play: *play,
        covered_name: "Before".into(),
        made_at: None,
    };
    // In, or refused whole.
    if p.add_recordings(n.id, &new).is_err() {
        assert_eq!(p.snapshot(), song);
    }
}

/// Alternates are of a song in a folder; here they're all refused, whatever
/// the words are, and nothing changes. tests/alternates.rs has those that work.
fn alternate_command() -> impl Strategy<Value = String> {
    let verb = prop::sample::select(vec![
        "alt.new",
        "alt.switch",
        "alt",
        "alt.rename",
        "alt.remove",
        "alt.list",
        "sketch",
        "sketch.keep",
        "sketch.drop",
    ]);
    let end = prop::sample::select(vec!["", " --from x", " --as Kick", " extra", " \"open"]);
    (verb, name(), end).prop_map(|(v, n, e)| format!("{v} {}{e}", quote(&n)))
}

fn command() -> impl Strategy<Value = String> {
    let kind = prop::sample::select(vec![
        "audio",
        "instrument",
        "aux",
        "vca",
        "stack",
        "folder",
        "kazoo",
    ]);
    prop_oneof![
        1 => alternate_command(),
        6 => (kind, name(), proptest::option::of(prop::sample::select(vec!["Drums", "Gtrs", "Keys", "Kick"]).prop_map(String::from)))
            .prop_map(|(k, n, p)| match p {
                Some(p) => format!("track.add {k} {} --in {}", quote(&n), quote(&p)),
                None => format!("track.add {k} {}", quote(&n)),
            }),
        3 => (name(), number()).prop_map(|(n, v)| format!("fader.set {} {}", quote(&n), quote(&v))),
        2 => (name(), number()).prop_map(|(n, v)| format!("pan.set {} {}", quote(&n), quote(&v))),
        2 => (name(), prop::sample::select(vec!["", " on", " off", " maybe"])).prop_map(|(n, s)| format!("mute {}{s}", quote(&n))),
        1 => (name(), prop::sample::select(vec!["", " on", " off"])).prop_map(|(n, s)| format!("solo {}{s}", quote(&n))),
        1 => (name(), prop::sample::select(vec!["", " on", " off", " both"])).prop_map(|(n, s)| format!("mono {}{s}", quote(&n))),
        1 => (name(), prop::sample::select(vec!["none", "1", "3-4", "2-3", "0", "999"])).prop_map(|(n, i)| format!("track.input {} {i}", quote(&n))),
        1 => (name(), name()).prop_map(|(n, b)| format!("track.output {} {}", quote(&n), quote(&b))),
        1 => name().prop_map(|n| format!("track.output {} main", quote(&n))),
        2 => (name(), name(), prop::sample::select(vec!["", " -12", " 99", " -inf", " nan", " 0 --pre"])).prop_map(|(n, b, l)| format!("send.set {} {}{l}", quote(&n), quote(&b))),
        1 => (name(), name(), prop::sample::select(vec!["", " on", " off", " maybe"])).prop_map(|(n, b, w)| format!("send.on {} {}{w}", quote(&n), quote(&b))),
        1 => (name(), name()).prop_map(|(n, b)| format!("send.remove {} {}", quote(&n), quote(&b))),
        3 => (name(), prop::sample::select(vec!["compressor", "Limiter", "tone", "noise", "utility", "gate", "fuzzbox", ""]), prop::sample::select(vec!["", " 1", " 3", " 13", " 0", " x"])).prop_map(|(n, k, at)| format!("insert.add {} {}{at}", quote(&n), quote(k))),
        1 => (name(), prop::sample::select(vec!["1", "2", "12", "0", "x"])).prop_map(|(n, i)| format!("insert.remove {} {i}", quote(&n))),
        1 => (name(), prop::sample::select(vec!["1 2", "2 1", "1 12", "5 0"])).prop_map(|(n, m)| format!("insert.move {} {m}", quote(&n))),
        1 => (name(), name(), prop::sample::select(vec!["1", "2 1", "1 12", "5 0"])).prop_map(|(n, to, m)| format!("insert.copy {} {m} --to {}", quote(&n), quote(&to))),
        1 => (name(), prop::sample::select(vec!["1", "1 on", "2 off", "9 maybe"])).prop_map(|(n, b)| format!("insert.bypass {} {b}", quote(&n))),
        2 => (name(), prop::sample::select(vec!["1 ratio 8", "1 threshold -999", "1 colour pink", "1 on off", "2 level nan", "1 nope 1", "1 shape sweep", "1 ceiling 1e30"])).prop_map(|(n, x)| format!("insert.set {} {x}", quote(&n))),
        4 => (prop::sample::select(vec!["Kick 1", "Vox 1", "Bass 2", "master 1", "Keys instrument", "Keys inst", "Vox instrument", "Kick 13", "Kick x", ""]), prop::sample::select(vec![
            "add", "add", "add", "remove", "on", "set", "set", "target", "target", "list",
        ]), prop::sample::select(vec![
            "lfo gain", "lfo blend 40", "1 blend -100", "lfo cutoff -80", "envelope level 1e30", "follower threshold nan", "lfo swap", "lfo", "wobble", "1", "2", "5", "0",
            "1 on", "1 off", "1 rate 1e30", "1 shape random", "1 length bar", "1 trigger notes", "1 attack nan", "1 gain 50", "1 gain -999", "1 cutoff off", "1 level 20%", "2 ratio x",
        ])).prop_map(|(at, verb, rest)| format!("mod.{verb} {at} {rest}")),
        2 => (name(), prop::sample::select(vec!["1 50", "1 0", "2 100", "1 33.3%", "1 -5", "1 1e30", "1 nan", "13 50", "1 half"])).prop_map(|(n, x)| format!("insert.mix {} {x}", quote(&n))),
        1 => (name(), prop::sample::select(vec!["1", "1 on", "2 off", "13 on", "1 sideways"])).prop_map(|(n, x)| format!("insert.match {} {x}", quote(&n))),
        1 => (name(), prop::sample::select(vec!["1", "1 on", "3 off", "0"])).prop_map(|(n, x)| format!("insert.delta {} {x}", quote(&n))),
        1 => (name(), prop::sample::select(vec!["on", "off", "maybe"])).prop_map(|(n, x)| format!("strip.match {} {x}", quote(&n))),
        2 => (prop_oneof![name(), Just("master".to_string())], prop::sample::select(vec!["vocal", "loud", "master", "stripline", "empty", "Drum Bus", "nope", ""])).prop_map(|(n, p)| format!("strip.apply {} {}", quote(&n), quote(p))),
        1 => (prop::sample::select(vec!["audio", "aux", "stack", "vca", "x"]), prop::sample::select(vec!["vocal", "none", "nope"])).prop_map(|(k, p)| format!("strip.default {k} {p}")),
        1 => prop::sample::select(vec!["insert.add master limiter", "insert.add master multiband 1", "insert.bypass master 1", "insert.set master 1 ceiling -3", "insert.remove master 1", "insert.move master 1 2", "master.target -14", "master.target -99", "master.target nan", "master.target x"]).prop_map(String::from),
        1 => prop::sample::select(vec!["master.mono", "master.mono on", "master.mono off", "master.mono sideways", "master.fader -6", "master.fader -inf", "master.fader NaN", "master.fader 1e308"]).prop_map(String::from),
        2 => (name(), name()).prop_map(|(a, b)| format!("track.rename {} {}", quote(&a), quote(&b))),
        2 => (name(), proptest::option::of(name()), proptest::option::of(0usize..6))
            .prop_map(|(n, into, at)| {
                let mut s = format!("track.move {}", quote(&n));
                match into {
                    Some(p) => s.push_str(&format!(" --in {}", quote(&p))),
                    None => s.push_str(" --top"),
                }
                if let Some(i) = at {
                    s.push_str(&format!(" --at {i}"));
                }
                s
            }),
        1 => name().prop_map(|n| format!("track.delete {}", quote(&n))),
        1 => name().prop_map(|n| format!("track.duplicate {}", quote(&n))),
        2 => (name(), prop::sample::select(vec!["", " on", " off", " maybe"])).prop_map(|(n, w)| format!("track.hide {}{w}", quote(&n))),
        1 => name().prop_map(|n| format!("track.unfreeze {}", quote(&n))),
        4 => print_command(),
        1 => number().prop_map(|v| format!("song.tempo {}", quote(&v))),
        1 => name().prop_map(|n| format!("song.title {}", quote(&n))),
        1 => name().prop_map(|n| format!("version.save {}", quote(&n))),
        1 => name().prop_map(|n| format!("version.restore {}", quote(&n))),
        1 => prop::sample::select(vec!["4/4", "6/8", "7/8", "0/4", "33/4", "4/3", "x"]).prop_map(|m| format!("song.meter {m}")),
        1 => prop::sample::select(vec!["E minor", "Bb", "F#m", "none", "H", "C dorian", ""]).prop_map(|k| format!("song.key {}", quote(k))),
        1 => prop::sample::select(vec!["off", "recording", "always", "loud"]).prop_map(|c| format!("click {c}")),
        1 => number().prop_map(|v| format!("click.level {}", quote(&v))),
        1 => prop::sample::select(vec!["0", "1", "2", "3", "5", "-1", "1.5", "x"]).prop_map(|n| format!("countin {n}")),
        2 => (name(), prop::sample::select(vec!["", " on", " off"])).prop_map(|(n, s)| format!("arm {}{s}", quote(&n))),
        2 => (name(), prop::sample::select(vec!["", " on", " off"])).prop_map(|(n, s)| format!("monitor {}{s}", quote(&n))),
        8 => clip_command(),
        5 => lane_command(),
        5 => tempo_command(),
        5 => section_command(),
        3 => range_command(),
        2 => taking_command(),
        1 => prop::sample::select(vec!["transport.play", "transport.record", "transport.goto 5.1", "transport.goto x", "select.range 0 1s", "select.clear"]).prop_map(String::from),
        2 => Just("undo".to_string()),
        1 => Just("redo".to_string()),
        1 => prop::sample::select(vec!["tracks", "info", "help", "version.list", "version.list --changes", "compare Kick", "compare Vox Kick", "compare now version:Bass", "compare alt:", "compare \"\"", "help fader", "save", "assets.check"]).prop_map(String::from),
        // Garbage: random text, unbalanced quotes, stray flags.
        2 => ".{0,40}",
        1 => "[a-z.]{1,12}( [\"a-z0-9 -]{0,10}){0,4}",
    ]
}

fn lanes_sane(lanes: &[bl_model::Lane]) -> Result<(), TestCaseError> {
    prop_assert!(lanes.windows(2).all(|w| w[0].target < w[1].target));
    for l in lanes {
        prop_assert!(l.points.len() <= bl_model::MAX_LANE_POINTS);
        prop_assert!(l.points.windows(2).all(|w| w[0].at < w[1].at));
        for p in l.points.iter() {
            prop_assert!((0..=bl_model::MAX_LANE_PLACE).contains(&p.at));
            prop_assert!(p.value.is_finite() && (-1.0..=1.0).contains(&p.bend));
            prop_assert!(p.steps <= bl_model::MAX_STAIRS);
            prop_assert!(p.part.is_none_or(|[a, b]| 0.0 <= a && a < b && b <= 1.0));
        }
    }
    Ok(())
}

fn assert_sane(s: &ProjectSnapshot) -> Result<(), TestCaseError> {
    prop_assert!((limits::TEMPO_MIN..=limits::TEMPO_MAX).contains(&s.tempo.start_bpm()));
    let st = &s.settings;
    prop_assert!(
        (1..=32).contains(&st.meter.beats) && [1, 2, 4, 8, 16, 32].contains(&st.meter.unit)
    );
    prop_assert!(st.key.is_none_or(|k| k.tonic < 12));
    prop_assert!((-60.0..=6.0).contains(&st.click_level_db) && st.count_in_bars <= 2);
    for r in st.cycle.iter().chain(&st.punch) {
        prop_assert!(0 <= r.from && r.from < r.to, "{r:?}");
        let (a, b) = r.samples(&s.tempo);
        prop_assert!(0 <= a && a <= b, "{r:?}");
    }
    let most = bl_model::ROLL_MAX_BARS;
    prop_assert!(st.pre_roll_bars <= most && st.post_roll_bars <= most);
    // Whatever's set, Record has a plan that makes sense or says why not.
    match bl_commands::plan_recording(s, 1_000_000, 512) {
        Ok(p) => {
            prop_assert!(0 <= p.start && p.start <= p.from, "{p:?}");
            prop_assert!(p.to.is_none_or(|to| to > p.from), "{p:?}");
            prop_assert!(p.stop.is_none_or(|s| Some(s) >= p.to), "{p:?}");
            prop_assert!(
                p.cycle.is_none_or(|(a, b)| a <= p.from && Some(b) >= p.to),
                "{p:?}"
            );
        }
        Err(why) => prop_assert!(!why.is_empty()),
    }
    let tempos = s.tempo.tempos();
    prop_assert!(tempos.len() <= bl_model::MAX_CHANGES && tempos[0].at == 0);
    prop_assert!(tempos.windows(2).all(|w| w[0].at < w[1].at));
    prop_assert!(tempos
        .iter()
        .all(|t| (limits::TEMPO_MIN..=limits::TEMPO_MAX).contains(&t.bpm)));
    prop_assert!(s.tempo.meters().windows(2).all(|w| w[0].bar < w[1].bar));
    prop_assert!(s.sections.len() <= bl_model::MAX_SECTIONS);
    prop_assert!(s.sections.windows(2).all(|w| w[0].to <= w[1].from));
    prop_assert!(s.sections.iter().all(|x| 0 <= x.from && x.from < x.to));
    lanes_sane(&s.master_lanes)?;
    for (depth, n) in s.walk() {
        lanes_sane(&n.lanes)?;
        prop_assert!(depth < limits::MAX_DEPTH);
        prop_assert!((limits::FADER_MIN_DB..=limits::FADER_MAX_DB).contains(&n.fader_db));
        prop_assert!((-1.0..=1.0).contains(&n.pan));
        prop_assert!(n.inserts.len() <= bl_model::MAX_INSERTS);
        for ins in n.inserts.iter().chain(&n.instrument) {
            // Modulators stay within their caps, their own settings in
            // range, and move only knobs the plugin has.
            prop_assert!(ins.modulators.len() <= bl_model::MAX_MODULATORS);
            let spec = bl_dsp::spec(&ins.kind).or_else(|| bl_dsp::instrument_spec(&ins.kind));
            for m in &ins.modulators {
                prop_assert!(m.targets.len() <= bl_model::MAX_MOD_TARGETS);
                for (id, d) in &m.targets {
                    let p = spec.and_then(|s| s.param(id));
                    let blend = id == bl_dsp::BLEND.id;
                    let moves = blend || p.is_some_and(|(_, p)| p.can_modulate());
                    prop_assert!(moves, "{id}");
                    prop_assert!((-1.0..=1.0).contains(d));
                }
                let own = bl_dsp::modulator_spec(&m.kind);
                prop_assert!(own.is_some());
                for (id, v) in &m.params {
                    let p = own.and_then(|s| s.param(id));
                    prop_assert!(p.is_some_and(|(_, p)| f64::from(p.clamp(*v as f32)) == *v));
                }
            }
        }
        for ins in &n.inserts {
            prop_assert!((0.0..=100.0).contains(&ins.mix), "blend {}", ins.mix);
            // Every built-in setting stays in its range.
            if let Some(spec) = bl_dsp::spec(&ins.kind) {
                for (k, v) in &ins.params {
                    if let Some((_, p)) = spec.param(k) {
                        prop_assert!(
                            (p.min as f64..=p.max as f64).contains(v),
                            "{}.{k} = {v}",
                            ins.kind
                        );
                    }
                }
            }
        }
        prop_assert!(
            n.instrument.is_none() || n.kind == bl_model::NodeKind::InstrumentTrack,
            "an instrument off an instrument track"
        );
        if let Some(ins) = &n.instrument {
            if let Some(spec) = bl_dsp::instrument_spec(&ins.kind) {
                for (k, v) in &ins.params {
                    if let Some((_, p)) = spec.param(k) {
                        prop_assert!(
                            (p.min as f64..=p.max as f64).contains(v),
                            "{}.{k} = {v}",
                            ins.kind
                        );
                    }
                }
            }
        }
        prop_assert!(n.name.chars().count() <= limits::NAME_MAX_CHARS);
        prop_assert!(n.kind.is_scope() || n.children.is_empty());
        prop_assert!(!n.armed || n.kind.holds_clips(), "a stack is armed");
        prop_assert!(
            n.kind.holds_clips() || n.clips.is_empty(),
            "a stack holds clips"
        );
        prop_assert!(n.takes.len() <= bl_model::MAX_TAKES);
        prop_assert!(n.takes.is_empty() || n.kind == bl_model::NodeKind::AudioTrack);
        let mut takes = std::collections::HashSet::new();
        prop_assert!(n.takes.iter().all(|t| takes.insert(t.id.clone())));
        let mut ids = std::collections::HashSet::new();
        for c in n.every_clip() {
            prop_assert!(
                c.length > 0 && c.start >= 0 && c.offset >= 0,
                "clip out of range: {:?}",
                c
            );
            prop_assert!(c.gain_db.abs() <= limits::CLIP_GAIN_MAX_DB);
            prop_assert!(c.fade_in.length >= 0 && c.fade_out.length >= 0);
            let (fi, fo) = c.fade_lengths();
            prop_assert!(fi + fo <= c.length);
            prop_assert!(
                c.gain_points.windows(2).all(|w| w[0].at < w[1].at),
                "gain points out of order"
            );
            prop_assert!(ids.insert(c.id.clone()), "two clips share an id");
            prop_assert!(
                c.notes.is_empty() || n.kind == bl_model::NodeKind::InstrumentTrack,
                "notes in an audio clip"
            );
            prop_assert!(c.notes.len() <= bl_model::MAX_NOTES_PER_CLIP);
            let mut note_ids = std::collections::HashSet::new();
            for w in c.notes.windows(2) {
                prop_assert!(
                    (w[0].start, w[0].pitch) <= (w[1].start, w[1].pitch),
                    "notes out of order"
                );
            }
            for note in &c.notes {
                prop_assert!(note.pitch <= 127 && (1..=127).contains(&note.velocity));
                prop_assert!(
                    note.start >= 0 && note.length >= 1 && note.end() <= bl_model::MAX_TICK
                );
                prop_assert!(note_ids.insert(note.id.clone()), "two notes share an id");
            }
        }
    }
    Ok(())
}

/// Found by the nightly: a stretch that changed nothing wasn't logged, but
/// wrote the clip again, and what came after it got other ids.
#[test]
fn a_command_that_changes_nothing_writes_nothing() {
    let mut p = Project::new(Some(1)).unwrap();
    for line in [
        "track.add audio Bass",
        "clip.add Bass take 0s 2.088s",
        "song.tempo 20",
    ] {
        assert!(run(&mut p, line, &CTX).unwrap().changed);
    }
    let was = p.save().unwrap();
    let out = run(&mut p, "clip.stretch Bass#1 off", &CTX).unwrap();
    assert!(!out.changed);
    assert_eq!(p.save().unwrap(), was);
}

proptest! {
    // 64 sequences per push; `PROPTEST_CASES` raises it (nightly).
    #![proptest_config(ProptestConfig::with_cases(
        std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64)
    ))]

    #[test]
    fn random_command_sequences_keep_the_song_sound(lines in proptest::collection::vec(command(), 1..60)) {
        let mut p = Project::new(Some(1)).unwrap();
        let mut log = CommandLog::default();
        // Start from a small band so most commands have something to act on.
        let setup = [
            "track.add stack Drums",
            "track.add folder Gtrs",
            "track.add audio Kick --in Drums",
            "track.add audio Snare --in Drums",
            "track.add audio Vox --in Gtrs",
            "track.add audio Bass",
            "track.add instrument Keys",
            "clip.new Keys 0 4s",
        ];
        for line in setup.iter().copied().chain(lines.iter().map(String::as_str)) {
            planned(&p, line)?;
            // Ok or a readable error; never a panic.
            if let Err(e) = log.run(&mut p, line, &CTX) {
                prop_assert!(!e.to_string().is_empty());
            }
            assert_sane(&p.snapshot())?;
        }
        let end = p.snapshot();
        if std::env::var_os("BL_FUZZ_STATS").is_some() {
            eprintln!("stats: {} lines, {} changed, {} nodes", lines.len(), log.lines().len(), end.walk().len());
        }
        let reloaded = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        prop_assert_eq!(reloaded.snapshot(), end.clone());

        let mut q = Project::new(Some(1)).unwrap();
        let replayed = CommandLog::replay(&mut q, &log.to_text(), &CTX);
        prop_assert!(replayed.is_ok(), "replay failed: {:?}\nlog:\n{}", replayed, log.to_text());
        prop_assert_eq!(q.snapshot(), end);
    }

    #[test]
    fn recordings_between_random_commands_keep_the_song_sound(
        steps in proptest::collection::vec(prop_oneof![2 => command().prop_map(Ok), 1 => recorded().prop_map(Err)], 1..40)
    ) {
        let mut p = Project::new(Some(1)).unwrap();
        for line in ["track.add stack Drums", "track.add audio Kick --in Drums", "track.add audio Vox", "track.add instrument Keys", "track.add audio Bass"] {
            run(&mut p, line, &CTX).unwrap();
        }
        for s in &steps {
            match s {
                Ok(line) => { let _ = run(&mut p, line, &CTX); }
                Err(r) => record(&mut p, r),
            }
            assert_sane(&p.snapshot())?;
        }
        let end = p.snapshot();
        let mut again = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        prop_assert_eq!(again.snapshot(), end);
        // And back to the start and here again, a step at a time.
        while p.undo().unwrap() { assert_sane(&p.snapshot())?; }
        let _ = again.undo();
    }

    /// Two songs that went different ways from one: what Compare lists is
    /// what it takes to get from either to the other.
    #[test]
    fn what_compare_lists_makes_one_song_the_other(
        first in proptest::collection::vec(command(), 0..25),
        a in proptest::collection::vec(command(), 0..15),
        b in proptest::collection::vec(command(), 0..25),
        takes in proptest::collection::vec(recorded(), 0..4),
    ) {
        let mut p = Project::new(Some(1)).unwrap();
        for line in ["track.add stack Drums", "track.add folder Gtrs", "track.add audio Kick --in Drums", "track.add audio Snare --in Drums", "track.add audio Vox --in Gtrs", "track.add audio Bass", "track.add instrument Keys", "clip.new Keys 0 4s", "clip.add Kick take 0 3s", "clip.add Vox take 1s 5s"] {
            run(&mut p, line, &CTX).unwrap();
        }
        for line in &first { let _ = run(&mut p, line, &CTX); }
        for t in &takes { record(&mut p, t); }
        let was = p.snapshot();
        let same = bl_model::compare(&was, &was);
        prop_assert!(same.is_empty() && same.quiet.is_empty(), "{same:?}");
        let mut other = Project::load(&p.save().unwrap(), Some(2)).unwrap();
        for line in &a { let _ = run(&mut p, line, &CTX); }
        for line in &b { let _ = run(&mut other, line, &CTX); }
        let (p, other) = (p.snapshot(), other.snapshot());
        for (x, y) in [(&was, &p), (&was, &other), (&p, &other)] {
            let held = common::holds(x, y);
            prop_assert!(held.is_ok(), "{}", held.unwrap_err());
        }
    }

    #[test]
    fn any_text_at_all_is_an_answer_or_an_error(line in ".{0,200}") {
        let mut p = Project::new(Some(1)).unwrap();
        let _ = run(&mut p, &line, &CTX);
        let _ = run(&mut p, &format!("track.add audio {line}"), &CTX);
    }
}

/// A part to bring: whatever's called one thing in either song.
fn part_command() -> impl Strategy<Value = String> {
    let place =
        || prop_oneof![4 => pos(), 2 => (1i64..12, 1i64..5).prop_map(|(b, q)| format!("{b}.{q}"))];
    let track = || {
        prop::sample::select(vec![
            "Kick", "Snare", "Bass", "Vox", "Drums", "Gtrs", "Keys", "nope",
        ])
    };
    let section = prop_oneof![3 => (1usize..5).prop_map(|n| format!("#{n}")), 1 => prop::sample::select(vec!["A", "B", ""]).prop_map(String::from)];
    let at = proptest::option::of(1i64..14);
    prop_oneof![
        3 => track().prop_map(|t| format!("bring there --track {t}")),
        3 => (section, at).prop_map(|(s, at)| {
            let at = at.map_or(String::new(), |b| format!(" --at {b}"));
            format!("bring there --section {}{at}", quote(&s))
        }),
        4 => (place(), place(), prop::sample::select(vec!["", " --tracks all", " --tracks Vox", " --tracks Drums", " --tracks Kick..Keys"]))
            .prop_map(|(a, b, t)| format!("bring there --from {} --to {}{t}", quote(&a), quote(&b))),
    ]
}

/// Which samples of which files a track has, on its playlist or in a take:
/// what must never get less.
type Has = std::collections::HashMap<(bl_model::NodeId, String), Vec<(i64, i64)>>;

fn has(s: &ProjectSnapshot) -> Has {
    let mut all = Has::new();
    for (_, n) in s.walk() {
        for c in n.every_clip().filter(|c| !c.is_midi() && !c.is_looped()) {
            let at = (c.offset, c.offset.saturating_add(c.length));
            all.entry((n.id, c.asset.clone())).or_default().push(at);
        }
    }
    for l in all.values_mut() {
        l.sort_unstable();
        let mut one: Vec<(i64, i64)> = Vec::new();
        for (a, b) in l.drain(..) {
            match one.last_mut() {
                // Cuts between samples meet to within a splinter.
                Some(last) if a <= last.1 + 100 => last.1 = last.1.max(b),
                _ => one.push((a, b)),
            }
        }
        *l = one;
    }
    all
}

/// What a stretch of a track plays: which part of which file, how loud.
fn plays(
    s: &ProjectSnapshot,
    n: &bl_model::NodeSnapshot,
    (from, to): (i64, i64),
) -> Vec<(i64, i64, String, i64, i64)> {
    let clips: Vec<Clip> = n
        .clips
        .iter()
        .filter(|c| !c.muted && !c.is_midi())
        .cloned()
        .collect();
    let layout = bl_model::layout(&clips, s.sample_rate);
    let mut out: Vec<(i64, i64, String, i64, i64)> = Vec::new();
    for p in &layout.pieces {
        let (a, b) = (p.start.max(from), p.end.min(to));
        let Some(c) = clips.iter().find(|c| c.id == p.clip) else {
            continue;
        };
        if b - a <= 100 {
            continue; // a splinter
        }
        let one = (
            a,
            b,
            c.asset.clone(),
            c.start - c.offset,
            (c.gain_db * 100.0).round() as i64,
        );
        match out.last_mut() {
            Some(l) if a - l.1 <= 100 && (&l.2, l.3, l.4) == (&one.2, one.3, one.4) => l.1 = b,
            _ => out.push(one),
        }
    }
    out
}

fn near(a: &[(i64, i64, String, i64, i64)], b: &[(i64, i64, String, i64, i64)]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            (x.0 - y.0).abs() <= 100
                && (x.1 - y.1).abs() <= 100
                && x.2 == y.2
                && (x.3 - y.3).abs() <= 2
                && x.4 == y.4
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(
        std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64)
    ))]

    /// Two Alternates that went their own ways, and parts of one brought into
    /// the other: it's sane, one Undo takes it back whole, a stretch plays
    /// what it does there, and nothing this song had is gone.
    #[test]
    fn random_brings_never_lose_anything(
        base in proptest::collection::vec(command(), 4..40),
        clips in proptest::collection::vec(clip_command(), 4..20),
        ours in proptest::collection::vec(command(), 0..25),
        theirs in proptest::collection::vec(command(), 0..25),
        brings in proptest::collection::vec(part_command(), 1..6),
        files in proptest::collection::vec((0usize..3, 0i64..900_000, 2_000i64..400_000, 0i64..90_000, any::<bool>()), 3..14),
    ) {
        let mut p = Project::new(Some(7)).unwrap();
        for line in ["track.add stack Drums", "track.add audio Kick --in Drums", "track.add audio Vox", "track.add audio Bass", "track.add instrument Keys", "section.add A 1 3", "section.add B 3 6"] {
            run(&mut p, line, &CTX).unwrap();
        }
        // Some recordings from before the fork, some only on one side.
        let put = |p: &mut Project, which: bool| {
            for (k, (track, start, length, offset, early)) in files.iter().enumerate() {
                let name = ["Kick", "Vox", "Bass"][*track];
                let s = p.snapshot();
                let there = s.walk().into_iter().find(|(_, n)| n.name == name).map(|(_, n)| n.id);
                if let Some(id) = there.filter(|_| *early == which) {
                    let c = Clip { asset: format!("file{}", k % 5), start: *start, length: *length, offset: *offset, ..Clip::default() };
                    let _ = p.add_clip(id, &c);
                }
            }
        };
        put(&mut p, true);
        for line in base.iter().chain(&clips) {
            let _ = run(&mut p, line, &CTX);
        }
        // Theirs is a Version here, which reads as an Alternate does.
        let fork = p.save_version("fork", 1).unwrap();
        put(&mut p, false);
        for line in &theirs {
            if !line.starts_with("version.") && !line.starts_with("undo") {
                let _ = run(&mut p, line, &CTX);
            }
        }
        p.save_version("there", i64::MAX - 1).unwrap();
        p.restore_version(&fork.id, 3).unwrap();
        for line in &ours {
            if !line.starts_with("version.") && !line.starts_with("undo") {
                let _ = run(&mut p, line, &CTX);
            }
        }
        let there = p.versions().into_iter().find(|v| v.name == "there").unwrap();
        let there = p.snapshot_at(&there.id).unwrap();
        for line in &brings {
            let was = p.snapshot();
            let versions = p.versions().len();
            let Ok(done) = run(&mut p, line, &CTX) else {
                prop_assert_eq!(&p.snapshot(), &was, "refused, yet changed: {}", line);
                prop_assert_eq!(p.versions().len(), versions);
                continue;
            };
            let now = p.snapshot();
            assert_sane(&now)?;
            if std::env::var_os("BL_FUZZ_STATS").is_some() {
                eprintln!("stats: {} {}", done.changed, done.message);
            }
            if !done.changed {
                prop_assert_eq!(&now, &was, "{}", line);
                continue;
            }
            // No track, bus or section went.
            for (_, n) in was.walk() {
                prop_assert!(now.find(n.id).is_some(), "{}: {} is gone", line, n.name);
            }
            for x in was.sections.iter() {
                prop_assert!(now.sections.iter().any(|y| y.id == x.id), "{}", line);
            }
            // No id twice.
            let mut ids = std::collections::HashSet::new();
            for (_, n) in now.walk() {
                for c in n.clips.iter() {
                    prop_assert!(ids.insert(c.id.clone()), "{}: {} is there twice", line, c.id);
                }
            }
            // Shorter sections cut bars out; the Version has those.
            let end = |s: &ProjectSnapshot| s.sections.iter().map(|x| x.to - x.from).sum::<i64>();
            if was.tempo.one_tempo() && end(&now) >= end(&was) {
                let after = has(&now);
                for (k, l) in has(&was) {
                    let have = after.get(&k);
                    for (a, b) in l {
                        let kept = have.is_some_and(|h| h.iter().any(|x| x.0 <= a + 100 && x.1 >= b - 100));
                        prop_assert!(kept, "{}: {:?} {}..{} is gone, there's {:?}", line, k, a, b, have);
                    }
                }
            }
            // What was asked for is what's there.
            if line.contains("--track ") && was.tempo.tempos() == there.tempo.tempos() {
                let kin = bl_model::Kin::of(&now, &there);
                let name = line.rsplit(' ').next().unwrap();
                if let Some((_, n)) = there.walk().into_iter().find(|(_, n)| n.name == name) {
                    if n.kind == bl_model::NodeKind::AudioTrack {
                        if let Some(here) = kin.here(n.id).and_then(|id| now.find(id)) {
                            let all = (0, i64::MAX);
                            let (x, y) = (plays(&now, here, all), plays(&there, n, all));
                            prop_assert!(near(&x, &y), "{}:\n{:?}\n{:?}", line, x, y);
                        }
                    }
                }
            }
            // Again there's nothing to do.
            // Unless a run of tracks has one more in it now.
            let wider = line.contains("..") && done.message.contains("new here");
            if !line.contains("--at") && !wider && !done.message.contains("left out") {
                let again = run(&mut p, line, &CTX).unwrap();
                prop_assert!(!again.changed, "{} twice: {}", line, again.message);
            }
            let whole = Project::load(&p.save().unwrap(), Some(9)).unwrap();
            prop_assert_eq!(&whole.snapshot(), &now);
            prop_assert!(p.undo().unwrap());
            prop_assert_eq!(&p.snapshot(), &was, "undone: {}", line);
            prop_assert!(p.redo().unwrap());
            prop_assert_eq!(&p.snapshot(), &now, "redone: {}", line);
        }
    }
}
