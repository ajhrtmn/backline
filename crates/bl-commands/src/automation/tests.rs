use crate::{run, Context};
use bl_edit::writing::cuts::Laid;
use bl_model::{LanePoint, Project};

fn song() -> Project {
    let mut p = Project::new(Some(1)).unwrap();
    for line in [
        "track.add audio Vox",
        "track.add aux Hall",
        "track.add folder All",
        "track.add instrument Keys",
        "instrument.set Keys synth",
        "midifx.add Keys arp",
        "insert.add Vox compressor",
        "insert.add Vox noise",
        "insert.add Vox ext:VST3:Thing",
        "send.set Vox Hall -12",
    ] {
        run(&mut p, line, &Context { now_ms: 0 }).unwrap();
    }
    p
}

fn say(p: &mut Project, line: &str) -> String {
    match run(p, line, &Context { now_ms: 0 }) {
        Ok(o) => o.message,
        Err(e) => format!("refused: {e}"),
    }
}

#[test]
fn a_lane_is_drawn_with_commands_that_say_what_they_did() {
    let mut p = song();
    for (line, said) in [
        ("auto.list Vox", "\"Vox\" has no automation"),
        ("auto.add Vox fader", "\"Vox\" fader has a lane"),
        ("auto.add Vox volume", "\"Vox\" fader has a lane already"),
        ("auto.points Vox fader", "\"Vox\" fader: no points yet"),
        (
            "auto.draw Vox fader 1.1=-6,5.1=0:fast,9.3=-inf:stairs8:-50",
            "\"Vox\" fader: 3 points drawn",
        ),
        (
            "auto.points Vox fader",
            "#1  1.1 -6.0 dB linear\n#2  5.1 0.0 dB fast\n#3  9.3 -inf dB stairs8 bent -50",
        ),
        ("auto.value Vox fader 5.1", "0.0 dB"),
        (
            "auto.point Vox fader #2 --at 3.1 --value -3",
            "\"Vox\" fader: 3.1 -3.0 dB fast",
        ),
        (
            "auto.point Vox fader #2 --at 3.1",
            "\"Vox\" fader: nothing to change",
        ),
        (
            "auto.point Vox fader all --shape s-curve",
            "\"Vox\" fader: 3 points changed",
        ),
        (
            "auto.draw Vox fader 2.1=0 --from 1.1 --to 4.1",
            "\"Vox\" fader: 2.1 0.0 dB linear",
        ),
        (
            "auto.points Vox fader",
            "#1  2.1 0.0 dB linear\n#2  9.3 -inf dB s-curve bent -50",
        ),
        (
            "auto.point.remove Vox fader #1",
            "\"Vox\" fader: 1 point removed",
        ),
        ("auto.on Vox fader", "\"Vox\" fader: lane off"),
        (
            "auto.on Vox fader off",
            "\"Vox\" fader: its lane is off already",
        ),
        (
            "auto.draw Vox pan 1.1=L30,2.1=r100",
            "\"Vox\" pan: 2 points drawn",
        ),
        ("auto.draw Vox mute 1.1=on", "\"Vox\" mute: 1.1 on linear"),
        (
            "auto.draw Vox send:Hall 1.1=-20",
            "\"Vox\" send to Hall: 1.1 -20.0 dB linear",
        ),
        (
            "auto.draw Vox 1.Ratio 1.1=4",
            "\"Vox\" Compressor Ratio: 1.1 4.00:1 linear",
        ),
        (
            "auto.draw Vox 2.colour 1.1=pink",
            "\"Vox\" Noise Colour: 1.1 Pink linear",
        ),
        (
            "auto.draw Vox \"3.some id\" 1.1=40%",
            "\"Vox\" Thing some id: 1.1 40.0% linear",
        ),
        (
            "auto.draw Keys instrument.cutoff 1.1=500",
            "\"Keys\" Synth Cutoff: 1.1 500 Hz linear",
        ),
        (
            "auto.draw master fader 1.1=-3",
            "\"master\" fader: 1.1 -3.0 dB linear",
        ),
    ] {
        assert_eq!(say(&mut p, line), said, "{line}");
    }
    assert!(say(&mut p, "auto.draw Keys midi1.rate 1.1=1").starts_with("\"Keys\" Arp"));
    let gone = "insert.remove Vox 1";
    say(&mut p, gone);
    let list = say(&mut p, "auto.list Vox");
    assert!(
        list.starts_with("fader  1 point  (off)\npan  2 points\n"),
        "{list}"
    );
    assert!(
        list.contains("ratio (its plugin isn't here)  1 point  (waiting for its plugin)"),
        "{list}"
    );
    say(&mut p, "undo");
    assert!(say(&mut p, "auto.list Vox").contains("Compressor Ratio  1 point"));
    assert_eq!(
        say(&mut p, "auto.remove Vox pan"),
        "\"Vox\" pan: lane removed"
    );
}

#[test]
fn what_cant_be_done_is_refused_with_a_way_on() {
    let mut p = song();
    say(&mut p, "auto.draw Vox fader 1.1=0,2.1=0");
    let was = p.snapshot();
    for (line, why) in [
        ("auto.draw Vox fader 5.1", "a point looks like"),
        ("auto.draw Vox fader x=1", "a place looks like"),
        ("auto.draw Vox fader 5.1=loud", "isn't a value"),
        ("auto.draw Vox fader 5.1=nan", "isn't a value"),
        ("auto.draw Vox fader 5.1=0:wobbly", "a shape is linear"),
        ("auto.draw Vox fader 5.1=0:stairs0", "a shape is linear"),
        ("auto.draw Vox fader 5.1=0:fast:900", "a bend is from"),
        ("auto.draw Vox fader 5.1=0:fast:1:1", "too much after"),
        ("auto.draw Vox fader 5.1=0,5.1=1", "same place"),
        (
            "auto.draw Vox fader 5.1=0 --from 2.1",
            "both --from and --to",
        ),
        (
            "auto.draw Vox fader 5.1=0 --from 3.1 --to 2.1",
            "after --from",
        ),
        ("auto.draw Vox wah 5.1=0", "a setting is fader"),
        ("auto.draw Vox 9.gain 5.1=0", "no plugin at"),
        ("auto.draw Vox 1.nope 5.1=0", "has no setting"),
        ("auto.draw All fader 5.1=0", "no sound of its own"),
        ("auto.draw master pan 5.1=0", "the master has a fader"),
        ("auto.point Vox fader #9 --value 0", "no point"),
        ("auto.point Vox fader all --at 5.1", "one point at a time"),
        ("auto.point Vox pan #1 --value 0", "no lane for its pan"),
        ("auto.remove Vox mute", "no lane"),
    ] {
        let said = say(&mut p, line);
        assert!(
            said.starts_with("refused") && said.contains(why),
            "{line}: {said}"
        );
    }
    assert_eq!(p.snapshot(), was);
}

#[test]
fn a_stretch_is_set_and_points_are_shaped() {
    let mut p = song();
    say(&mut p, "auto.draw Vox fader 1.1=-10,9.1=-10");
    let at = |p: &mut Project, place: &str| say(p, &format!("auto.value Vox fader {place}"));
    let was = p.snapshot();
    let said = say(
        &mut p,
        "auto.fill Vox fader -3 Vox pan L30 --from 3.1 --to 5.1",
    );
    assert!(
        said.starts_with("2 settings written from 3.1 to 5.1"),
        "{said}"
    );
    assert_eq!(at(&mut p, "4.1"), "-3.0 dB");
    assert_eq!(
        (at(&mut p, "2.4"), at(&mut p, "5.1")),
        ("-10.0 dB".into(), "-10.0 dB".into())
    );
    assert!(
        say(&mut p, "auto.value Vox pan 2.1").contains('C'),
        "as its knob stands"
    );
    say(&mut p, "undo");
    assert_eq!(p.snapshot(), was, "one undo step for both");
    // Points by where they are; up by a tenth of the travel and back.
    let said = say(&mut p, "auto.transform Vox fader 1.1..5.1 --offset 10");
    assert!(said.ends_with("1 point changed"), "{said}");
    assert_ne!(at(&mut p, "1.1"), "-10.0 dB");
    assert_eq!(at(&mut p, "9.1"), "-10.0 dB");
    say(&mut p, "auto.transform Vox fader #1 --offset -10");
    assert_eq!(at(&mut p, "1.1"), "-10.0 dB");
    let was = p.snapshot();
    for (line, why) in [
        (
            "auto.transform Vox fader 20.1..30.1 --offset 1",
            "no points in",
        ),
        ("auto.transform Vox fader all --offset 900", "percent"),
        ("auto.transform Vox fader all --scale nan", "percent"),
        ("auto.fill Vox fader -3", "say where"),
        ("auto.fill Vox fader -3 --from 5.1 --to 5.1", "after --from"),
        ("auto.fill Vox fader -3 Vox fader -4 --from 5.1", "twice"),
        ("auto.fill Vox fader -3 Vox pan --from 5.1", "what value"),
        ("auto.fill Vox fader loud --from 5.1", "isn't a value"),
        (
            "auto.fill Vox fader -3 --from 5.1 --over -1",
            "number of beats",
        ),
        (
            "auto.fill Vox fader -3 --from 5.1 --shape wobbly",
            "a shape is",
        ),
    ] {
        let said = say(&mut p, line);
        assert!(
            said.starts_with("refused") && said.contains(why),
            "{line}: {said}"
        );
    }
    assert!(say(&mut p, "auto.transform Vox fader all --offset 0").contains("nothing to change"));
    assert_eq!(p.snapshot(), was);
}

/// What a lane plays at a place, along its travel's own words.
fn at(p: &mut Project, what: &str, place: &str) -> String {
    say(p, &format!("auto.value {what} {place}"))
}

fn values(p: &mut Project, what: &str, from: i32, to: i32) -> Vec<String> {
    (from * 4..to * 4)
        .map(|k| {
            at(
                p,
                what,
                &format!("{}g", i64::from(k) * bl_model::GRAINS_PER_QUARTER),
            )
        })
        .collect()
}

#[test]
fn a_split_leaves_two_parts_of_the_same_curve() {
    let mut p = song();
    say(&mut p, "auto.draw Vox fader 1.1=-60,5.1=0:s-curve,9.1=-inf");
    let was = values(&mut p, "Vox fader", 0, 12);
    assert_eq!(
        say(&mut p, "auto.split Vox fader 7.1"),
        "\"Vox\" fader: split at 7.1"
    );
    assert!(say(&mut p, "auto.points Vox fader").contains("s-curve from 50% to 100% of it"));
    assert_eq!(values(&mut p, "Vox fader", 0, 12), was);
    assert_eq!(
        say(&mut p, "auto.split Vox fader 7.1"),
        "\"Vox\" fader: there's a point there already"
    );
    assert_eq!(
        say(&mut p, "auto.split Vox fader 2.1,6.1,11.1"),
        "\"Vox\" fader: split at 3 places"
    );
    assert_eq!(values(&mut p, "Vox fader", 0, 12), was);
    // A shape of its own is whole again.
    say(&mut p, "auto.point Vox fader all --shape fast");
    assert!(!say(&mut p, "auto.points Vox fader").contains("of it"));
    for line in [
        "auto.split Vox pan 1.1",
        "auto.split Vox fader",
        "auto.split Vox fader ,",
        "auto.split Vox fader x",
    ] {
        assert!(say(&mut p, line).starts_with("refused"), "{line}");
    }
}

#[test]
fn a_stretch_goes_along_the_song_to_another_track_and_to_another_setting() {
    let mut p = song();
    say(&mut p, "track.add audio Two");
    say(&mut p, "auto.draw Vox fader 1.1=-20,2.1=0:fast,3.1=-20");
    let was = values(&mut p, "Vox fader", 0, 4);
    let first = p.snapshot();
    assert_eq!(
        say(&mut p, "auto.copy Vox fader --from 1.3 --to 3.1 --at 9.3"),
        "\"Vox\" fader: 1.3 to 3.1 copied to 9.3"
    );
    let copied = values(&mut p, "Vox fader", 8, 12);
    assert_eq!(copied[2..7], was[2..7]);
    assert_eq!(values(&mut p, "Vox fader", 0, 4), was);
    p.undo().unwrap();
    assert_eq!(p.snapshot().roots, first.roots);
    // To another track, which had no lane: its own value around it.
    say(&mut p, "fader.set Two -6");
    say(
        &mut p,
        "auto.move Vox fader --from 1.3 --to 3.1 --at 5.3 --on Two",
    );
    assert_eq!(at(&mut p, "Two fader", "5.1"), "-6.0 dB");
    assert_eq!(at(&mut p, "Two fader", "7.2"), "-6.0 dB");
    assert_eq!(at(&mut p, "Two fader", "6.1"), "0.0 dB");
    // Where it was the line goes straight across, down to what's after it.
    assert_eq!(at(&mut p, "Vox fader", "3.1"), "-20.0 dB");
    let across = at(&mut p, "Vox fader", "2.1");
    assert!(across != "0.0 dB" && across != "-20.0 dB", "{across}");
    p.undo().unwrap();
    assert!(
        say(&mut p, "auto.list Two").contains("no automation"),
        "one step"
    );
    assert_eq!(values(&mut p, "Vox fader", 0, 4), was);
    // To another setting: as far along its own travel.
    say(
        &mut p,
        "auto.copy Vox fader --from 1.1 --to 4.1 --at 1.1 --for pan",
    );
    let travel = bl_edit::lanes::FADER;
    let snap = p.snapshot();
    let n = snap.roots.iter().find(|n| n.name == "Vox").unwrap();
    let pan = bl_model::find_lane(&n.lanes, &bl_model::LaneTarget::Pan).unwrap();
    let top = pan.points.iter().map(|x| x.value).fold(-1.0, f64::max);
    let there = bl_dsp::automation::Travel::Pan.to_pos(top);
    assert!((there - travel.to_pos(0.0)).abs() < 1e-6, "{there}");
    assert_eq!(
        say(&mut p, "auto.duplicate Vox fader --from 1.1 --to 3.1"),
        "\"Vox\" fader: 1.1 to 3.1 copied to 3.1"
    );
    let now = values(&mut p, "Vox fader", 0, 4);
    assert_eq!(now[..8], now[8..]);
    for line in [
        "auto.copy Vox fader --from 1.1 --to 2.1",
        "auto.copy Vox fader --from 2.1 --to 1.1 --at 5.1",
        "auto.copy Vox fader --at 5.1",
        "auto.copy Vox mute --from 1.1 --to 2.1 --at 5.1",
        "auto.copy Vox fader --from 1.1 --to 2.1 --at 5.1 --on Nobody",
        "auto.copy Vox fader --from 1.1 --to 2.1 --at 5.1 --for wah",
        "auto.move Vox fader --from 1.1 --to 2.1 --at 5.1 --on All",
    ] {
        assert!(say(&mut p, line).starts_with("refused"), "{line}");
    }
}

#[test]
fn what_is_cut_is_pasted_anywhere_and_nothing_else_is() {
    let mut p = song();
    say(&mut p, "auto.draw Vox fader 1.1=-20,2.1=0,3.1=-20");
    let was = p.snapshot();
    let lane = was.roots[0].lanes[0].clone();
    let map = was.tempo.clone();
    let q = 4 * bl_model::GRAINS_PER_QUARTER;
    let laid = Laid::new(&lane.points, bl_edit::lanes::FADER, 0.0, &map);
    let word = crate::paste_word(
        2 * q,
        bl_edit::writing::cuts::taken(&laid, (0, 2 * q), &bl_edit::lanes::FADER),
    );
    assert_eq!(
        say(&mut p, "auto.cut Vox fader --from 1.1 --to 3.1"),
        "\"Vox\" fader: cut from 1.1 to 3.1"
    );
    assert_eq!(at(&mut p, "Vox fader", "2.1"), "-20.0 dB");
    assert!(say(&mut p, "auto.cut Vox fader --from 5.1 --to 6.1").contains("no points there"));
    assert_eq!(
        say(&mut p, &format!("auto.paste Vox fader {word} --at 7.1")),
        "\"Vox\" fader: pasted at 7.1"
    );
    assert_eq!(at(&mut p, "Vox fader", "8.1"), "0.0 dB");
    say(&mut p, &format!("auto.paste master fader {word} --at 1.1"));
    assert_eq!(at(&mut p, "master fader", "2.1"), "0.0 dB");
    let s = p.snapshot();
    let points = |to, at| crate::paste_word(to, vec![LanePoint::new(at, 0.0)]);
    for bad in [
        "",
        "x",
        "AAAA",
        &points(0, 0),
        &points(5, 5),
        &points(-4, 0),
        &crate::paste_word(9, vec![]),
        // Found by the nightly on Dec 26, 2026: it took Backline down.
        "AQD5weDBgsX/xhgBLAECqAAAAAAAooeTswG9mr8AAAAAAAD4fwAAAAAAAPA/AIKAgOzXuAsAAAAA",
    ] {
        let bad = crate::quote(bad);
        assert!(
            say(&mut p, &format!("auto.paste Vox fader {bad} --at 1.1")).starts_with("refused"),
            "{bad}"
        );
    }
    assert_eq!(p.snapshot(), s);
}

/// A song with a lane under each of two clips.
fn with_clips() -> Project {
    let mut p = song();
    for line in [
        "track.add audio Two",
        "insert.add Two compressor",
        "clip.add Vox tone 0s 2s",
        "clip.add Vox tone 4s 2s",
        "auto.draw Vox fader 0s=-20,1s=0,2s=-20,4s=-10,5s=-3,6s=-10",
        "auto.draw Vox 1.ratio 0s=2,1s=8,2s=2",
        "auto.draw Vox 2.level 0s=-20,1s=-10,2s=-20",
        "auto.draw Vox mute 0s=off",
    ] {
        let said = say(&mut p, line);
        assert!(!said.starts_with("refused"), "{line}: {said}");
    }
    p
}

#[test]
fn automation_follows_clips_when_it_is_on_and_never_when_it_is_off() {
    let lines = [
        "clip.move Vox#1 8s",
        "clip.move Vox#1,Vox#2 10s",
        "clip.move Vox#1 1s --to Two",
        "clip.move Vox#1 9s --mode shuffle",
        "clip.nudge Vox#1 right 3",
        "clip.duplicate Vox#1 2",
        "clip.delete Vox#1",
        "clip.delete Vox#1 --mode shuffle",
        "range.delete --from 0.5s --to 1.5s --tracks Vox",
        "range.duplicate --from 0s --to 2s --tracks Vox",
    ];
    for line in lines {
        let mut p = with_clips();
        let before = p.snapshot();
        let lanes = |s: &bl_model::ProjectSnapshot| -> Vec<_> {
            s.walk().into_iter().map(|(_, n)| n.lanes.clone()).collect()
        };
        say(&mut p, line);
        assert_eq!(lanes(&p.snapshot()), lanes(&before), "{line}");
        assert_ne!(p.snapshot().roots, before.roots, "{line}");
        p.undo().unwrap();
        let said = say(&mut p, &format!("{line} --lanes"));
        assert!(said.contains("its automation too"), "{line}: {said}");
        assert_ne!(lanes(&p.snapshot()), lanes(&before), "{line}");
        p.undo().unwrap();
        assert_eq!(p.snapshot().roots, before.roots, "{line}: one step");
        p.redo().unwrap();
        assert_ne!(lanes(&p.snapshot()), lanes(&before), "{line}");
    }
}

#[test]
fn a_clip_plays_with_the_same_automation_where_it_lands() {
    let sound = |p: &mut Project, who: &str, from: f64| -> Vec<String> {
        (0..16)
            .map(|k| {
                let t = from + 0.0625 + f64::from(k) * 0.125;
                at(p, &format!("{who} fader"), &format!("{t}s"))
            })
            .collect()
    };
    let mut p = with_clips();
    let was = sound(&mut p, "Vox", 0.0);
    let second = sound(&mut p, "Vox", 4.0);
    say(&mut p, "clip.move Vox#1 8s --lanes");
    assert_eq!(sound(&mut p, "Vox", 8.0), was);
    assert_eq!(sound(&mut p, "Vox", 4.0), second);
    // Where it was the line goes straight on.
    let left = sound(&mut p, "Vox", 0.0);
    assert!(left.iter().all(|v| !v.starts_with("0")), "{left:?}");
    p.undo().unwrap();
    // Onto a track with a compressor but no noise.
    let said = say(&mut p, "clip.move Vox#1 1s --to Two --lanes");
    assert!(said.contains("Noise Level stayed"), "{said}");
    assert_eq!(sound(&mut p, "Two", 1.0), was);
    assert_eq!(
        at(&mut p, "Two 1.ratio", "2s"),
        at(&mut with_clips(), "Vox 1.ratio", "1s")
    );
    assert_eq!(
        at(&mut p, "Vox 2.level", "1s"),
        at(&mut with_clips(), "Vox 2.level", "1s")
    );
    p.undo().unwrap();
    // Half over its own old place.
    say(&mut p, "clip.move Vox#1 1s --lanes");
    assert_eq!(sound(&mut p, "Vox", 1.0), was);
    p.undo().unwrap();
    // Two that trade places, in effect: both at once.
    say(&mut p, "clip.move Vox#2,Vox#1 5s --lanes");
    assert_eq!(sound(&mut p, "Vox", 5.0), second);
    assert_eq!(sound(&mut p, "Vox", 1.0), was);
    // Ripple: the second closes up, and its lane with it.
    let mut p = with_clips();
    say(&mut p, "clip.delete Vox#1 --mode shuffle --lanes");
    let now = p.snapshot();
    let c = &now.roots[0].clips[0];
    let from = c.start as f64 / f64::from(now.sample_rate);
    assert_eq!(sound(&mut p, "Vox", from), second);
}
