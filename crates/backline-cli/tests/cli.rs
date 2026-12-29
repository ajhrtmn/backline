//! The `backline` command line, driven in-process.

use backline_cli::{main_with, FAILED, OK, USAGE};
use std::fs;
use std::path::Path;

struct Ran {
    code: i32,
    out: String,
    err: String,
}

fn cli(args: &[&str], stdin: &str) -> Ran {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = main_with(
        &args,
        &mut stdin.as_bytes(),
        &mut out,
        &mut err,
        1_766_000_000_000,
    );
    Ran {
        code,
        out: String::from_utf8(out).unwrap(),
        err: String::from_utf8(err).unwrap(),
    }
}

fn p(path: &Path) -> &str {
    path.to_str().unwrap()
}

#[test]
fn new_run_script_info_and_a_healthy_doctor() {
    let d = tempfile::tempdir().unwrap();
    let song = d.path().join("Night Drive.backline");
    let r = cli(&["new", p(&song)], "");
    assert_eq!(r.code, OK, "{}", r.err);
    assert!(r.out.contains("\"Night Drive\""));

    // Words with spaces survive as single arguments, as from a shell.
    let r = cli(&["run", p(&song), "track.add", "audio", "Lead Vox"], "");
    assert_eq!(r.code, OK, "{}", r.err);
    let r = cli(&["run", p(&song), "fader.set", "Lead Vox", "-3"], "");
    assert_eq!(r.code, OK, "{}", r.err);

    let script = "track.add stack Drums\ntrack.add audio Kick --in Drums\n# a comment\nversion.save \"drums in\"\n";
    let r = cli(&["script", p(&song), "-"], script);
    assert_eq!(r.code, OK, "{}", r.err);
    assert!(r.out.contains("3 changes saved"), "{}", r.out);

    let r = cli(&["info", p(&song)], "");
    assert!(
        r.out.contains("3 tracks and stacks") && r.out.contains("1 Versions"),
        "{}",
        r.out
    );

    // Notes have no file, and nothing is wrong with that.
    let notes = "track.add instrument Keys\nclip.new Keys 0s 2s\n";
    let r = cli(&["script", p(&song), "-"], notes);
    assert_eq!(r.code, OK, "{}", r.err);

    let r = cli(&["doctor", p(&song)], "");
    assert_eq!(r.code, OK, "{}", r.out);
    assert!(r.out.trim_end().ends_with("healthy"), "{}", r.out);
}

#[test]
fn a_failing_script_saves_nothing() {
    let d = tempfile::tempdir().unwrap();
    let song = d.path().join("S.backline");
    cli(&["new", p(&song)], "");
    let r = cli(
        &["script", p(&song), "-"],
        "track.add audio A\nmute Nobody\n",
    );
    assert_eq!(r.code, FAILED);
    assert!(
        r.err.contains("line 2") && r.err.contains("nothing was saved"),
        "{}",
        r.err
    );
    assert!(cli(&["info", p(&song)], "").out.contains("0 tracks"));
}

#[test]
fn usage_mistakes_and_help() {
    assert_eq!(cli(&[], "").code, OK);
    assert!(cli(&["help", "fader.set"], "")
        .out
        .contains("fader.set <track> <dB>"));
    assert_eq!(cli(&["help", "nope"], "").code, FAILED);
    assert_eq!(cli(&["frobnicate"], "").code, USAGE);
    assert_eq!(cli(&["run"], "").code, USAGE);
    assert!(cli(&["--version"], "").out.starts_with("backline "));
    let r = cli(&["info", "/definitely/not/here.backline"], "");
    assert_eq!(r.code, FAILED);
    assert!(r.err.starts_with("error:"));
}

#[test]
fn refuses_a_song_open_in_the_app_and_one_with_unrecovered_work() {
    let d = tempfile::tempdir().unwrap();
    let song = d.path().join("Busy.backline");
    let mut app = bl_project::ProjectBundle::create(&song, "Busy", Some(1)).unwrap();
    let r = cli(&["run", p(&song), "track.add", "audio", "X"], "");
    assert_eq!(r.code, FAILED);
    assert!(r.err.contains("open in Backline"), "{}", r.err);
    assert!(cli(&["doctor", p(&song)], "")
        .out
        .contains("open in Backline"));

    // The app crashes after an autosave newer than the saved song.
    std::thread::sleep(std::time::Duration::from_millis(30));
    app.project_mut().set_title("Busier").unwrap();
    app.autosave(9_999_999_999_999).unwrap();
    app.abandon();
    let r = cli(&["run", p(&song), "track.add", "audio", "X"], "");
    assert_eq!(r.code, FAILED);
    assert!(
        r.err.contains("didn't close cleanly") && r.err.contains("--force"),
        "{}",
        r.err
    );
    let doc = cli(&["doctor", p(&song)], "");
    assert_eq!(doc.code, FAILED);
    assert!(doc.out.contains("autosave is newer"), "{}", doc.out);
    // Doctor changed nothing: the app will still offer recovery.
    let (_, report) = bl_project::ProjectBundle::open(&song, None).unwrap();
    assert!(report.previous_session_unclean && report.newer_autosave.is_some());
}

#[test]
fn doctor_finds_missing_files_and_unsafe_projects() {
    let d = tempfile::tempdir().unwrap();
    let song = d.path().join("D.backline");
    cli(&["new", p(&song)], "");
    let wav = d.path().join("t.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 44_100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..4410 {
        w.write_sample((i % 50) as i16).unwrap();
    }
    w.finalize().unwrap();
    cli(&["run", p(&song), "track.add", "audio", "T"], "");
    let r = cli(&["run", p(&song), "audio.import", "T", p(&wav)], "");
    assert_eq!(r.code, OK, "{}", r.err);
    for e in fs::read_dir(song.join("Audio Files")).unwrap() {
        fs::remove_file(e.unwrap().path()).unwrap();
    }
    let r = cli(&["doctor", p(&song), "--clear-cache"], "");
    assert_eq!(r.code, FAILED);
    assert!(r.out.contains("is missing."), "{}", r.out);
    // The sound comes back from where it is, by the line that was said.
    let away = d.path().join("My old \"takes\"");
    if fs::create_dir(&away).is_ok() {
        fs::copy(&wav, away.join("x.wav")).unwrap();
        let r = cli(&["doctor", p(&song), "mend.find", p(&away)], "");
        assert_eq!(r.code, OK, "{}{}", r.out, r.err);
        assert!(r.out.starts_with("done Found 1 sound"), "{}", r.out);
        let r = cli(&["doctor", p(&song), "--undo"], "");
        assert_eq!(r.code, FAILED);
        assert!(r.out.contains("is missing."), "{}", r.out);
    }

    fs::write(
        song.join("Project").join("assets.json"),
        format!(r#"{{"version":1,"assets":{{"a":{{"id":"a","hash":"{}","path":"../../x","kind":"audio","bytes":1}}}}}}"#, "0".repeat(64)),
    )
    .unwrap();
    let r = cli(&["doctor", p(&song)], "");
    assert!(r.out.contains("sounds is damaged"), "{}", r.out);
    let r = cli(&["doctor", p(&song), "--fix"], "");
    assert!(r.out.starts_with("done The list has"), "{}", r.out);
    assert!(!r.out.contains("sounds is damaged"), "{}", r.out);
    assert!(cli(&["doctor", p(d.path())], "")
        .out
        .contains("isn't a Backline project"));
}

#[test]
fn doctor_checks_every_alternate_and_changes_none() {
    let d = tempfile::tempdir().unwrap();
    let song = d.path().join("A.backline");
    let p = p(&song);
    cli(&["new", p], "");
    cli(&["run", p, "track.add", "audio", "T"], "");
    let wav = d.path().join("t.wav");
    let bytes = [
        &b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0"[..],
        &[0x80, 0xbb, 0, 0, 0, 0x77, 1, 0, 2, 0, 16, 0],
        b"data\x04\0\0\0\x01\0\x02\0",
    ]
    .concat();
    fs::write(&wav, bytes).unwrap();
    let import = format!("audio.import T {}", self::p(&wav));
    for line in ["alt.new Radio", &import, "sketch Riff", "clip.delete T#1"] {
        let words: Vec<&str> = line.split(' ').collect();
        let r = cli(&[&["run", p], &words[..]].concat(), "");
        assert_eq!(r.code, OK, "{line}: {}", r.err);
    }
    // The list forgets its file.
    let list = r#"{"version":1,"assets":{}}"#;
    fs::write(song.join("Project").join("assets.json"), list).unwrap();
    let r = cli(&["run", p, "alt.switch", "Main"], "");
    assert_eq!(r.code, OK, "{}", r.err);
    let all = song.join("Project").join("Alternates");
    let files = || {
        let read = |e: std::io::Result<fs::DirEntry>| e.unwrap().path();
        let mut f: Vec<_> = fs::read_dir(&all).unwrap().map(read).collect();
        f.sort();
        f
    };
    let bytes = || {
        files()
            .iter()
            .map(|f| fs::read(f).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(files().len(), 2);
    let was = bytes();
    let r = cli(&["doctor", p], "");
    assert!(r.out.contains("Alternate \"Radio\": 1 sound"), "{}", r.out);
    assert!(r.out.contains("sketch \"Riff\""), "{}", r.out);
    // Only Radio has a clip, and its file is asked for all the same.
    assert!(r.out.contains("isn't in its list"), "{}", r.out);
    assert_eq!(bytes(), was);

    fs::write(&files()[0], b"not a song").unwrap();
    let r = cli(&["doctor", p], "");
    assert_eq!(r.code, FAILED);
    assert!(r.out.contains("won't open"), "{}", r.out);
    let r = cli(&["doctor", p, "--fix"], "");
    assert!(
        r.out.contains("the Alternate \"Radio\" is damaged"),
        "{}",
        r.out
    );
}

#[test]
fn song_command_flags_pass_through_and_cli_options_are_checked() {
    let d = tempfile::tempdir().unwrap();
    let song = d.path().join("F.backline");
    let r = cli(&["new", p(&song), "--title", "Night Drive"], "");
    assert_eq!(r.code, OK, "{}", r.err);
    assert!(r.out.contains("\"Night Drive\""), "{}", r.out);
    cli(&["run", p(&song), "track.add", "stack", "Drums"], "");
    // --in belongs to track.add, not to the CLI.
    let r = cli(
        &[
            "run",
            p(&song),
            "track.add",
            "audio",
            "Kick",
            "--in",
            "Drums",
        ],
        "",
    );
    assert_eq!(r.code, OK, "{}", r.err);
    assert!(r.out.contains("Drums/Kick"), "{}", r.out);
    // CLI options go before the command.
    assert_eq!(cli(&["run", "--force", p(&song), "tracks"], "").code, OK);
    let r = cli(&["info", p(&song), "--frobnicate"], "");
    assert_eq!(r.code, USAGE);
    assert!(r.err.contains("no --frobnicate option"), "{}", r.err);
    assert_eq!(cli(&["new", "x", "--title"], "").code, USAGE);
}

#[test]
fn a_song_is_rendered_by_our_own_engine_and_what_is_left_out_is_said() {
    let d = tempfile::tempdir().unwrap();
    let (song, tone) = (d.path().join("S.backline"), d.path().join("tone.wav"));
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&tone, spec).unwrap();
    let x = |i: i32| (i % 100 - 50) * 40_000;
    (0..48_000).for_each(|i| w.write_sample(x(i)).unwrap());
    w.finalize().unwrap();
    assert_eq!(cli(&["new", p(&song)], "").code, OK);
    let script = format!("track.import {}\n", bl_commands::quote(p(&tone)));
    let r = cli(&["script", p(&song), "-"], &script);
    assert_eq!(r.code, OK, "{}", r.err);

    let mix = d.path().join("mix.wav");
    let r = cli(&["render", p(&song), p(&mix)], "");
    assert_eq!(r.code, OK, "{}", r.err);
    assert!(r.out.contains("rendered \"mix.wav\": 1.0 s"), "{}", r.out);
    assert!(!r.out.contains("left out"), "{}", r.out);
    let all: Vec<i32> = hound::WavReader::open(&mix)
        .unwrap()
        .samples::<i32>()
        .map(|s| s.unwrap())
        .collect();
    assert_eq!(all.len(), 2 * 48_000);
    for (i, s) in all.chunks(2).enumerate() {
        assert_eq!(s, [x(i as i32); 2], "at {i}");
    }

    // The file is somebody's now.
    let r = cli(&["render", p(&song), p(&mix)], "");
    assert!(r.code == FAILED && r.err.contains("--replace"), "{}", r.err);
    let more =
        "track.add instrument Keys\ninstrument.set Keys synth\ntrack.add aux X\ninsert.add X eq\n";
    assert_eq!(cli(&["script", p(&song), "-"], more).code, OK);
    let r = cli(&["render", p(&song), p(&mix), "--replace"], "");
    assert!(
        r.out
            .contains("left out: instrument tracks (1); plugins it doesn't run (eq)"),
        "{}",
        r.out
    );
}

/// Names people (and hostile files) give things come back as they were: typed,
/// saved, opened again, and as the name of the song's folder.
#[test]
fn awkward_names_survive_a_save() {
    let dir = tempfile::tempdir().unwrap();
    // What no Windows disk takes in a file's name stays out of the folder's.
    let folder = dir
        .path()
        .join("It's `my` $HOME & 100% (co); song.backline");
    let folder = folder.to_str().unwrap();
    let names = [
        "It's",
        "say \"hi\"",
        "ends in \"",
        "back\\slash\\",
        "`tick` $HOME %PATH%",
        "--in",
        "--in Drums",
        "a  b",
        "<b>&amp;</b>",
        "{\"json\": [1]}",
        "\u{e9}t\u{e9} \u{1f3b8} \u{65e5}\u{672c}",
        "null",
    ];
    let title = "It's \"so\" \\ <x>";
    let script: String = (names.iter())
        .map(|n| format!("track.add audio {}\n", bl_commands::quote(n)))
        .collect();
    let file = dir.path().join("lines.txt");
    std::fs::write(&file, script).unwrap();
    let lines = file.to_str().unwrap();
    assert_eq!(cli(&["new", folder, "--title", title], "").code, OK);
    let r = cli(&["script", folder, lines], "");
    assert_eq!(r.code, OK, "{}{}", r.out, r.err);
    // And one by one, as a shell hands them over: a name with a space in it
    // isn't an option there either.
    let r = cli(&["run", folder, "track.rename", "null", "--not one"], "");
    assert_eq!(r.code, OK, "{}{}", r.out, r.err);
    let (b, _) = bl_project::ProjectBundle::open(folder, None).unwrap();
    let s = b.project().snapshot();
    let found: Vec<&str> = s.walk().iter().map(|(_, n)| n.name.as_str()).collect();
    for n in names.iter().filter(|n| **n != "null").chain(&["--not one"]) {
        assert!(found.contains(n), "{n:?} isn't in {found:?}");
    }
    assert_eq!(s.title, title);
}
