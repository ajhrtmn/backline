//! "Why can't I hear this?": every reason in words, and its fix as a line
//! that runs and takes the reason away. That the reasons are the right ones
//! is heard in bl-engine's `silence.rs`; what its engine can't play
//! (instruments, inputs) is settled here.

use bl_commands::why::{sheet, Sheet};
use bl_commands::{find_command, tokenize, CommandLog, Context};
use bl_model::{NodeId, Project};
use proptest::prelude::*;

fn run(p: &mut Project, line: &str) -> Result<String, String> {
    let mut log = CommandLog::default();
    let done = log.run(p, line, &Context { now_ms: 0 });
    done.map(|o| o.message).map_err(|e| e.to_string())
}

fn song(lines: &[&str]) -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    for l in lines {
        run(&mut p, l).unwrap_or_else(|e| panic!("{l}: {e}"));
    }
    p
}

fn named(p: &Project, name: &str) -> NodeId {
    let s = p.snapshot();
    let walk = s.walk();
    walk.iter().find(|(_, n)| n.name == name).unwrap().1.id
}

fn asked(p: &Project, name: &str, at: i64) -> Sheet {
    sheet(&p.snapshot(), named(p, name), at, &|s| s == "gone").unwrap()
}

fn says(s: &Sheet) -> Vec<&str> {
    s.rows.iter().map(|r| r.says.as_str()).collect()
}

/// What `T` is told after these, and that its first fix takes that away.
fn told(lines: &[&str]) -> String {
    let mut p = song(lines);
    let before = asked(&p, "T", 0);
    assert_eq!(before.rows.len(), 1, "{lines:?}: {before:#?}");
    let line = before.rows[0].fixes[0].line.clone();
    run(&mut p, &line).unwrap_or_else(|e| panic!("{line}: {e}"));
    let after = asked(&p, "T", 0);
    assert!(
        !says(&after).contains(&says(&before)[0]),
        "{line}: {after:#?}"
    );
    says(&before)[0].to_owned()
}

const AUDIO: &str = "track.add audio T";
const CLIP: &str = "clip.add T a1 0s 4s";

#[test]
fn a_track_that_plays_has_nothing_to_mend() {
    let s = asked(&song(&[AUDIO, CLIP]), "T", 0);
    assert_eq!(s.says(), "Nothing in the song keeps T quiet");
    assert!(s.rows.is_empty() && s.maybe.is_empty());
}

#[test]
fn every_reason_on_an_audio_track_is_named_and_mended() {
    let all = |last: &[&str]| told(&[&[AUDIO, CLIP], last].concat());
    assert_eq!(all(&["mute T"]), "T is muted");
    assert_eq!(all(&["track.active T off"]), "T is switched off");
    assert_eq!(all(&["fader.set T -80"]), "T's fader is down at -80 dB");
    assert_eq!(all(&["fader.set T -144"]), "T's fader is all the way down");
    assert_eq!(
        all(&["master.fader -144"]),
        "The master's fader is all the way down"
    );
    assert_eq!(
        all(&["track.add audio U", "solo U"]),
        "U is soloed, and T isn't"
    );
    assert_eq!(
        all(&["auto.draw T mute 0s=on"]),
        "T's automation mutes it here"
    );
    assert_eq!(
        all(&["auto.draw T fader 0s=-144"]),
        "T's automation has its fader all the way down here"
    );
    assert_eq!(
        all(&["auto.draw master fader 0s=-144"]),
        "The master's automation has its fader all the way down here"
    );
    assert_eq!(all(&["clip.mute T#1"]), "The clip here on T is muted");
    assert_eq!(
        all(&["clip.gain T#1 -48", "fader.set T -20"]),
        "The clip here on T has its gain all the way down"
    );
    assert_eq!(
        all(&["clip.line T#1 0s=-48", "fader.set T -20"]),
        "The clip here on T has its gain line all the way down"
    );
}

#[test]
fn a_loud_clip_makes_up_for_a_low_fader() {
    let p = song(&[AUDIO, CLIP, "clip.gain T#1 48", "fader.set T -80"]);
    assert!(asked(&p, "T", 0).rows.is_empty());
}

#[test]
fn nothing_here_goes_where_something_plays() {
    let p = song(&[AUDIO, "clip.add T a1 20s 4s"]);
    let s = asked(&p, "T", 0);
    assert_eq!(says(&s), ["T has nothing to play here"]);
    assert_eq!(s.rows[0].fixes[0].line, "transport.goto 960000");
    assert_eq!(s.rows[0].fixes[0].label, "Go to bar 11");
    assert!(asked(&p, "T", 960_000).rows.is_empty());
}

#[test]
fn a_missing_sound_is_looked_for() {
    let s = asked(&song(&[AUDIO, "clip.add T gone 0s 4s"]), "T", 0);
    assert_eq!(says(&s), ["The sound of the clip here on T is missing"]);
    assert_eq!(s.rows[0].fixes[0].line, "mend.window");
}

#[test]
fn an_instrument_track_needs_an_instrument_that_is_on_and_notes() {
    let keys = ["track.add instrument T", "clip.new T 0s 8s"];
    let with = |last: &[&str]| song(&[&keys[..], last].concat());
    let note = "note.add T#1 C4 1 1";
    let mut p = with(&[note]);
    let _ = run(&mut p, "instrument.remove T");
    assert_eq!(says(&asked(&p, "T", 0)), ["T has no instrument"]);
    let line = asked(&p, "T", 0).rows[0].fixes[0].line.clone();
    run(&mut p, &line).unwrap();
    assert!(asked(&p, "T", 0).rows.is_empty());
    run(&mut p, "instrument.bypass T on").unwrap();
    assert_eq!(says(&asked(&p, "T", 0)), ["T's instrument is switched off"]);
    let empty = with(&["instrument.set T synth"]);
    assert_eq!(
        says(&asked(&empty, "T", 0)),
        ["The clip here on T has no notes in it"]
    );
}

#[test]
fn a_track_to_sing_into_needs_an_input_arming_and_its_monitor() {
    let mut p = song(&[AUDIO, "track.input T none", "monitor T off"]);
    let s = asked(&p, "T", 0);
    assert_eq!(
        says(&s),
        [
            "T listens to no input",
            "Nothing is on T yet",
            "T's monitoring is off, so you don't hear yourself"
        ]
    );
    for r in &s.rows {
        run(&mut p, &r.fixes[0].line).unwrap();
    }
    assert!(asked(&p, "T", 0).rows.is_empty());
}

#[test]
fn a_send_that_is_down_is_why_its_bus_is_quiet() {
    let aux = [
        "track.add aux T",
        "track.add audio V",
        "clip.add V a1 0s 4s",
    ];
    let down = [&aux[..], &["send.set V T -90"]].concat();
    assert_eq!(told(&down), "What V sends to T is all the way down");
    let lane = [&aux[..], &["send.set V T 0", "auto.draw V send:T 0s=-90"]].concat();
    assert_eq!(told(&lane), "What V sends to T is all the way down");
    let s = asked(&song(&aux), "T", 0);
    assert_eq!(
        says(&s),
        ["Nothing plays into T: send or route a track to it"]
    );
    assert!(s.rows[0].fixes.is_empty());
}

#[test]
fn several_things_are_all_said_and_none_is_called_the_end_of_it() {
    let mut p = song(&[
        AUDIO,
        CLIP,
        "mute T",
        "fader.set T -144",
        "track.add audio U",
        "solo U",
    ]);
    for left in [3, 2, 1] {
        let s = asked(&p, "T", 0);
        assert_eq!(s.rows.len(), left, "{s:#?}");
        assert_eq!(s.says().contains("once all are mended"), left > 1);
        run(&mut p, &s.rows[0].fixes[0].line).unwrap();
    }
    assert!(asked(&p, "T", 0).rows.is_empty());
}

#[test]
fn a_plugin_is_only_suspected_and_can_be_left_out() {
    let mut p = song(&[
        AUDIO,
        CLIP,
        "insert.add T gate",
        "insert.add master limiter",
    ]);
    let s = asked(&p, "T", 0);
    let maybe: Vec<_> = s.maybe.iter().map(|r| r.says.as_str()).collect();
    assert_eq!(
        maybe,
        [
            "Gate on T may keep it quiet",
            "Limiter on the master may keep it quiet"
        ]
    );
    for r in &s.maybe {
        run(&mut p, &r.fixes[0].line).unwrap();
    }
    assert!(asked(&p, "T", 0).maybe.is_empty());
}

#[test]
fn typing_it_says_the_same_with_the_lines() {
    let mut p = song(&[AUDIO, CLIP, "mute T"]);
    let id = named(&p, "T");
    assert_eq!(
        run(&mut p, "why T").unwrap(),
        format!("One thing keeps T quiet\n  T is muted  (mute {id} off)")
    );
    assert!(run(&mut p, "track.why T --at 5.1")
        .unwrap()
        .contains("2 things"));
    for bad in [
        "track.why",
        "track.why Nobody",
        "track.why T --at soon",
        "track.why T --at -1",
    ] {
        assert!(run(&mut p, bad).is_err(), "{bad}");
    }
}

#[test]
fn every_solo_goes_off_in_one_step() {
    let mut p = song(&[AUDIO, "track.add audio U", "solo T", "solo U"]);
    assert_eq!(run(&mut p, "solo.off").unwrap(), "2 solos off");
    assert!(p.snapshot().walk().iter().all(|(_, n)| !n.solo));
    run(&mut p, "undo").unwrap();
    assert!(p.snapshot().walk().iter().all(|(_, n)| n.solo));
    run(&mut p, "solo.off").unwrap();
    assert_eq!(run(&mut p, "solo.off").unwrap(), "nothing is soloed");
}

const NAMES: &[&str] = &[
    "Vox",
    "\"T\"",
    "a b",
    "--at",
    "#1",
    "Ünï😀",
    "main",
    "master",
    "'; $x`",
];

/// A line about any of them, some of which can't be done.
fn any_line() -> impl Strategy<Value = String> {
    let ids = 0..8usize;
    let n = prop_oneof![Just("-144"), Just("-90"), Just("0"), Just("6")];
    (0..22usize, ids.clone(), ids, n).prop_map(|(k, a, b, n)| {
        let name = bl_commands::quote(NAMES[a % NAMES.len()]);
        let kind = ["audio", "instrument", "aux", "stack", "folder", "vca"][b % 6];
        match k {
            0..=4 => format!("track.add {kind} {name}"),
            5 => format!("mute @{a}"),
            6 => format!("solo @{a}"),
            7 => format!("track.active @{a}"),
            8 => format!("fader.set @{a} {n}"),
            9 => format!("track.output @{a} @{b}"),
            10 => format!("send.set @{a} @{b} {n}"),
            11 => format!("track.move @{a} --in @{b}"),
            12 | 13 => format!("clip.add @{a} {} {b}s 3s", ["a1", "gone"][b % 2]),
            14 => format!("clip.new @{a} {b}s 3s"),
            15 => format!("track.input @{a} {}", ["none", "1", "1-2"][b % 3]),
            16 => format!("arm @{a}"),
            17 => format!("monitor @{a}"),
            18 => format!("instrument.set @{a} synth"),
            19 => format!("instrument.bypass @{a}"),
            20 => format!("auto.draw @{a} mute 0s={}", ["on", "off"][b % 2]),
            _ => format!("insert.add @{a} gate"),
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..Default::default() })]
    /// Whatever the song and its names: an answer, whose every line is one a
    /// command reads, and none of which is refused.
    #[test]
    fn any_song_gets_an_answer_whose_fixes_run(
        lines in prop::collection::vec(any_line(), 1..40),
        at in prop_oneof![Just(0i64), Just(i64::MAX), Just(i64::MIN), 0..500_000i64],
    ) {
        let mut p = Project::new(Some(1)).unwrap();
        for l in &lines {
            // `@3` is the fourth track there is by then.
            let ids: Vec<String> = p.snapshot().walk().iter().map(|(_, n)| n.id.to_string()).collect();
            let word = |w: &str| match w.strip_prefix('@').and_then(|k| k.parse::<usize>().ok()) {
                Some(k) => ids.get(k % ids.len().max(1)).cloned().unwrap_or_default(),
                None => w.to_owned(),
            };
            let line: Vec<String> = l.split(' ').map(word).collect();
            let _ = run(&mut p, &line.join(" "));
        }
        let s = p.snapshot();
        for (_, n) in s.walk() {
            let told = sheet(&s, n.id, at, &|s| s == "gone").unwrap();
            for f in told.rows.iter().chain(&told.maybe).flat_map(|r| &r.fixes) {
                let words = tokenize(&f.line).unwrap();
                let name = words[0].to_string();
                if ["transport.goto", "mend.window", "roll"].contains(&name.as_str()) {
                    prop_assert!(bl_commands::window_command(&f.line).is_some(), "{}", f.line);
                    continue;
                }
                prop_assert!(find_command(&name).is_some(), "{}", f.line);
                let mut q = p.fork_now(None).unwrap();
                let done = run(&mut q, &f.line);
                prop_assert!(done.is_ok(), "{}: {done:?}", f.line);
            }
        }
    }
}
