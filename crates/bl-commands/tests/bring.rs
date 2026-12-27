//! Bring over (M6 piece 14): a part of one Alternate or Version into
//! another. The random songs are in `sequences.rs`.

use bl_commands::{run, Context, Workspace};
use bl_model::{Clip, NodeSnapshot, Output, Project, ProjectSnapshot};
use bl_project::ProjectBundle;

const CTX: Context = Context {
    now_ms: 1_766_000_000_000,
};

fn ok(ws: &mut dyn Workspace, line: &str) -> String {
    match run(ws, line, &CTX) {
        Ok(o) => o.message,
        Err(e) => panic!("`{line}` failed: {e}"),
    }
}

fn err(ws: &mut dyn Workspace, line: &str) -> String {
    run(ws, line, &CTX).expect_err(line).to_string()
}

const BAR: i64 = 96_000;

/// A clip of a file by itself, over whole bars from 1.
fn put(ws: &mut dyn Workspace, track: &str, asset: &str, from: i64, to: i64) {
    let s = ws.project().snapshot();
    let t = named(&s, track).id;
    let c = Clip {
        asset: asset.into(),
        start: (from - 1) * BAR,
        length: (to - from) * BAR,
        offset: 48_000,
        ..Clip::default()
    };
    ws.project_mut().add_clip(t, &c).unwrap();
}

fn named<'a>(s: &'a ProjectSnapshot, name: &str) -> &'a NodeSnapshot {
    let all = s.walk();
    let found = all.iter().find(|(_, n)| n.name == name);
    found.unwrap_or_else(|| panic!("no {name}")).1
}

fn now(b: &ProjectBundle) -> ProjectSnapshot {
    b.project().snapshot()
}

/// Which file is heard in the middle of each of the first bars.
fn heard(s: &ProjectSnapshot, track: &str, bars: i64) -> String {
    let clips = &named(s, track).clips;
    let playing: Vec<Clip> = clips.iter().filter(|c| !c.muted).cloned().collect();
    let pieces = bl_model::layout(&playing, s.sample_rate).pieces;
    let at = |bar: i64| {
        let mid = bar * BAR + BAR / 2;
        let p = pieces.iter().find(|p| p.start <= mid && mid < p.end)?;
        playing
            .iter()
            .find(|c| c.id == p.clip)?
            .asset
            .chars()
            .next()
    };
    (0..bars).map(|b| at(b).unwrap_or('-')).collect()
}

/// Verse, chorus, verse; and an Alternate with another chorus.
fn song() -> (tempfile::TempDir, ProjectBundle) {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("Song.backline"), "Song", Some(1)).unwrap();
    for t in ["audio Vox", "audio Gtr", "instrument Keys", "stack Drums"] {
        ok(&mut b, &format!("track.add {t}"));
    }
    ok(&mut b, "track.add audio Kick --in Drums");
    ok(&mut b, "section.add Verse 1 3");
    ok(&mut b, "section.add Chorus 3 5");
    ok(&mut b, "section.add Outro 5 7");
    put(&mut b, "Vox", "a", 1, 7);
    put(&mut b, "Gtr", "a", 1, 7);
    put(&mut b, "Kick", "a", 1, 7);
    ok(&mut b, "alt.new Edit");
    (d, b)
}

#[test]
fn exit_test_a_chorus_from_another_alternate_and_nothing_else() {
    let (_d, mut b) = song();
    ok(&mut b, "range.delete --from 3.1 --to 5.1 --tracks Vox");
    put(&mut b, "Vox", "b", 3, 5);
    put(&mut b, "Vox", "c", 6, 7);
    ok(&mut b, "fader.set Vox -9");
    ok(&mut b, "alt Main");
    let was = now(&b);
    let said = ok(&mut b, "bring Edit --section chorus");
    assert!(
        said.contains("brought \"Chorus\" over from \"Edit\" to bars 3 to 4 (1 clip)"),
        "{said}"
    );
    assert!(said.contains("a take on \"Vox\""), "{said}");
    let s = now(&b);
    assert_eq!(heard(&s, "Vox", 7), "aabbaa-");
    assert_eq!(heard(&s, "Gtr", 7), "aaaaaa-");
    assert_eq!(
        named(&s, "Vox").fader_db,
        0.0,
        "a part brings what plays in it"
    );
    assert_eq!(s.sections, was.sections);
    // What isn't different wasn't touched.
    assert_eq!(named(&s, "Gtr"), named(&was, "Gtr"));
    // Both can be heard.
    assert_eq!(named(&s, "Vox").takes.len(), 1);
    ok(&mut b, "comp.promote Vox #1");
    assert_eq!(heard(&now(&b), "Vox", 7), "aaaaaa-");
    ok(&mut b, "undo");
    ok(&mut b, "undo");
    assert_eq!(now(&b), was, "one step");
    ok(&mut b, "redo");
    assert_eq!(now(&b), s);
    // Once more there's nothing to do, and nothing to undo.
    let said = ok(&mut b, "bring Edit --section Chorus");
    assert!(said.contains("already"), "{said}");
    assert_eq!(now(&b), s);
    ok(&mut b, "undo");
    assert_eq!(now(&b), was);
}

#[test]
fn the_song_before_is_kept_as_a_version() {
    let (_d, mut b) = song();
    put(&mut b, "Vox", "b", 3, 5);
    ok(&mut b, "alt Main");
    let was = now(&b);
    ok(&mut b, "bring Edit --track Vox");
    let v = b.project().versions();
    let v = v.last().unwrap();
    assert_eq!(
        v.name,
        "Before bringing \u{201c}Vox\u{201d} from \u{201c}Edit\u{201d}"
    );
    assert!(v.automatic);
    assert_eq!(b.project().snapshot_at(&v.id).unwrap(), was);
}

#[test]
fn a_section_of_another_length_moves_what_comes_after() {
    let (_d, mut b) = song();
    // Four bars of chorus there.
    ok(&mut b, "section.insert More 5 2");
    ok(&mut b, "section.remove More");
    ok(&mut b, "section.resize Chorus 3 7");
    put(&mut b, "Vox", "b", 3, 7);
    ok(&mut b, "alt Main");
    let was = now(&b);
    ok(&mut b, "bring Edit --section Chorus");
    let s = now(&b);
    assert_eq!(heard(&s, "Vox", 9), "aabbbbaa-");
    assert_eq!(heard(&s, "Kick", 9), "aaaa--aa-");
    let places = |s: &ProjectSnapshot| {
        let bar = |t: i64| t / 3_840 + 1;
        let one = |x: &bl_model::Section| (x.name.clone(), bar(x.from), bar(x.to));
        s.sections.iter().map(one).collect::<Vec<_>>()
    };
    let is = |n: &str, a, b| (n.to_owned(), a, b);
    assert_eq!(
        places(&s),
        [is("Verse", 1, 3), is("Chorus", 3, 7), is("Outro", 7, 9)]
    );
    ok(&mut b, "undo");
    assert_eq!(now(&b), was);

    // And a shorter one back into the long one.
    ok(&mut b, "alt Edit");
    let was = now(&b);
    ok(&mut b, "bring Main --section Chorus");
    let s = now(&b);
    assert_eq!(heard(&s, "Vox", 7), "aaaaaa-");
    assert_eq!(
        places(&s),
        [is("Verse", 1, 3), is("Chorus", 3, 5), is("Outro", 5, 7)]
    );
    // All four bars of it are in the take.
    let take = &named(&s, "Vox").takes[0];
    let long: i64 = take
        .clips
        .iter()
        .filter(|c| c.asset == "b")
        .map(|c| c.length)
        .max()
        .unwrap();
    assert!(long >= 4 * BAR, "{long}");
    ok(&mut b, "undo");
    assert_eq!(now(&b), was);
}

#[test]
fn a_section_this_song_does_not_have_gets_room() {
    let (_d, mut b) = song();
    ok(&mut b, "section.insert Bridge 5 1");
    put(&mut b, "Vox", "b", 5, 6);
    ok(&mut b, "alt Main");
    ok(&mut b, "bring Edit --section Bridge");
    let s = now(&b);
    assert_eq!(heard(&s, "Vox", 8), "aaaabaa-");
    let names: Vec<&str> = s.sections.iter().map(|x| &*x.name).collect();
    assert_eq!(names, ["Verse", "Chorus", "Bridge", "Outro"]);
    // Again where I say: a second one, with ids of its own.
    ok(&mut b, "bring Edit --section Bridge --at 1");
    let s = now(&b);
    assert_eq!(heard(&s, "Vox", 9), "baaaabaa-");
    let ids: std::collections::HashSet<_> = s.sections.iter().map(|x| x.id.clone()).collect();
    assert_eq!(ids.len(), 5);
    let clips: Vec<_> = s
        .walk()
        .iter()
        .flat_map(|(_, n)| n.clips.to_vec())
        .collect();
    let ids: std::collections::HashSet<_> = clips.iter().map(|c| c.id.clone()).collect();
    assert_eq!(ids.len(), clips.len(), "every clip has an id of its own");
    assert!(err(&mut b, "bring Edit --section Bridge --at 3").contains("in the middle of"));
}

#[test]
fn a_range_on_some_tracks_with_their_automation() {
    let (_d, mut b) = song();
    for t in ["Vox", "Gtr"] {
        put(&mut b, t, "b", 1, 7);
        ok(&mut b, &format!("auto.draw {t} volume 1.1=-12"));
    }
    ok(&mut b, "alt Main");
    ok(&mut b, "bring Edit --from 3.1 --to 5.1 --tracks Vox");
    let s = now(&b);
    assert_eq!(
        (heard(&s, "Vox", 6), heard(&s, "Gtr", 6)),
        ("aabbaa".into(), "aaaaaa".into())
    );
    assert!(named(&s, "Gtr").lanes.is_empty());
    let lane = &named(&s, "Vox").lanes[0];
    let grain = |bar: f64| s.tempo.grain_at((bar * BAR as f64) as i64);
    let at = |bar: f64| {
        let i = lane.points.partition_point(|p| p.at <= grain(bar));
        lane.points[i.max(1) - 1].value
    };
    assert_eq!((at(2.5), at(3.5)), (-12.0, -12.0));
    assert_eq!((at(1.0), at(5.0)), (0.0, 0.0), "{:?}", lane.points);
}

#[test]
fn a_track_with_all_that_is_on_it_and_the_bus_it_goes_to() {
    let (_d, mut b) = song();
    ok(&mut b, "track.add aux Plate");
    ok(&mut b, "track.add audio Strings");
    put(&mut b, "Strings", "b", 2, 4);
    ok(&mut b, "insert.add Plate utility");
    ok(&mut b, "insert.add Strings compressor");
    ok(&mut b, "insert.set Strings 1 ratio 8");
    ok(&mut b, "send.set Strings Plate -12");
    ok(&mut b, "fader.set Strings -5");
    ok(&mut b, "pan.set Strings L20");
    ok(&mut b, "auto.draw Strings volume 1.1=-12");
    let there = now(&b);
    ok(&mut b, "alt Main");
    let was = now(&b);
    let said = ok(&mut b, "bring Edit --track Strings");
    assert!(said.contains("2 tracks are new here"), "{said}");
    let s = now(&b);
    let (x, y) = (named(&s, "Strings"), named(&there, "Strings"));
    assert_eq!(
        (x.fader_db, x.pan, &x.inserts),
        (y.fader_db, y.pan, &y.inserts)
    );
    assert_eq!(x.sends[0].to, named(&s, "Plate").id);
    assert_eq!(x.lanes[0].points.len(), y.lanes[0].points.len());
    assert_eq!(named(&s, "Plate").inserts, named(&there, "Plate").inserts);
    assert_eq!(heard(&s, "Strings", 4), "-bb-");
    // It's known from here on: nothing twice, and a part goes to it.
    assert!(ok(&mut b, "bring Edit --track Strings").contains("already"));
    ok(&mut b, "alt Edit");
    put(&mut b, "Strings", "c", 3, 4);
    ok(&mut b, "alt Main");
    ok(&mut b, "bring Edit --from 3.1 --to 4.1");
    let after = now(&b);
    assert_eq!(after.roots.len(), s.roots.len());
    assert_eq!(heard(&after, "Strings", 4), "-bc-");
    ok(&mut b, "undo");
    ok(&mut b, "undo");
    assert_eq!(now(&b), was);
}

#[test]
fn a_stack_brings_its_tracks_and_leaves_those_only_here() {
    let (_d, mut b) = song();
    ok(&mut b, "track.add audio Snare --in Drums");
    put(&mut b, "Snare", "b", 1, 3);
    ok(&mut b, "fader.set Drums -4");
    ok(&mut b, "alt Main");
    ok(&mut b, "track.add audio Hat --in Drums");
    put(&mut b, "Hat", "h", 1, 3);
    ok(&mut b, "bring Edit --track Drums");
    let s = now(&b);
    let drums = named(&s, "Drums");
    let names: Vec<&str> = drums.children.iter().map(|n| &*n.name).collect();
    assert_eq!(
        (names, drums.fader_db),
        (vec!["Kick", "Snare", "Hat"], -4.0)
    );
    assert_eq!(heard(&s, "Hat", 2), "hh");
}

#[test]
fn a_route_that_would_loop_is_left_out_and_said() {
    let (_d, mut b) = song();
    ok(&mut b, "track.add aux One");
    ok(&mut b, "track.add aux Two");
    ok(&mut b, "alt.new Loops");
    ok(&mut b, "send.set One Two -6");
    ok(&mut b, "alt Edit");
    ok(&mut b, "send.set Two One -6");
    let said = ok(&mut b, "bring Loops --track One");
    assert!(
        said.contains("left out: the send of \"One\" to \"Two\""),
        "{said}"
    );
    let s = now(&b);
    assert_eq!(
        (named(&s, "One").sends.len(), named(&s, "Two").sends.len()),
        (0, 1)
    );
    // Going into a stack that isn't here: to the main output instead.
    ok(&mut b, "alt Loops");
    ok(&mut b, "track.add stack Far");
    ok(&mut b, "track.output Vox Far");
    ok(&mut b, "alt Edit");
    let said = ok(&mut b, "bring Loops --track Vox");
    assert!(said.contains("\"Vox\" going to \"Far\""), "{said}");
    assert_eq!(named(&now(&b), "Vox").output, Output::Main);
}

#[test]
fn a_song_in_another_tempo_comes_on_its_bars() {
    let (_d, mut b) = song();
    ok(&mut b, "song.tempo 90");
    ok(&mut b, "tempo.add 3 60");
    let s = now(&b);
    let vox = named(&s, "Vox").id;
    let (from, to) = (s.tempo.sample(8.0), s.tempo.sample(16.0));
    let c = Clip {
        asset: "b".into(),
        start: from,
        length: to - from,
        ..Clip::default()
    };
    b.project_mut().add_clip(vox, &c).unwrap();
    ok(&mut b, "alt Main");
    let was = now(&b);
    ok(&mut b, "bring Edit --section Chorus");
    let s = now(&b);
    assert_eq!(s.tempo, was.tempo, "the tempo is this song's");
    assert_eq!(heard(&s, "Vox", 7), "aabbaa-");
    ok(&mut b, "undo");
    assert_eq!(now(&b), was);
}

#[test]
fn from_a_version_too_and_nonsense_is_refused_in_words() {
    let mut p = Project::new(Some(1)).unwrap();
    ok(&mut p, "track.add audio Vox");
    put(&mut p, "Vox", "a", 1, 3);
    ok(&mut p, "version.save rough");
    ok(&mut p, "clip.delete Vox#1");
    ok(&mut p, "bring rough --track Vox");
    assert_eq!(heard(&p.snapshot(), "Vox", 3), "aa-");
    let was = p.snapshot();
    for (line, why) in [
        ("bring rough", "say one thing to bring"),
        ("bring rough --track Vox --section A", "say one thing"),
        ("bring rough --track Vox --at 3", "say one thing"),
        ("bring now --track Vox", "that's the song that's open"),
        ("bring nope --track Vox", "no Version or Alternate"),
        (
            "bring rough --track Gtr",
            "has no one track called \"Gtr\" (there's Vox)",
        ),
        ("bring rough --section A", "it has none"),
        ("bring rough --from 5.1 --to 2.1", "after --from"),
        ("bring rough --from x --to 2.1", "--from should look like"),
        ("bring rough --from 1.1", "--to is missing"),
        ("bring rough --from 1.1 --to 2.1 --tracks nope", "nope"),
    ] {
        let said = err(&mut p, line);
        assert!(said.contains(why), "{line}: {said}");
        assert_eq!(p.snapshot(), was, "{line}");
    }
    assert_eq!(p.versions().iter().filter(|v| v.automatic).count(), 1);
}

#[test]
fn a_track_that_was_deleted_here_comes_back() {
    let (_d, mut b) = song();
    ok(&mut b, "alt Main");
    ok(&mut b, "track.delete Drums");
    let was = now(&b);
    ok(&mut b, "bring Edit --track Drums");
    assert_eq!(heard(&now(&b), "Kick", 7), "aaaaaa-");
    ok(&mut b, "undo");
    assert_eq!(now(&b), was);
    ok(&mut b, "undo");
    assert_eq!(heard(&now(&b), "Kick", 7), "aaaaaa-");
    // The one that was there all along is that one again.
    assert!(ok(&mut b, "bring Edit --track Drums").contains("already"));
}

/// Found by the random songs: clips that learn their bars for a bring that
/// comes to nothing else.
#[test]
fn undo_takes_back_the_bring_and_not_what_was_before_it() {
    let mut p = Project::new(Some(7)).unwrap();
    ok(&mut p, "track.add instrument Keys");
    ok(&mut p, "section.add A 1 3");
    ok(&mut p, "clip.new Keys 11.79s 1s");
    let fork = p.save_version("fork", 1).unwrap();
    ok(&mut p, "song.tempo 20");
    p.save_version("there", 2).unwrap();
    p.restore_version(&fork.id, 3).unwrap();
    let was = p.snapshot();
    for _ in 0..2 {
        assert!(ok(&mut p, "bring there --section A").contains("already"));
        assert_eq!(p.snapshot(), was);
    }
    p.undo().unwrap();
    assert_eq!(p.snapshot().tempo.start_bpm(), 20.0, "undone: the restore");
}

/// Found by the random songs: a place is always in the song that's open, also
/// when the track is only in the other one, in another tempo.
#[test]
fn a_place_is_in_this_songs_time_whoever_has_the_track() {
    let (_d, mut b) = song();
    ok(&mut b, "track.add audio Strings");
    put(&mut b, "Strings", "b", 1, 9);
    ok(&mut b, "song.tempo 60");
    ok(&mut b, "alt Main");
    // Two seconds a bar here, four there.
    let line = "bring Edit --from 2s --to 4s --tracks Strings";
    assert!(ok(&mut b, line).contains("\"bar 2\""));
    assert_eq!(heard(&now(&b), "Strings", 4), "-b--");
    assert!(ok(&mut b, line).contains("already"));
}
