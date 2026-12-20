//! Fuzzing everything the GUI can do: random sequences of commands, some
//! well-formed, some garbled, checking after every step that
//! - nothing panics,
//! - the song stays within the model's limits,
//! - it saves and loads back to the same song,
//! - replaying the log of what changed gives the same song.
//!
//! Raise the case count with `PROPTEST_CASES` (the nightly job does).

use bl_commands::{quote, run, CommandLog, Context};
use bl_model::{limits, Project, ProjectSnapshot};
use proptest::prelude::*;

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
        6 => (kind, name(), proptest::option::of(prop::sample::select(vec!["Drums", "Gtrs", "Keys", "Kick"]).prop_map(String::from)))
            .prop_map(|(k, n, p)| match p {
                Some(p) => format!("track.add {k} {} --in {}", quote(&n), quote(&p)),
                None => format!("track.add {k} {}", quote(&n)),
            }),
        3 => (name(), number()).prop_map(|(n, v)| format!("fader.set {} {}", quote(&n), quote(&v))),
        2 => (name(), number()).prop_map(|(n, v)| format!("pan.set {} {}", quote(&n), quote(&v))),
        2 => (name(), prop::sample::select(vec!["", " on", " off", " maybe"])).prop_map(|(n, s)| format!("mute {}{s}", quote(&n))),
        1 => (name(), prop::sample::select(vec!["", " on", " off"])).prop_map(|(n, s)| format!("solo {}{s}", quote(&n))),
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
        2 => Just("undo".to_string()),
        1 => Just("redo".to_string()),
        1 => prop::sample::select(vec!["tracks", "info", "help", "version.list", "help fader", "save", "assets.check"]).prop_map(String::from),
        // Garbage: random text, unbalanced quotes, stray flags.
        2 => ".{0,40}",
        1 => "[a-z.]{1,12}( [\"a-z0-9 -]{0,10}){0,4}",
    ]
}

fn assert_sane(s: &ProjectSnapshot) -> Result<(), TestCaseError> {
    prop_assert!((limits::TEMPO_MIN..=limits::TEMPO_MAX).contains(&s.tempo_bpm));
    let st = &s.settings;
    prop_assert!(
        (1..=32).contains(&st.meter.beats) && [1, 2, 4, 8, 16, 32].contains(&st.meter.unit)
    );
    prop_assert!(st.key.is_none_or(|k| k.tonic < 12));
    prop_assert!((-60.0..=6.0).contains(&st.click_level_db) && st.count_in_bars <= 2);
    for (depth, n) in s.walk() {
        prop_assert!(depth < limits::MAX_DEPTH);
        prop_assert!((limits::FADER_MIN_DB..=limits::FADER_MAX_DB).contains(&n.fader_db));
        prop_assert!((-1.0..=1.0).contains(&n.pan));
        prop_assert!(n.name.chars().count() <= limits::NAME_MAX_CHARS);
        prop_assert!(n.kind.is_scope() || n.children.is_empty());
        prop_assert!(!n.armed || n.kind.holds_clips(), "a stack is armed");
    }
    Ok(())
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
        ];
        for line in setup.iter().copied().chain(lines.iter().map(String::as_str)) {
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
    fn any_text_at_all_is_an_answer_or_an_error(line in ".{0,200}") {
        let mut p = Project::new(Some(1)).unwrap();
        let _ = run(&mut p, &line, &CTX);
        let _ = run(&mut p, &format!("track.add audio {line}"), &CTX);
    }
}
