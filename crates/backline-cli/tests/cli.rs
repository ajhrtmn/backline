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
    let app = bl_project::ProjectBundle::create(&song, "Busy", Some(1)).unwrap();
    let r = cli(&["run", p(&song), "track.add", "audio", "X"], "");
    assert_eq!(r.code, FAILED);
    assert!(r.err.contains("open in Backline"), "{}", r.err);
    assert!(cli(&["doctor", p(&song)], "")
        .out
        .contains("open in Backline"));

    // The app crashes after an autosave newer than the saved song.
    std::thread::sleep(std::time::Duration::from_millis(30));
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
    assert!(r.out.contains("missing: Audio Files/"), "{}", r.out);

    fs::write(
        song.join("Project").join("assets.json"),
        format!(r#"{{"version":1,"assets":{{"a":{{"id":"a","hash":"{}","path":"../../x","kind":"audio","bytes":1}}}}}}"#, "0".repeat(64)),
    )
    .unwrap();
    let r = cli(&["doctor", p(&song)], "");
    assert!(r.out.contains("unsafe or damaged"), "{}", r.out);
    assert!(cli(&["doctor", p(d.path())], "")
        .out
        .contains("isn't a Backline project"));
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
