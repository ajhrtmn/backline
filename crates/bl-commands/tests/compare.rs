//! Compare in words. `compare.script` runs every command that changes a
//! song and has what's listed after each: each change, and nothing else. A
//! line that starts with "=" is the summary.
//! `BL_SAY=1` prints the script as it comes out, to read before it's kept.

use bl_commands::compare::{summary, tell, Group};
use bl_commands::{
    all_commands, find_command, run, to_print, tokenize, window_command, Context, ToPrint,
    WindowChange, WithLibrary,
};
use bl_model::{
    compare, Clip, LanePoint, NewTake, PrintJob, Printed, ProjectSnapshot, Recordings, TakePart,
    GRAINS_PER_QUARTER,
};
use bl_project::ProjectBundle;
use bl_templates::MemoryStore;
use std::collections::HashSet;

mod common;

const CTX: Context = Context {
    now_ms: 1_766_000_000_000,
};

/// Commands that change nothing a comparison is of, and why.
const CHANGES_NO_SONG: &[(&str, &[&str])] = &[
    (
        "they only say something",
        &[
            "help",
            "info",
            "tracks",
            "takes",
            "tempo.list",
            "version.list",
            "history.list",
            "note.list",
            "clip.list",
            "strips",
            "section.list",
            "instruments",
            "alt.list",
            "mod.list",
            "patches",
            "templates",
            "library",
            "library.search",
            "assets.check",
            "auto.list",
            "auto.points",
            "auto.value",
            "midifx.list",
            "plugins",
            "compare",
            "track.why",
            "mend",
            "clean",
            "bin",
        ],
    ),
    (
        "they're about files beside the song",
        &[
            "save",
            "version.save",
            "strip.remove",
            "patch.remove",
            "template.remove",
            "library.add",
            "library.remove",
            "library.scan",
            "library.favourite",
            "recording.discard",
            "strip.save",
            "patch.save",
            "template.save",
            "strip.default",
            "mend.sounds",
            "mend.find",
            "mend.keep",
            "mend.without",
            "mend.drop",
            "mend.forget",
            "clean.up",
            "bin.back",
            "bin.empty",
        ],
    ),
    (
        "another song is open after them",
        &[
            "alt.new",
            "song.comp",
            "alt.switch",
            "alt.rename",
            "alt.remove",
            "sketch",
            "sketch.keep",
            "sketch.drop",
            "mend.take",
            "mend.open",
            "mend.afresh",
            "mend.together",
            "mend.beside",
            "mend.undo",
            "mend.redo",
        ],
    ),
    (
        "its takes go in as a recording's do, which is the step !record",
        &["recording.recover"],
    ),
];

struct Desk {
    song: ProjectBundle,
    store: MemoryStore,
    wav: String,
    _dir: tempfile::TempDir,
}

fn wav(path: &std::path::Path) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    (0..48_000).for_each(|i| w.write_sample((i % 100 * 100) as i16).unwrap());
    w.finalize().unwrap();
}

impl Desk {
    fn new() -> Desk {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("loop.wav");
        wav(&file);
        let song = ProjectBundle::create(dir.path().join("S.backline"), "S", Some(1)).unwrap();
        let wav = bl_commands::quote(&file.to_string_lossy());
        Desk {
            song,
            store: MemoryStore::default(),
            wav,
            _dir: dir,
        }
    }

    fn run(&mut self, line: &str) -> Result<(), String> {
        let mut line = line.replace("$WAV", &self.wav);
        if line.contains("$ASSET") {
            let s = self.now();
            let file = s.walk().into_iter().find_map(|(_, n)| n.clips.first());
            line = line.replace("$ASSET", &file.unwrap().asset);
        }
        if matches!(window_command(&line), Some(Ok(WindowChange::Print))) {
            return self.print(&line);
        }
        let mut ws = WithLibrary {
            song: &mut self.song,
            library: None,
            templates: Some(&mut self.store),
        };
        run(&mut ws, &line, &CTX)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// As the app does it, but for the sound.
    fn print(&mut self, line: &str) -> Result<(), String> {
        let p = self.song.project_mut();
        let said = |e: bl_model::ModelError| e.to_string();
        match to_print(p, line).map_err(|e| e.to_string())? {
            ToPrint::Job(PrintJob::Bounce(of), _) => {
                let b = p.plan_bounce(&of).map_err(said)?;
                let one = |k| {
                    Some(Printed {
                        asset: format!("print{k}"),
                        start: 0,
                        length: 48_000,
                    })
                };
                let printed: Vec<_> = (0..b.songs().len()).map(one).collect();
                p.bounce(&b, &printed, CTX.now_ms).map(|_| ()).map_err(said)
            }
            ToPrint::Job(PrintJob::Freeze(id), _) => {
                p.set_frozen(id, Some(("ice", 48_000))).map_err(said)
            }
            other => Err(format!("{other:?}")),
        }
    }

    /// What no command does: a recording, and lines the window writes.
    fn step(&mut self, what: &str) -> Result<(), String> {
        let words: Vec<&str> = what.split(' ').collect();
        let point = |at: i64, value| LanePoint {
            at: at * GRAINS_PER_QUARTER,
            value,
            ..Default::default()
        };
        match words[..] {
            ["record", track] => {
                let s = self.song.project().snapshot();
                let id = s.walk().iter().find(|(_, n)| n.name == track).unwrap().1.id;
                let take = |k: u32| NewTake {
                    name: format!("Take 1, pass {k}"),
                    pass: k,
                    parts: vec![TakePart {
                        clip: Clip {
                            asset: "recorded".into(),
                            length: 192_000,
                            offset: i64::from(k - 1) * 192_000,
                            ..Clip::default()
                        },
                        lead: i64::from(k - 1) * 192_000,
                    }],
                };
                let new = Recordings {
                    takes: vec![take(1), take(2)],
                    play: 1,
                    covered_name: "Before".into(),
                    made_at: None,
                };
                let p = self.song.project_mut();
                p.add_recordings(id, &new)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            }
            ["paste", track, setting, at] => {
                let w = bl_commands::paste_word(
                    4 * GRAINS_PER_QUARTER,
                    vec![point(0, -8.0), point(2, -1.0)],
                );
                self.run(&format!("auto.paste {track} {setting} {w} --at {at}"))
            }
            ["write", track, setting] => {
                let w = bl_commands::paste_word(
                    4 * GRAINS_PER_QUARTER,
                    vec![point(60, -8.0), point(62, -1.0)],
                );
                self.run(&format!("auto.write {track} {setting} {w}"))
            }
            _ => Err(format!("what's !{what}?")),
        }
    }

    fn now(&self) -> ProjectSnapshot {
        self.song.project().snapshot()
    }
}

fn said(groups: &[Group]) -> Vec<String> {
    let each = |g: &Group| -> Vec<String> {
        g.lines
            .iter()
            .map(|l| format!("{}: {}", g.name, l.text))
            .collect()
    };
    groups.iter().flat_map(each).collect()
}

fn script() -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for l in include_str!("compare.script").lines() {
        if l.starts_with('>') || l.starts_with('!') {
            out.push((l.into(), Vec::new()));
        } else if !l.starts_with('#') && !l.trim().is_empty() {
            out.last_mut()
                .expect("a command first")
                .1
                .push(l.trim().into());
        }
    }
    out
}

#[test]
fn the_list_has_every_change_and_nothing_else() {
    let mut d = Desk::new();
    let print = std::env::var_os("BL_SAY").is_some();
    d.run("version.save before").unwrap();
    let start = d.now();
    let mut wrong = Vec::new();
    for (line, expected) in script() {
        let was = d.now();
        let did = match line.strip_prefix('!') {
            Some(step) => d.step(step),
            None => d.run(line[1..].trim()),
        };
        let is = d.now();
        let found = common::holds(&was, &is).unwrap_or_else(|e| panic!("{line}: {e}"));
        let mut got = said(&tell(&was, &is, &found));
        got.push(format!("= {}", summary(&was, &is, &found)));
        if let Err(e) = did {
            got.push(format!("FAILED: {e}"));
        }
        if print {
            println!("{line}");
            got.iter().for_each(|l| println!("    {l}"));
        }
        if got != expected {
            wrong.push(format!("{line}\n  is   {got:#?}\n  not  {expected:#?}"));
        }
    }
    // It ends where it began.
    let end = d.now();
    assert!(compare(&start, &end).is_empty());
    assert!(print || wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A new command goes into the script, or on the list of those that change
/// no song with the reason.
#[test]
fn no_command_is_left_out() {
    let steps = script();
    let name = |line: &str| -> Option<&'static str> {
        let words = tokenize(line.trim_start_matches(['>', ' '])).ok()?;
        find_command(words.first()?).map(|c| c.name)
    };
    let mut ran: HashSet<&str> = steps.iter().filter_map(|(l, _)| name(l)).collect();
    ran.extend(["auto.paste", "auto.write"]);
    let quiet: HashSet<&str> = CHANGES_NO_SONG.iter().flat_map(|x| x.1).copied().collect();
    for n in &quiet {
        assert!(find_command(n).is_some(), "{n} is no command any more");
    }
    let window = |n: &str| match window_command(n) {
        Some(Ok(w)) => w != WindowChange::Print,
        other => other.is_some(),
    };
    let missing: Vec<_> = all_commands()
        .map(|c| c.name)
        .filter(|n| !ran.contains(n) && !quiet.contains(n) && !window(n))
        .collect();
    assert!(missing.is_empty(), "not in compare.script: {missing:?}");
}

fn ok(d: &mut Desk, line: &str) -> String {
    let mut ws = WithLibrary {
        song: &mut d.song,
        library: None,
        templates: None,
    };
    match run(&mut ws, line, &CTX) {
        Ok(o) => o.message,
        Err(e) => panic!("{line}: {e}"),
    }
}

fn err(d: &mut Desk, line: &str) -> String {
    run(&mut d.song, line, &CTX).expect_err(line).to_string()
}

#[test]
fn versions_and_alternates_are_compared_by_name() {
    let mut d = Desk::new();
    ok(&mut d, "track.add audio Vox");
    ok(&mut d, "version.save rough");
    assert_eq!(
        ok(&mut d, "compare rough"),
        "from \"rough\" to \"now\": nothing is different"
    );
    ok(&mut d, "fader.set Vox -3");
    ok(&mut d, "version.save mix");
    let said = "from \"rough\" to \"mix\": mix on Vox\nVox\n  fader 0.0 to -3.0 dB";
    assert_eq!(ok(&mut d, "compare ROUGH mix"), said);
    let back = ok(&mut d, "diff mix rough");
    assert!(back.ends_with("fader -3.0 to 0.0 dB"), "{back}");
    ok(&mut d, "alt.new \"Radio edit\"");
    ok(&mut d, "track.add audio Gtr");
    let said = ok(&mut d, "compare main \"radio edit\"");
    assert!(said.contains("added Gtr"), "{said}");
    // The one that's open is the song as it is, saved or not.
    assert_eq!(
        said,
        ok(&mut d, "compare Main now").replace("\"now\"", "\"Radio edit\"")
    );
    ok(&mut d, "alt.new mix");
    assert!(err(&mut d, "compare mix").contains("version:mix"));
    assert!(ok(&mut d, "compare version:mix").contains("Gtr"));
    assert!(ok(&mut d, "compare alt:mix").contains("nothing is different"));
}

#[test]
fn what_cant_be_compared_is_refused_and_changes_nothing() {
    let mut d = Desk::new();
    ok(&mut d, "version.save one");
    let was = d.now();
    for (line, says) in [
        ("compare", "usage"),
        ("compare a b c", "usage"),
        ("compare nope", "no Version or Alternate"),
        ("compare one nope", "nope"),
        ("compare \"\"", "no Version or Alternate"),
        ("compare version:", "no Version"),
        ("compare alt:nope", "no Alternate"),
        ("compare \"verſion:one\"", "no Version or Alternate"),
        ("compare \"é\"", "no Version or Alternate"),
    ] {
        let said = err(&mut d, line);
        assert!(said.contains(says), "{line}: {said}");
    }
    assert_eq!(d.now(), was);
    let mut p = bl_model::Project::new(Some(1)).unwrap();
    let e = run(&mut p, "compare alt:x", &CTX).unwrap_err().to_string();
    assert!(e.contains("folder"), "{e}");
}

#[test]
fn the_song_is_compared_with_itself_without_a_plugin_or_a_setting() {
    use bl_commands::compare::{heard, read, side, Side};
    let mut d = Desk::new();
    for line in [
        "track.add audio Vox",
        "track.add audio Gtr",
        "insert.add Vox compressor",
        "insert.set Vox 1 threshold -30",
        "insert.add master limiter",
    ] {
        ok(&mut d, line);
    }
    let was = d.now();
    let said = ok(&mut d, "compare \"without Vox 1\"");
    assert!(said.contains("Compressor: no longer bypassed"), "{said}");
    let said = ok(&mut d, "compare \"without vox 1 THRESHOLD\"");
    assert!(said.contains("hreshold"), "{said}");
    assert!(ok(&mut d, "compare \"without master 1\"").contains("imiter"));
    // The window's own word for it finds the plugin again after it moved.
    let (w, name) = side(&d.song, "without Vox 1 threshold").unwrap();
    assert!(name.contains("Threshold"), "{name}");
    ok(&mut d, "insert.add Vox gate");
    ok(&mut d, "insert.move Vox 1 2");
    let (again, _) = side(&d.song, &w.word()).unwrap();
    let without = read(&mut d.song, &again).unwrap();
    let inserts = &without.roots[0].inserts;
    let compressor = inserts.iter().find(|i| i.kind == "compressor").unwrap();
    assert_ne!(compressor.param("threshold"), Some(-30.0));
    // What's played is that track by itself; what's listed is the song.
    let now = d.now();
    let [a, b] = heard([&again, &Side::Now], [&without, &now]);
    assert_eq!(heard([&Side::Now, &Side::Now], [&now, &now])[0], now);
    assert!(a != without && b != now && a != b);
    ok(&mut d, "undo");
    ok(&mut d, "undo");
    assert_eq!(d.now(), was, "asking changed nothing");
}

#[test]
fn what_makes_no_difference_to_hear_is_refused_with_the_reason() {
    let mut d = Desk::new();
    for line in [
        "track.add audio Vox",
        "insert.add Vox compressor",
        "insert.add Vox gate",
        "insert.bypass Vox 2",
    ] {
        ok(&mut d, line);
    }
    for (what, says) in [
        ("without Vox 1 ratio", "starts out"),
        ("without Vox 1 nothing", "no setting"),
        ("without Vox 2", "bypassed"),
        ("without Vox 3", "no plugin"),
        ("without Vox 0", "slot"),
        ("without Vox 99999999999999999999", "slot"),
        ("without Vox -", "slot"),
        ("without Vox instrument", "no plugin"),
        ("without Vox", "which plugin"),
        ("without Nobody 1", "Nobody"),
        ("without \"Vox 1", ""),
        ("without \u{e9}\u{301} \u{1F3B8}", ""),
    ] {
        let said = bl_commands::compare::side(&d.song, what).expect_err(what);
        assert!(said.to_string().contains(says), "{what}: {said}");
    }
}

#[test]
fn a_long_list_is_told_up_to_a_point() {
    let mut d = Desk::new();
    ok(&mut d, "version.save empty");
    for k in 0..250 {
        ok(&mut d, &format!("track.add audio T{k}"));
    }
    let said = ok(&mut d, "compare empty");
    assert!(
        said.ends_with("and 50 more"),
        "{}",
        &said[said.len() - 80..]
    );
    assert!(said.lines().next().unwrap().ends_with("added 250 tracks"));
}

#[test]
fn every_version_says_what_is_new_in_it() {
    let mut d = Desk::new();
    ok(&mut d, "track.add audio Vox");
    ok(&mut d, "version.save one");
    ok(&mut d, "insert.add Vox eq");
    ok(&mut d, "section.add Chorus 5 9");
    ok(&mut d, "version.save two");
    ok(&mut d, "track.add audio Bass");
    // Automatic: kept before going back.
    ok(&mut d, "version.restore one");
    let said = ok(&mut d, "version.list --changes");
    let new: Vec<&str> = said
        .lines()
        .filter(|l| l.starts_with("    "))
        .map(str::trim)
        .collect();
    assert_eq!(
        new,
        ["1 track", "added Chorus, EQ on Vox", "added Bass"],
        "{said}"
    );
    let yours = ok(&mut d, "version.list --changes --yours");
    assert!(
        yours.contains("EQ on Vox") && !yours.contains("Bass"),
        "{yours}"
    );
    assert!(!ok(&mut d, "version.list").contains("EQ"));
}

/// Songs saved by M5's Backline, before clips had a place in the music and
/// before Versions said whether they were automatic.
#[test]
fn versions_of_older_songs_are_compared_too() {
    let songs: [&[u8]; 2] = [
        include_bytes!("../../../tests/golden/m5/120.song"),
        include_bytes!("../../../tests/golden/m5/97.3.song"),
    ];
    for song in songs {
        let mut p = bl_model::Project::load(song, Some(1)).unwrap();
        let mut line = |l: &str| run(&mut p, l, &CTX).unwrap_or_else(|e| panic!("{l}: {e}"));
        line("version.save old");
        assert!(line("compare old").message.contains("nothing is different"));
        line("track.add audio New");
        // The first change of tempo gives every clip its place: only the
        // tempo changed, not the clips.
        line("version.save place");
        line("song.tempo 133");
        let said = line("compare place").message;
        assert_eq!(said.lines().count(), 3, "{said}");
        let said = line("compare old").message;
        assert!(said.contains("New") && said.lines().count() == 5, "{said}");
        assert!(line("version.list --changes").message.contains("New"));
        common::holds(
            &bl_model::Project::load(song, Some(2)).unwrap().snapshot(),
            &p.snapshot(),
        )
        .unwrap();
    }
}
