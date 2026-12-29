//! Commands end to end, as a person would type them.

use bl_commands::{run, CommandError, CommandLog, Context, Workspace};
use bl_model::Project;

const CTX: Context = Context {
    now_ms: 1_766_000_000_000,
};

fn ok(ws: &mut dyn Workspace, line: &str) -> String {
    match run(ws, line, &CTX) {
        Ok(o) => o.message,
        Err(e) => panic!("`{line}` failed: {e}"),
    }
}

fn err(ws: &mut dyn Workspace, line: &str) -> CommandError {
    run(ws, line, &CTX).expect_err(line)
}

#[test]
fn building_a_small_mix_by_typing() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "song.title \"Night Drive\"");
    ok(&mut p, "song.tempo 92");
    ok(&mut p, "track.add stack Drums");
    ok(&mut p, "track.add audio Kick --in Drums");
    ok(&mut p, "track.add audio Snare --in Drums");
    ok(&mut p, "track.add audio \"Lead Vox\"");
    ok(&mut p, "fader.set \"Lead Vox\" -3.5");
    ok(&mut p, "pan.set Snare L20");
    ok(&mut p, "mute Kick");
    ok(&mut p, "solo \"Lead Vox\" on");
    let s = p.snapshot();
    assert_eq!(
        (s.title.as_str(), s.tempo.start_bpm()),
        ("Night Drive", 92.0)
    );
    let drums = &s.roots[0];
    assert_eq!(drums.children.len(), 2);
    assert!(drums.children[0].mute);
    assert_eq!(drums.children[1].pan, -0.2);
    assert_eq!((s.roots[1].fader_db, s.roots[1].solo), (-3.5, true));

    let listing = ok(&mut p, "tracks");
    assert!(
        listing.contains("  Kick (audio_track)") && listing.contains("[M]"),
        "{listing}"
    );
    assert!(ok(&mut p, "info").contains("\"Night Drive\""));

    ok(&mut p, "undo");
    assert!(!p.snapshot().roots[1].solo, "undo takes back one command");
    ok(&mut p, "redo");
    assert!(p.snapshot().roots[1].solo);
}

#[test]
fn moving_renaming_deleting_and_paths() {
    let mut p = Project::new(Some(1)).unwrap();
    for l in [
        "track.add folder Gtrs",
        "track.add audio DI --in Gtrs",
        "track.add stack Drums",
        "track.add audio DI --in Drums",
    ] {
        ok(&mut p, l);
    }
    let e = err(&mut p, "mute DI").to_string();
    assert!(e.contains("Gtrs/DI") && e.contains("Drums/DI"), "{e}");
    ok(&mut p, "track.rename Drums/DI Room");
    ok(&mut p, "track.move Room --top --at 0");
    assert_eq!(p.snapshot().roots[0].name, "Room");
    ok(&mut p, "track.move Room --in Gtrs --at 99");
    assert_eq!(p.snapshot().roots[0].children[1].name, "Room");
    assert!(ok(&mut p, "track.delete Gtrs").contains("the 2 tracks inside it"));
    assert_eq!(p.snapshot().roots.len(), 1);
    assert!(err(&mut p, "track.move Drums --in Drums")
        .to_string()
        .contains("itself"));
}

#[test]
fn versions_by_name() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add audio Bass");
    ok(&mut p, "version.save \"first idea\"");
    ok(&mut p, "fader.set Bass -12");
    let m = ok(&mut p, "version.restore \"first idea\"");
    assert!(m.contains("Before restoring"), "{m}");
    assert_eq!(p.snapshot().roots[0].fader_db, 0.0);
    assert!(ok(&mut p, "version.list").contains("first idea"));
    assert!(err(&mut p, "version.restore nope")
        .to_string()
        .contains("no Version"));
    assert!(matches!(
        err(&mut p, "version.save \"  \""),
        CommandError::Usage { .. }
    ));
}

#[test]
fn mistakes_get_helpful_errors() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add audio Vox");
    assert!(matches!(
        err(&mut p, "fadr.set Vox 0"),
        CommandError::Unknown(_)
    ));
    assert!(matches!(
        err(&mut p, "fader.set Vox"),
        CommandError::Usage { .. }
    ));
    assert!(err(&mut p, "fader.set Vox loud")
        .to_string()
        .contains("should be a number"));
    assert!(err(&mut p, "fader.set Vox nan")
        .to_string()
        .contains("should be a number"));
    assert!(err(&mut p, "track.add kazoo X")
        .to_string()
        .contains("isn't a kind"));
    assert!(err(&mut p, "track.add audio Two Words")
        .to_string()
        .contains("quotes"));
    assert!(err(&mut p, "track.add audio X --in Vox")
        .to_string()
        .contains("only stacks"));
    assert!(err(&mut p, "track.add audio X --nope")
        .to_string()
        .contains("no --nope"));
    assert!(err(&mut p, "pan.set Vox L200")
        .to_string()
        .contains("pan should be"));
    assert!(err(&mut p, "mute Vox maybe")
        .to_string()
        .contains("on or off"));
    assert!(err(&mut p, "audio.import Vox x.wav")
        .to_string()
        .contains("project folder"));
    assert!(err(&mut p, "save").to_string().contains("project folder"));
    assert_eq!(
        ok(&mut p, "fader.set Vox 40"),
        "\"Vox\" fader +12.0 dB (as far as it goes)"
    );
    assert_eq!(ok(&mut p, "   "), "");
    assert_eq!(ok(&mut p, "# just a comment"), "");
    assert!(ok(&mut p, "help").contains("fader.set <track> <dB>"));
    assert!(ok(&mut p, "help pan").contains("L30"));
}

#[test]
fn a_log_replays_to_the_same_song() {
    let mut p = Project::new(Some(1)).unwrap();
    let mut log = CommandLog::default();
    for l in [
        "track.add stack Band",
        "track.add audio Bass --in Band",
        "tracks",
        "fader.set Bass -6",
        "version.save v1",
        "pan.set Bass R10",
        "version.restore v1",
        "undo",
        "help",
    ] {
        log.run(&mut p, l, &CTX).unwrap();
    }
    assert_eq!(log.lines().len(), 7, "only changes are logged");
    let mut q = Project::new(Some(1)).unwrap();
    let changed = CommandLog::replay(&mut q, &log.to_text(), &CTX).unwrap();
    assert_eq!(changed, 7);
    assert_eq!(q.snapshot(), p.snapshot());
    let e = CommandLog::replay(&mut q, "info\nmute Nobody\n", &CTX).unwrap_err();
    assert_eq!(e.line, 2);
}

#[test]
fn files_through_a_project_folder() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("loop.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&src, spec).unwrap();
    for i in 0..48_000 {
        w.write_sample(((i % 100) * 100) as i16).unwrap();
    }
    w.finalize().unwrap();
    let mut b =
        bl_project::ProjectBundle::create(d.path().join("F.backline"), "F", Some(1)).unwrap();
    ok(&mut b, "track.add audio Loop");
    let line = format!(
        "audio.import Loop {} --at 2s",
        bl_commands::quote(src.to_str().unwrap())
    );
    assert_eq!(
        ok(&mut b, &line),
        "placed 0:01.000 of audio on \"Loop\" at 0:02.000"
    );
    assert!(ok(&mut b, "assets.check").contains("all 1 files"));
    assert!(err(&mut b, "audio.import Loop missing.wav")
        .to_string()
        .contains("missing.wav"));
    assert!(err(&mut b, "audio.import Loop x.wav --at -3s")
        .to_string()
        .contains("--at should"));
    // The same second of audio, half as fast and lower.
    let src = bl_commands::quote(src.to_str().unwrap());
    assert_eq!(
        ok(
            &mut b,
            &format!("audio.import Loop {src} --at 10s --speed 50 --transpose -2")
        ),
        "placed 0:02.000 of audio on \"Loop\" at 0:10.000 (-2 st · 50 %)"
    );
    ok(&mut b, &format!("audio.import Loop {src} --at 20s --fit"));
    for bad in [
        "--speed 5",
        "--speed fast",
        "--transpose 40",
        "--transpose 1.5",
        "--fit --speed 90",
    ] {
        err(&mut b, &format!("audio.import Loop {src} {bad}"));
    }
    ok(&mut b, "save");
}

#[test]
fn getting_ready_to_record() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add stack Drums");
    ok(&mut p, "track.add audio Kick --in Drums");
    assert_eq!(ok(&mut p, "song.meter 6/8"), "meter 6/8");
    assert_eq!(ok(&mut p, "song.key E minor"), "key E minor");
    assert_eq!(ok(&mut p, "key \"F#m\""), "key F# minor");
    assert_eq!(ok(&mut p, "click always"), "click always on");
    assert_eq!(ok(&mut p, "click.level -12"), "click level -12.0 dB");
    assert_eq!(ok(&mut p, "countin 2"), "count in 2 bars");
    assert_eq!(ok(&mut p, "arm Kick"), "\"Drums/Kick\" armed");
    assert!(ok(&mut p, "tracks").contains("[R]"));
    let info = ok(&mut p, "info");
    assert!(
        info.contains("6/8") && info.contains("F# minor") && info.contains("count-in 2"),
        "{info}"
    );

    // Mistakes say what's wrong and change nothing.
    for line in [
        "song.meter 4/3",
        "song.meter 0/4",
        "song.key H",
        "click loud",
        "countin 5",
        "countin 1.5",
        "countin -1",
        "arm Drums",
        "arm Nobody",
    ] {
        let e = err(&mut p, line).to_string();
        assert!(!e.is_empty(), "{line}");
    }
    let s = p.snapshot();
    assert_eq!(s.settings.count_in_bars, 2);
    assert!(!s.roots[0].armed, "stacks can't be armed");

    ok(&mut p, "song.key none");
    assert_eq!(p.snapshot().settings.key, None);
    ok(&mut p, "undo");
    assert!(p.snapshot().settings.key.is_some());
}

#[test]
fn editing_clips_by_typing() {
    use bl_model::{Clip, FadeShape};
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add audio \"Lead Vox\"");
    ok(&mut p, "track.add audio Gtr");
    let vox = p.snapshot().roots[0].id;
    // 48 kHz: a 4 s clip at 1 s.
    let id = p
        .add_clip(
            vox,
            &Clip {
                asset: "take1".into(),
                start: 48_000,
                length: 192_000,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(ok(&mut p, "clip.list").contains(&id.0));

    // By <track>#<n> and by id.
    ok(&mut p, "clip.trim \"Lead Vox\"#1 start 1.5s");
    ok(&mut p, &format!("clip.trim {} end 4s", id));
    let c = p.clip(&id).unwrap().1;
    assert_eq!((c.start, c.end(), c.offset), (72_000, 192_000, 24_000));

    let said = ok(&mut p, "clip.split \"Lead Vox\"#1 3s");
    assert!(said.contains("the right part is"), "{said}");
    assert_eq!(p.snapshot().roots[0].clips.len(), 2);

    ok(&mut p, "clip.fade \"Lead Vox\"#1 in 0.25s --shape s-curve");
    ok(&mut p, "clip.fade \"Lead Vox\"#2 out 0.5s");
    let first = p.clip(&id).unwrap().1;
    assert_eq!(
        (first.fade_in.length, first.fade_in.shape),
        (12_000, FadeShape::SCurve)
    );

    ok(&mut p, "clip.gain \"Lead Vox\"#1 -4.5");
    ok(&mut p, "clip.line \"Lead Vox\"#1 0=0 0.5s=-6 1s=0");
    assert_eq!(p.clip(&id).unwrap().1.gain_points.len(), 3);
    ok(&mut p, "clip.line \"Lead Vox\"#1");
    assert!(
        p.clip(&id).unwrap().1.gain_points.is_empty(),
        "no points flattens the line"
    );

    ok(&mut p, "clip.move \"Lead Vox\"#2 10s --to Gtr");
    let s = p.snapshot();
    assert_eq!((s.roots[0].clips.len(), s.roots[1].clips.len()), (1, 1));
    assert_eq!(s.roots[1].clips[0].start, 480_000);

    ok(&mut p, "clip.delete Gtr#1");
    assert!(p.snapshot().roots[1].clips.is_empty());
    ok(&mut p, "undo");
    assert_eq!(
        p.snapshot().roots[1].clips.len(),
        1,
        "undo brings a deleted clip back"
    );

    // Mistakes say what's wrong and change nothing.
    let before = p.snapshot();
    for line in [
        "clip.trim \"Lead Vox\"#9 start 1s",
        "clip.trim \"Lead Vox\"#1 middle 1s",
        "clip.trim \"Lead Vox\"#1 start 99s",
        "clip.split \"Lead Vox\"#1 0s",
        "clip.fade \"Lead Vox\"#1 in 1s --shape wobbly",
        "clip.fade \"Lead Vox\"#1 sideways 1s",
        "clip.gain \"Lead Vox\"#1 loud",
        "clip.line \"Lead Vox\"#1 1s",
        "clip.line \"Lead Vox\"#1 1s=nan",
        "clip.move \"Lead Vox\"#1 -1s",
        "clip.move nope 1s",
        "clip.delete \"\"",
    ] {
        let e = err(&mut p, line);
        assert!(!e.to_string().is_empty(), "{line}");
    }
    assert_eq!(p.snapshot(), before, "refused edits change nothing");
}

#[test]
fn edit_modes_from_the_command_line() {
    use bl_model::Clip;
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "song.tempo 120");
    ok(&mut p, "track.add audio Vox");
    let t = p.snapshot().roots[0].id;
    for start in [0, 48_000, 240_000] {
        p.add_clip(
            t,
            &Clip {
                asset: "a".into(),
                start,
                length: 48_000,
                offset: 96_000,
                ..Default::default()
            },
        )
        .unwrap();
    }
    let starts = |p: &Project| {
        let mut v: Vec<i64> = p.snapshot().roots[0]
            .clips
            .iter()
            .map(|c| c.start)
            .collect();
        v.sort();
        v
    };
    // Grid: a quarter note at 120 BPM is 24,000 samples.
    ok(&mut p, "clip.move Vox#3 250000 --mode grid");
    assert_eq!(starts(&p), vec![0, 48_000, 240_000]);
    ok(&mut p, "clip.move Vox#3 262000 --mode grid --grid 1/8");
    assert_eq!(starts(&p), vec![0, 48_000, 264_000]);
    // Shuffle delete closes the gap and says so.
    let said = ok(&mut p, "clip.delete Vox#1 --mode shuffle");
    assert!(said.contains("2 other clips moved"), "{said}");
    assert_eq!(starts(&p), vec![0, 216_000]);
    ok(&mut p, "undo");
    assert_eq!(
        starts(&p),
        vec![0, 48_000, 264_000],
        "one undo for the whole ripple"
    );
    // Nudge two clips together, by grid steps.
    ok(&mut p, "clip.nudge Vox#2,Vox#3 right 2 --grid 1/16");
    assert_eq!(starts(&p), vec![0, 60_000, 276_000]);
    ok(&mut p, "clip.nudge Vox#1 left");
    assert_eq!(starts(&p)[0], 0, "never before the start");
    // Shuffle trim carries the later clips.
    ok(&mut p, "clip.trim Vox#2 end 100000 --mode shuffle");
    assert_eq!(starts(&p), vec![0, 60_000, 268_000]);
    let said = ok(&mut p, "clip.duplicate Vox#1 2");
    assert!(said.contains("2 times"), "{said}");
    assert_eq!(starts(&p)[..3], [0, 48_000, 60_000]);

    let before = p.snapshot();
    for line in [
        "clip.move Vox#1 1s --mode sideways",
        "clip.move Vox#1 1s --grid 1/7",
        "clip.nudge Vox#1 up",
        "clip.nudge Vox#1 left 0",
        "clip.nudge , left",
        "clip.duplicate Vox#1 99",
        "clip.trim Vox#1 end 0 --mode shuffle",
    ] {
        let e = err(&mut p, line);
        assert!(!e.to_string().is_empty(), "{line}");
    }
    assert_eq!(p.snapshot(), before, "refused edits change nothing");
}

#[test]
fn routing_by_typing() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add audio Vox");
    ok(&mut p, "track.add aux Verb");
    ok(&mut p, "track.add stack Drums");
    ok(&mut p, "track.add audio Kick --in Drums");
    assert!(ok(&mut p, "track.input Vox 3-4").contains("In 3-4"));
    assert!(ok(&mut p, "input Kick none").contains("No input"));
    assert!(err(&mut p, "track.input Vox 2-4")
        .to_string()
        .contains("pair"));
    assert!(!err(&mut p, "track.input Drums 1").to_string().is_empty());
    assert!(ok(&mut p, "send.set Vox Verb -12").contains("-12.0 dB"));
    assert!(ok(&mut p, "send Vox Verb -6dB --pre").contains("before the fader"));
    assert!(err(&mut p, "send.set Verb Verb")
        .to_string()
        .contains("itself"));
    assert!(err(&mut p, "send.set Vox Kick").to_string().contains("bus"));
    assert!(err(&mut p, "send.set Vox Verb loud")
        .to_string()
        .contains("dB"));
    assert!(ok(&mut p, "track.output Verb Drums").contains("Drums"));
    assert!(err(&mut p, "send.set Drums Verb")
        .to_string()
        .contains("back into itself"));
    ok(&mut p, "track.output Verb main");
    assert!(ok(&mut p, "send.on Vox Verb").contains("is off"));
    ok(&mut p, "send Vox Verb -3 --pre");
    assert!(ok(&mut p, "send.on Vox Verb").contains("is on"));
    assert!(err(&mut p, "send.on Vox Kick")
        .to_string()
        .contains("no send"));
    ok(&mut p, "send.remove Vox Verb");
    assert!(err(&mut p, "send.remove Vox Verb")
        .to_string()
        .contains("no send"));
    // Undo puts a send back.
    ok(&mut p, "undo");
    let vox = p.snapshot().roots[0].clone();
    assert_eq!(vox.sends.len(), 1);
    assert_eq!(vox.input, bl_model::Input::Stereo(3));
}

#[test]
fn writing_a_bassline_by_typing() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add instrument Bass");
    ok(&mut p, "clip.new Bass 0 4s");
    assert!(ok(&mut p, "note.add Bass#1 C2 0 1/2 --vel 90").contains("C2 at 0 for 0.5 vel 90"));
    ok(&mut p, "note.add Bass#1 36 1 1/2");
    ok(&mut p, "note.add Bass#1 G1 2 1");
    ok(&mut p, "note.edit Bass#1 #3 --pitch Bb1 --length 3/4");
    let list = ok(&mut p, "note.list Bass#1");
    assert_eq!(list.lines().count(), 3, "{list}");
    assert!(
        list.lines().nth(2).unwrap().contains("A#1 at 2 for 0.75"),
        "{list}"
    );
    ok(&mut p, "note.remove Bass#1 #1,#2");
    assert_eq!(ok(&mut p, "note.list Bass#1").lines().count(), 1);
    ok(&mut p, "undo");
    assert_eq!(ok(&mut p, "note.list Bass#1").lines().count(), 3);
}

#[test]
fn stepping_in_chords_rests_and_ties() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add instrument Keys");
    // One beat long at 120 bpm: steps past the end grow it.
    ok(&mut p, "clip.new Keys 0 0.5s");
    let m = ok(&mut p, "note.step Keys#1 0 1/2 C4,E4,G4,E4 --vel 80");
    assert!(m.contains("C4 E4 G4 at beat 0"), "{m}");
    ok(&mut p, "note.step Keys#1 1/2 1/2 tie");
    ok(&mut p, "note.step Keys#1 2 1 F4");
    let list = ok(&mut p, "note.list Keys#1");
    assert_eq!(list.lines().count(), 4, "{list}");
    assert_eq!(list.matches("for 1 vel 80").count(), 3, "tied: {list}");
    let clip = &p.snapshot().roots[0].clips[0];
    assert!(clip.length >= 72_000, "grew to 3 beats: {}", clip.length);
    // One step, one undo.
    ok(&mut p, "undo");
    assert_eq!(ok(&mut p, "note.list Keys#1").lines().count(), 3);
    ok(&mut p, "scale.lock C major");
    assert!(ok(&mut p, "note.step Keys#1 3 1 C#4").contains("C4"));
    for bad in [
        "note.step Keys#1 0 1/2 tie",
        "note.step Keys#1 0 0 C4",
        "note.step Keys#1 0 1 ,",
        "note.step Keys#1 0 1 C4 --vel 0",
        "note.step Keys#1 -1 1 C4",
        "note.step Keys#1 0 1 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39",
        "note.step Keys#1 383999999t 2t C4",
        "note.step Keys#9 0 1 C4",
    ] {
        err(&mut p, bad);
    }
}

#[test]
fn capture_makes_one_clip_in_one_undo_step() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add instrument Keys");
    ok(&mut p, "track.add audio Vox");
    let m = ok(&mut p, "clip.capture Keys 2s 60:0:960:100,64:1920:480:70");
    assert!(m.contains("captured 2 notes"), "{m}");
    let c = p.snapshot().roots[0].clips[0].clone();
    assert_eq!((c.start, c.notes.len()), (96_000, 2));
    assert!(c.length >= 60_000, "fits the last note: {}", c.length);
    ok(&mut p, "undo");
    assert!(
        p.snapshot().roots[0].clips.is_empty(),
        "one undo takes it all"
    );
    for bad in [
        "clip.capture Vox 0 60:0:960:100",
        "clip.capture Keys 0 ,",
        "clip.capture Keys 0 60:0:960",
        "clip.capture Keys 0 128:0:960:100",
        "clip.capture Keys 0 60:-1:960:100",
        "clip.capture Keys 0 60:0:0:100",
        "clip.capture Keys 0 60:0:960:0",
        "clip.capture Keys 0 60:0:999999999999:100",
        "clip.capture Keys -5 60:0:960:100",
        "clip.capture Keys 0 x:y:z:w",
    ] {
        err(&mut p, bad);
    }
    assert!(
        p.snapshot().roots[0].clips.is_empty(),
        "refusals change nothing"
    );
}

#[test]
fn tightening_a_loose_part_then_loosening_it_again() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add instrument Keys");
    ok(&mut p, "clip.new Keys 0 4s");
    ok(&mut p, "note.add Keys#1 C4 0.07 1/2");
    ok(&mut p, "note.add Keys#1 E4 1.1 1/2");
    ok(&mut p, "note.add Keys#1 G4 1.9 1/2");
    assert!(ok(&mut p, "note.quantize Keys#1 1/4").contains("quantized 3 of 3"));
    let list = ok(&mut p, "note.list Keys#1");
    for at in ["at 0 ", "at 1 ", "at 2 "] {
        assert!(list.contains(at), "{at} in {list}");
    }
    assert!(ok(&mut p, "note.quantize Keys#1 1/4").contains("quantized 0 of 3"));
    let once = ok(&mut p, "note.humanize Keys#1 --seed 3 --notes #2,#3");
    assert!(once.contains("of 2 notes"), "{once}");
    let a = ok(&mut p, "note.list Keys#1");
    ok(&mut p, "undo");
    ok(&mut p, "note.humanize Keys#1 --seed 3 --notes #2,#3");
    assert_eq!(ok(&mut p, "note.list Keys#1"), a, "same seed, same notes");
    for bad in [
        "note.quantize Keys#1 1/7",
        "note.quantize Keys#1 --swing 80",
        "note.quantize Keys#1 --strength -1",
        "note.humanize Keys#1 --time 2",
        "note.humanize Keys#1 --notes #9",
    ] {
        err(&mut p, bad);
    }
}

#[test]
fn scale_lock_keeps_a_part_in_key() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add instrument Keys");
    ok(&mut p, "clip.new Keys 0 4s");
    ok(&mut p, "note.add Keys#1 C#4 0 1");
    err(&mut p, "scale.lock");
    err(&mut p, "note.toscale Keys#1");
    ok(&mut p, "song.key C major");
    assert!(ok(&mut p, "scale.lock").contains("C major"));
    assert!(
        ok(&mut p, "note.add Keys#1 F#4 1 1").contains("F4"),
        "snapped on the way in"
    );
    assert!(ok(&mut p, "note.toscale Keys#1").contains("moved 1 of 2"));
    assert!(
        ok(&mut p, "note.edit Keys#1 #1 --pitch Eb4").contains("D4"),
        "tie goes down"
    );
    assert!(ok(&mut p, "scale.lock A blues").contains("A blues"));
    assert!(
        ok(&mut p, "note.add Keys#1 Eb4 2 1").contains("D#4"),
        "the blue note stays"
    );
    for bad in [
        "scale.lock H dorian",
        "scale.lock D funky",
        "scale.lock D dorian extra",
    ] {
        err(&mut p, bad);
    }
    ok(&mut p, "scale.lock off");
    assert!(ok(&mut p, "note.add Keys#1 C#4 3 1").contains("C#4"));
}

#[test]
fn notes_are_refused_where_they_cant_go() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add audio Gtr");
    ok(&mut p, "track.add instrument Keys");
    assert!(err(&mut p, "clip.new Gtr 0 1s")
        .to_string()
        .contains("instrument track"));
    ok(&mut p, "clip.new Keys 0 1s");
    for bad in [
        "note.add Keys#1 H4 0 1",
        "note.add Keys#1 C4 -1 1",
        "note.add Keys#1 C4 0 0",
        "note.add Keys#1 C4 0 1 --vel 0",
        "note.add Keys#2 C4 0 1",
        "note.edit Keys#1 #1 --pitch D4",
        "note.remove Keys#1 #9",
    ] {
        let e = err(&mut p, bad).to_string();
        assert!(!e.is_empty(), "{bad}");
    }
}

#[test]
fn a_new_instrument_track_plays_the_stock_synth_and_its_knobs_turn() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add instrument Keys");
    let s = p.snapshot();
    let ins = s.roots[0].instrument.clone().expect("the stock synth");
    assert_eq!(ins.kind, "synth");
    assert!(ok(&mut p, "instrument.param Keys cutoff 800").contains("cutoff: 800 Hz"));
    assert!(ok(&mut p, "instrument.param Keys osc1 square").contains("Square"));
    assert!(ok(&mut p, "instrument.param Keys reso 900").contains("as far as it goes"));
    assert!(err(&mut p, "instrument.param Keys wobble 1")
        .to_string()
        .contains("has no setting"));
    ok(&mut p, "instrument.bypass Keys on");
    assert!(p.snapshot().roots[0].instrument.as_ref().unwrap().bypass);
    ok(&mut p, "instrument.remove Keys");
    assert!(err(&mut p, "instrument.param Keys cutoff 1")
        .to_string()
        .contains("no instrument"));
    ok(&mut p, "instrument.set Keys synth");
    assert!(err(&mut p, "instrument.set Keys kazoo")
        .to_string()
        .contains("stock ones"));
    ok(&mut p, "track.add audio Gtr");
    assert!(err(&mut p, "instrument.set Gtr synth")
        .to_string()
        .contains("instrument track"));
    assert!(ok(&mut p, "instruments").contains("synth"));
}

#[test]
fn midi_fx_go_on_instrument_tracks_in_order_and_their_settings_are_checked() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add instrument Keys");
    assert!(ok(&mut p, "midifx.add Keys arp").contains("MIDI FX 1: Arpeggiator"));
    assert!(ok(&mut p, "midifx.add Keys Chord --slot 1").contains("MIDI FX 1: Chord"));
    assert!(ok(&mut p, "midifx.param Keys 2 rate 1/8T").contains("rate: 1/8T"));
    assert!(ok(&mut p, "midifx.param Keys 1 shape min7").contains("Min7"));
    assert!(ok(&mut p, "midifx.param Keys 1 inversion 9").contains("as far as it goes"));
    ok(&mut p, "midifx.bypass Keys 2");
    let fx = p.snapshot().roots[0].midi_fx.clone();
    assert_eq!(
        fx.iter().map(|f| f.kind.as_str()).collect::<Vec<_>>(),
        ["chord", "arp"]
    );
    assert!(fx[1].bypass && fx[1].param("rate") == Some(2.0));
    for bad in [
        "midifx.add Keys kazoo",
        "midifx.param Keys 3 rate 1",
        "midifx.param Keys 0 rate 1",
        "midifx.param Keys 1 wobble 1",
        "midifx.remove Keys 4",
        "midifx.add Keys arp --slot zero",
    ] {
        err(&mut p, bad);
    }
    ok(&mut p, "midifx.add Keys velocity");
    ok(&mut p, "midifx.add Keys transpose");
    assert!(err(&mut p, "midifx.add Keys transpose")
        .to_string()
        .contains("at most 4"));
    assert!(ok(&mut p, "midifx.remove Keys 1").contains("Chord"));
    ok(&mut p, "track.add audio Gtr");
    assert!(err(&mut p, "midifx.add Gtr arp")
        .to_string()
        .contains("instrument track"));
    assert!(ok(&mut p, "midifx.list").contains("arp (Arpeggiator)"));
    // A window command: refused here, understood by a window.
    for line in ["insert.open master 1", "instrument.open Keys"] {
        assert!(
            err(&mut p, line).to_string().contains("Backline window"),
            "{line}"
        );
    }
    assert!(err(&mut p, "pads on")
        .to_string()
        .contains("Backline window"));
    assert!(matches!(
        bl_commands::window_command("pads --sevenths on --inversion 2"),
        Some(Ok(bl_commands::WindowChange::ChordPads {
            on: None,
            sevenths: Some(true),
            inversion: Some(2),
            octave: None
        }))
    ));
    assert!(matches!(
        bl_commands::window_command("pads --octave 99"),
        Some(Err(_))
    ));
}

#[test]
fn installed_plugins_go_in_by_a_readable_id() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add instrument Keys");
    assert!(ok(&mut p, "instrument.set Keys \"ext:VST3:Odin 2\"").contains("plays Odin 2 (VST3)"));
    assert_eq!(
        p.snapshot().roots[0].instrument.as_ref().unwrap().kind,
        "ext:VST3:Odin 2"
    );
    assert!(err(&mut p, "instrument.param Keys cutoff 1")
        .to_string()
        .contains("own window"));
    ok(&mut p, "track.add audio Gtr");
    assert!(
        ok(&mut p, "insert.add Gtr \"ext:CLAP:Room Verb\"").contains("insert 1: Room Verb (CLAP)")
    );
    ok(&mut p, "insert.match Gtr 1 on");
    assert!(p.snapshot().roots[1].inserts[0].gain_match);
    for bad in [
        "insert.add Gtr ext:",
        "insert.add Gtr \"ext:V S:x\"",
        "instrument.set Keys ext:VST3:",
    ] {
        err(&mut p, bad);
    }
}

#[test]
fn every_insert_blends_by_hand_by_lane_and_by_modulator() {
    let mut p = Project::new(Some(1)).unwrap();
    for l in [
        "track.add instrument Vox",
        "instrument.set Vox synth",
        "insert.add Vox delay",
        "insert.add Vox compressor",
        "insert.add Vox \"ext:VST3:Glue\"",
        "insert.add master limiter",
    ] {
        ok(&mut p, l);
    }
    assert!(ok(&mut p, "insert.mix Vox 2 40%").contains("blend 40%"));
    assert!(ok(&mut p, "insert.mix Vox 3 33.333").contains("blend 33.33%"));
    assert!(ok(&mut p, "insert.mix master 1 140").contains("100% (as far as it goes)"));
    let mix = |p: &Project| -> Vec<f64> {
        let s = p.snapshot();
        s.roots[0].inserts.iter().map(|i| i.mix).collect()
    };
    assert_eq!(mix(&p), [100.0, 40.0, 33.333]);
    for bad in [
        "Vox 2 nan",
        "Vox 2 x",
        "Vox 4 50",
        "Vox 0 50",
        "Nobody 1 50",
        "Vox 2 inf",
    ] {
        err(&mut p, &format!("insert.mix {bad}"));
    }
    // A delay's own mix is another setting; a plugin's lane keeps to 0..100.
    ok(&mut p, "auto.draw Vox 1.mix 1.1=0.5");
    ok(&mut p, "auto.draw Vox 1.blend 1.1=50");
    ok(&mut p, "auto.draw Vox 2.Blend 1.1=20,2.1=80");
    ok(&mut p, "auto.draw Vox 3.blend 1.1=250");
    err(&mut p, "auto.draw Vox instrument.blend 1.1=50");
    let said = ok(&mut p, "auto.list Vox");
    for name in ["Delay Mix", "Delay Blend", "Compressor Blend", "Glue Blend"] {
        assert!(said.contains(name), "{name}: {said}");
    }
    assert!(ok(&mut p, "auto.points Vox 3.blend").contains("100"));
    assert_eq!(
        bl_commands::moved_to("insert.mix Vox 2 30"),
        Some(("Vox".into(), "2.insert:mix".into(), Some("30".into())))
    );
    ok(&mut p, "mod.add Vox 2 lfo");
    ok(&mut p, "mod.target Vox 2 1 blend 25");
    assert!(ok(&mut p, "mod.list Vox 2").contains("blend 25%"));
    ok(&mut p, "mod.add Vox instrument lfo");
    err(&mut p, "mod.target Vox instrument 1 blend 25");
}

#[test]
fn clips_mute_and_take_colours_and_tracks_turn_off() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add audio Vox");
    ok(&mut p, "track.add folder Band");
    ok(&mut p, "track.add audio Gtr --in Band");
    let vox = p.snapshot().roots[0].id;
    for start in [0, 96_000] {
        p.add_clip(
            vox,
            &bl_model::Clip {
                asset: "a1".into(),
                start,
                length: 48_000,
                ..Default::default()
            },
        )
        .unwrap();
    }
    let ids: Vec<String> = p.snapshot().roots[0]
        .clips
        .iter()
        .map(|c| c.id.to_string())
        .collect();
    // Mute: both, then flip back (all muted -> unmute), one undo step each.
    ok(&mut p, &format!("clip.mute {},{} on", ids[0], ids[1]));
    assert!(p.snapshot().roots[0].clips.iter().all(|c| c.muted));
    ok(&mut p, &format!("clip.mute {},{}", ids[0], ids[1]));
    assert!(p.snapshot().roots[0].clips.iter().all(|c| !c.muted));
    ok(&mut p, &format!("clip.mute {}", ids[0]));
    assert!(p.snapshot().roots[0].clips[0].muted);
    assert!(p.undo().unwrap());
    assert!(!p.snapshot().roots[0].clips[0].muted);
    // Moving or trimming a muted clip keeps it muted.
    ok(&mut p, &format!("clip.mute {} on", ids[0]));
    ok(&mut p, &format!("clip.gain {} -3", ids[0]));
    assert!(p.snapshot().roots[0].clips[0].muted);
    // Colours by name, number or auto.
    ok(&mut p, &format!("clip.colour {} violet", ids[1]));
    assert_eq!(p.snapshot().roots[0].clips[1].colour, 5);
    ok(&mut p, &format!("clip.color {} 2", ids[1]));
    assert_eq!(p.snapshot().roots[0].clips[1].colour, 2);
    ok(&mut p, &format!("clip.colour {} auto", ids[1]));
    assert_eq!(p.snapshot().roots[0].clips[1].colour, 0);
    for bad in [
        "clip.colour nope red",
        &format!("clip.colour {} mauve", ids[1]),
        &format!("clip.colour {} 7", ids[1]),
        &format!("clip.mute {},nope on", ids[1]),
    ] {
        err(&mut p, bad);
    }
    assert_eq!(
        p.snapshot().roots[0].clips[1].colour,
        0,
        "a refused list changes nothing"
    );
    // Track on/off: a stack off turns off what's in it.
    ok(&mut p, "track.active Band off");
    let s = p.snapshot();
    assert!(!s.roots[1].active && s.roots[1].children[0].active);
    assert!(!s.roots[1].children[0].on(s.roots[1].on(true)));
    ok(&mut p, "track.active Vox");
    assert!(!p.snapshot().roots[0].active, "flips");
    ok(&mut p, "track.active Vox on");
    ok(&mut p, "track.active Band on");
    assert!(p.snapshot().roots.iter().all(|n| n.active));
    err(&mut p, "track.active Nobody off");
    err(&mut p, "track.active Vox maybe");
    // Saved and loaded, all of it stays.
    ok(&mut p, "track.active Band off");
    ok(&mut p, &format!("clip.colour {} red", ids[1]));
    let q = Project::load(&p.save().unwrap(), Some(2)).unwrap();
    let s = q.snapshot();
    assert!(!s.roots[1].active && s.roots[0].clips[0].muted && s.roots[0].clips[1].colour == 6);
}

#[test]
fn plugins_reorder_everywhere_midi_fx_inserts_and_the_master() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add instrument Keys");
    for fx in ["arp", "chord", "velocity"] {
        ok(&mut p, &format!("midifx.add Keys {fx}"));
    }
    let kinds = |p: &Project| -> Vec<String> {
        p.snapshot().roots[0]
            .midi_fx
            .iter()
            .map(|f| f.kind.clone())
            .collect()
    };
    assert!(ok(&mut p, "midifx.move Keys 3 1").contains("moved to 1"));
    assert_eq!(kinds(&p), ["velocity", "arp", "chord"]);
    // A "to" past the end lands last; bad slots change nothing.
    ok(&mut p, "midifx.move Keys 1 4");
    assert_eq!(kinds(&p), ["arp", "chord", "velocity"]);
    for bad in [
        "midifx.move Keys 4 1",
        "midifx.move Keys 0 1",
        "midifx.move Keys x 1",
        "midifx.move Nobody 1 2",
    ] {
        err(&mut p, bad);
    }
    assert_eq!(kinds(&p), ["arp", "chord", "velocity"]);
    ok(&mut p, "undo");
    assert_eq!(kinds(&p), ["velocity", "arp", "chord"]);
    // Inserts on a track and on the master move the same way.
    ok(&mut p, "insert.add Keys compressor");
    ok(&mut p, "insert.add Keys eq");
    ok(&mut p, "insert.move Keys 2 1");
    let first = p.snapshot().roots[0].inserts[0].kind.clone();
    assert_eq!(first, "eq");
    ok(&mut p, "insert.add master compressor");
    ok(&mut p, "insert.add master limiter");
    ok(&mut p, "insert.move master 2 1");
    assert_eq!(p.master_inserts()[0].kind, "limiter");
}

#[test]
fn send_presets_add_wet_returns_and_sends_in_one_step() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "tempo 100");
    ok(&mut p, "track.add audio Vox");
    ok(&mut p, "track.add audio Gtr");
    assert!(ok(&mut p, "sends.add").contains("space"));
    let said = ok(&mut p, "sends.add space --from Vox,Gtr,Vox --level -10");
    assert!(
        said.contains("\"Plate\" and \"Delay 1/4\"") && said.contains("2 tracks"),
        "{said}"
    );
    let s = p.snapshot();
    let plate = s.roots.iter().find(|n| n.name == "Plate").unwrap();
    let delay = s.roots.iter().find(|n| n.name == "Delay 1/4").unwrap();
    assert_eq!(plate.kind, bl_model::NodeKind::AuxTrack);
    assert_eq!(plate.inserts[0].kind, "reverb");
    assert_eq!(plate.inserts[0].param("dry"), Some(0.0));
    // A quarter note at 100 BPM.
    assert!((delay.inserts[0].param("length").unwrap() - 600.0).abs() < 0.01);
    let vox = s.roots.iter().find(|n| n.name == "Vox").unwrap();
    assert_eq!(vox.sends.len(), 2);
    assert!(vox.sends.iter().all(|x| (x.level_db + 10.0).abs() < 1e-9));
    // Again: new names, not doubled tracks.
    ok(&mut p, "sends.add plate");
    assert!(p.snapshot().roots.iter().any(|n| n.name == "Plate 2"));
    // One undo takes a whole preset back.
    ok(&mut p, "undo");
    ok(&mut p, "undo");
    let s = p.snapshot();
    assert!(s
        .roots
        .iter()
        .all(|n| n.kind != bl_model::NodeKind::AuxTrack));
    assert!(s.roots.iter().all(|n| n.sends.is_empty()));
    // Mistakes change nothing.
    for bad in [
        "sends.add hall",
        "sends.add plate --from Nobody",
        "sends.add plate --level 40",
        "sends.add plate --level nan",
    ] {
        err(&mut p, bad);
    }
    assert_eq!(p.snapshot().roots.len(), 2);
}

#[test]
fn sidechains_key_compressors_and_gates_but_never_loop() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add stack Drums");
    ok(&mut p, "track.add audio Kick --in Drums");
    ok(&mut p, "track.add audio Bass");
    ok(&mut p, "insert.add Bass compressor");
    ok(&mut p, "insert.add Bass eq");
    ok(&mut p, "insert.add Kick gate");
    assert!(ok(&mut p, "insert.sidechain Bass 1 Drums/Kick").contains("listens to \"Drums/Kick\""));
    let by = |p: &Project, name: &str| {
        let s = p.snapshot();
        let id = s
            .walk()
            .into_iter()
            .find(|(_, n)| n.name == name)
            .unwrap()
            .1
            .id;
        s.find(id).unwrap().clone()
    };
    let key = |p: &Project| by(p, "Bass").inserts[0].sidechain;
    let kick = by(&p, "Kick").id;
    assert_eq!(key(&p), Some(kick));
    // Saved and loaded.
    let q = Project::load(&p.save().unwrap(), Some(2)).unwrap();
    assert_eq!(key(&q), Some(kick));
    // The kick's gate keyed from its own stack would hear itself.
    assert!(err(&mut p, "insert.sidechain Kick 1 Drums")
        .to_string()
        .contains("loop"));
    for bad in [
        "insert.sidechain Bass 2 Kick",
        "insert.sidechain Bass 1 Bass",
        "insert.sidechain Bass 9 Kick",
        "insert.sidechain Bass 1 Nobody",
        "insert.sidechain master 1 Kick",
    ] {
        err(&mut p, bad);
    }
    assert_eq!(key(&p), Some(kick));
    ok(&mut p, "insert.sidechain Bass 1 off");
    assert_eq!(key(&p), None);
    ok(&mut p, "undo");
    assert_eq!(key(&p), Some(kick));
    // The key moves with its insert, and a track that's gone leaves it unused.
    ok(&mut p, "insert.move Bass 1 2");
    assert_eq!(by(&p, "Bass").inserts[1].sidechain, Some(kick));
    ok(&mut p, "track.delete Drums/Kick");
    assert!(by(&p, "Bass").inserts[1].kind == "compressor");
}

#[test]
fn airwindows_effects_go_in_by_name_or_kind_and_clamp_their_settings() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add audio Gtr");
    ok(&mut p, "insert.add Gtr \"Purest Gain\"");
    ok(&mut p, "insert.add Gtr airwindows_air");
    ok(&mut p, "insert.add Gtr \"tape delay\"");
    let s = p.snapshot();
    let kinds: Vec<&str> = s.roots[0].inserts.iter().map(|i| i.kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "airwindows_purestgain",
            "airwindows_air",
            "airwindows_tapedelay"
        ]
    );
    // Settings are the plugin's own 0..1, by the catalogue's ids.
    ok(&mut p, "insert.set Gtr 1 gain 0.6");
    assert!((p.snapshot().roots[0].inserts[0].param("gain").unwrap() - 0.6).abs() < 1e-6);
    ok(&mut p, "insert.set Gtr 2 ktap22 0.25");
    assert_eq!(p.snapshot().roots[0].inserts[1].param("ktap22"), Some(0.25));
    // Out of range: clamped or refused, never stored outside 0..1.
    let _ = run(&mut p, "insert.set Gtr 1 gain 7", &CTX);
    let _ = run(&mut p, "insert.set Gtr 1 gain -3", &CTX);
    let g = p.snapshot().roots[0].inserts[0].param("gain").unwrap();
    assert!((0.0..=1.0).contains(&g), "{g}");
    // Hostile names.
    for bad in [
        "insert.add Gtr airwindows_nothing",
        "insert.add Gtr airwindows_",
        "insert.add Gtr \"Purest Gain\u{0}\"",
        "insert.set Gtr 1 dry 0.5",
    ] {
        let _ = err(&mut p, bad);
    }
    // Listed, and the error for an unknown name points there.
    let list = ok(&mut p, "plugins");
    assert_eq!(
        list.lines()
            .filter(|l| l.starts_with("airwindows_"))
            .count(),
        186
    );
    assert!(err(&mut p, "insert.add Gtr nothing")
        .to_string()
        .contains("186 Airwindows"));
}

#[test]
fn normalize_sets_clip_gain_from_the_audio_it_plays() {
    let d = tempfile::tempdir().unwrap();
    // Loud: 0.1 for the first half second, 0.5 after. Quiet: 0.25. Silent.
    let wav = |name: &str, f: &dyn Fn(usize) -> f32| {
        let src = d.path().join(name);
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&src, spec).unwrap();
        for i in 0..48_000 {
            w.write_sample(f(i)).unwrap();
            w.write_sample(-f(i)).unwrap();
        }
        w.finalize().unwrap();
        src
    };
    let loud = wav("loud.wav", &|i| if i < 24_000 { 0.1 } else { 0.5 });
    let quiet = wav("quiet.wav", &|_| 0.25);
    let silent = wav("silent.wav", &|_| 0.0);
    let mut b =
        bl_project::ProjectBundle::create(d.path().join("N.backline"), "N", Some(1)).unwrap();
    for (t, f) in [("L", &loud), ("Q", &quiet), ("S", &silent)] {
        ok(&mut b, &format!("track.add audio {t}"));
        ok(
            &mut b,
            &format!(
                "audio.import {t} {}",
                bl_commands::quote(f.to_str().unwrap())
            ),
        );
    }
    let id = |b: &bl_project::ProjectBundle, i: usize| {
        b.project().snapshot().roots[i].clips[0].id.0.clone()
    };
    let gain =
        |b: &bl_project::ProjectBundle, i: usize| b.project().snapshot().roots[i].clips[0].gain_db;
    let (l, q, s) = (id(&b, 0), id(&b, 1), id(&b, 2));
    let near = |a: f64, want: f64| assert!((a - want).abs() < 0.01, "{a} vs {want}");
    // Each to -1 dBFS.
    ok(&mut b, &format!("clip.normalize {l},{q}"));
    near(gain(&b, 0), -1.0 + 6.0206);
    near(gain(&b, 1), -1.0 + 12.0412);
    // One undo step for both.
    ok(&mut b, "undo");
    near(gain(&b, 0), 0.0);
    near(gain(&b, 1), 0.0);
    // Together: the same move for both, set by the loudest.
    ok(&mut b, &format!("normalize {l},{q} --together --to 0"));
    near(gain(&b, 0), 6.0206);
    near(gain(&b, 1), 6.0206);
    // Only what the clip plays: trimmed to the quiet first half.
    ok(&mut b, &format!("clip.trim {l} end 0.4s"));
    ok(&mut b, &format!("clip.normalize {l} --to -6"));
    near(gain(&b, 0), -6.0 + 20.0);
    // Silence is left alone, with a note.
    assert!(ok(&mut b, &format!("clip.normalize {s}")).contains("silent"));
    near(gain(&b, 2), 0.0);
    assert!(ok(&mut b, &format!("clip.normalize {q},{s}")).contains("1 silent"));
    // Hostile values.
    for bad in [
        format!("clip.normalize {q} --to 3"),
        format!("clip.normalize {q} --to -400"),
        format!("clip.normalize {q} --to nan"),
        format!("clip.normalize {q} --to loud"),
        "clip.normalize nothing".to_owned(),
        "clip.normalize ,,".to_owned(),
    ] {
        let _ = err(&mut b, &bad);
    }
    // No folder, no audio to read.
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add instrument Keys");
    ok(&mut p, "clip.new Keys 0 2s");
    let k = p.snapshot().roots[0].clips[0].id.0.clone();
    assert!(err(&mut p, &format!("clip.normalize {k}"))
        .to_string()
        .contains("no audio"));
}

#[test]
fn meters_read_pre_or_post_fader_and_undo_passes_over_it() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add audio Vox");
    ok(&mut p, "track.add stack Band");
    let pre = |p: &Project, i: usize| p.snapshot().roots[i].meter_pre;
    assert!(!pre(&p, 0), "post-fader by default");
    ok(&mut p, "fader.set Vox -6");
    assert!(ok(&mut p, "track.meter Vox pre").contains("before the fader"));
    assert!(pre(&p, 0));
    ok(&mut p, "meter.point Vox");
    assert!(!pre(&p, 0), "no word flips it");
    ok(&mut p, "track.meter Band pre-fader");
    assert!(pre(&p, 1), "stacks too");
    // Undo passes over it: the fader comes back, the meter choice stays.
    ok(&mut p, "undo");
    assert_eq!(p.snapshot().roots[0].fader_db, 0.0);
    assert!(pre(&p, 1));
    // Kept with the song.
    let again = Project::load(&p.save().unwrap(), Some(2)).unwrap();
    assert!(again.snapshot().roots[1].meter_pre);
    for bad in [
        "track.meter Vox sideways",
        "track.meter Nobody pre",
        "track.meter",
        "track.meter Vox pre extra",
    ] {
        let _ = err(&mut p, bad);
    }
    assert!(!pre(&p, 0));
}

#[test]
fn clips_loop_by_times_or_to_a_place() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "song.tempo 120");
    ok(&mut p, "track.add audio Drums");
    // One beat (half a second), and another clip far along.
    ok(&mut p, "clip.add Drums hit 0 0.5s");
    ok(&mut p, "clip.add Drums hit 10s 0.5s");
    let clip = |p: &Project, k: usize| p.snapshot().roots[0].clips[k].clone();

    let said = ok(&mut p, "clip.loop Drums#1 4");
    assert!(said.contains("plays 4 times"), "{said}");
    assert_eq!(
        (clip(&p, 0).length, clip(&p, 0).repeat.length),
        (96_000, 24_000)
    );
    assert!(ok(&mut p, "clip.list").contains("plays 4 times"));
    // Asking again counts from one time round, not from the looped length.
    ok(&mut p, "clip.loop Drums#1 2");
    assert_eq!(clip(&p, 0).length, 48_000);
    ok(&mut p, "clip.loop Drums#1 --to 1.75s");
    assert_eq!(clip(&p, 0).times(), 3.5);
    // On the grid, but a whole number of repeats is kept.
    ok(&mut p, "clip.loop Drums#1 --to 1.3s --mode grid --grid 1/4");
    assert_eq!(clip(&p, 0).length, 72_000);
    // Shuffle moves what follows along with the end.
    ok(&mut p, "clip.loop Drums#1 --to 2s --mode shuffle");
    assert_eq!(clip(&p, 1).start, 480_000 + 24_000);
    ok(&mut p, "undo");
    assert_eq!((clip(&p, 0).length, clip(&p, 1).start), (72_000, 480_000));
    // A split keeps both halves looping in step; off plays it once.
    ok(&mut p, "clip.split Drums#1 0.75s");
    let right = p.snapshot().roots[0]
        .clips
        .iter()
        .find(|c| c.start == 36_000)
        .cloned()
        .unwrap();
    assert_eq!((right.offset, right.repeat.length), (12_000, 24_000));
    let said = ok(&mut p, "clip.loop Drums#1 off");
    assert!(said.contains("once"), "{said}");
    assert!(!clip(&p, 0).is_looped());

    for bad in [
        "clip.loop Drums#1",
        "clip.loop Drums#1 0",
        "clip.loop Drums#1 1001",
        "clip.loop Drums#1 -2",
        "clip.loop Drums#1 two",
        "clip.loop Drums#1 2 --to 3s",
        "clip.loop Drums#1 --to nowhere",
        "clip.loop Drums#1 --to 9999999s",
        "clip.loop Nobody#1 2",
    ] {
        let before = p.snapshot();
        err(&mut p, bad);
        assert_eq!(p.snapshot().roots[0].clips, before.roots[0].clips, "{bad}");
    }
}

#[test]
fn the_monitor_switch_says_what_it_means_for_what_you_hear() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add stack Band");
    ok(&mut p, "track.add audio Vox --in Band");
    ok(&mut p, "track.add instrument Keys");
    assert!(ok(&mut p, "monitor Vox").contains("isn't heard while it records"));
    assert!(ok(&mut p, "monitor Vox").ends_with("is heard while it records"));
    let said = ok(&mut p, "track.monitor Band off");
    assert!(
        said.contains("the tracks in \"Band\" aren't heard"),
        "{said}"
    );
    let said = ok(&mut p, "monitor Vox on");
    assert!(said.contains("its stack's monitor switch is off"), "{said}");
    let e = err(&mut p, "monitor Keys off").to_string();
    assert!(e.contains("audio tracks and stacks"), "{e}");
    err(&mut p, "monitor Vox maybe");
    err(&mut p, "monitor Nobody");
}

#[test]
fn an_insert_is_copied_with_all_that_is_set_on_it() {
    let mut p = Project::new(Some(1)).unwrap();
    for l in [
        "track.add audio Vox",
        "track.add audio Kick",
        "track.add aux Room",
        "insert.add Vox compressor",
        "insert.add Vox gate",
        "insert.set Vox 1 threshold -31",
        "insert.mix Vox 1 40",
        "insert.match Vox 1 on",
        "insert.bypass Vox 1 on",
        "mod.add Vox 1 lfo ratio 0.3",
        "insert.sidechain Vox 1 Kick",
        "auto.draw Vox 1.threshold 0s=-40,1s=-10",
    ] {
        ok(&mut p, l);
    }
    let was = p.snapshot();
    let first = was.roots[0].inserts[0].clone();
    // Right after it; another track's end; before what's in a slot there.
    ok(&mut p, "insert.copy Vox 1");
    ok(&mut p, "insert.copy Vox 1 --to Room");
    ok(&mut p, "insert.copy Vox 3 1 --to Room");
    let s = p.snapshot();
    let kinds =
        |k: usize| -> Vec<&str> { s.roots[k].inserts.iter().map(|i| i.kind.as_str()).collect() };
    assert_eq!(kinds(0), ["compressor", "compressor", "gate"]);
    assert_eq!(kinds(2), ["gate", "compressor"]);
    for copy in [&s.roots[0].inserts[1], &s.roots[2].inserts[1]] {
        assert!(
            !copy.uid.is_empty() && copy.uid != first.uid,
            "one of its own"
        );
        let same = bl_model::Insert {
            uid: first.uid.clone(),
            ..copy.clone()
        };
        assert_eq!(same, first);
    }
    assert_eq!(s.roots[0].inserts[0], first);
    assert_eq!(
        s.roots[0].lanes, was.roots[0].lanes,
        "the lane moves only the first"
    );
    // Where its key would hear itself, or can't be, it goes without.
    let said = ok(&mut p, "insert.copy Vox 1 --to Kick");
    assert!(said.contains("without its sidechain"), "{said}");
    let said = ok(&mut p, "insert.copy Vox 1 1 --to master");
    assert!(said.contains("without its sidechain"), "{said}");
    assert_eq!(p.master_inserts()[0].kind, "compressor");
    // One step each.
    ok(&mut p, "undo");
    ok(&mut p, "undo");
    assert_eq!(p.snapshot(), s);
    for bad in [
        "insert.copy Vox 9",
        "insert.copy Vox 0",
        "insert.copy Vox 1 --to Nobody",
        "insert.copy Nobody 1",
    ] {
        err(&mut p, bad);
        assert_eq!(p.snapshot(), s, "{bad}");
    }
    // A full rack says so.
    while p.snapshot().roots[2].inserts.len() < bl_model::MAX_INSERTS {
        ok(&mut p, "insert.copy Room 1");
    }
    err(&mut p, "insert.copy Vox 1 --to Room");
}
