use crate::{run, Context};
use bl_model::Project;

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
