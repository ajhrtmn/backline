use super::*;

fn file(now: &str, lines: &[&str]) -> Vec<u8> {
    let mut f = now.as_bytes().to_vec();
    f.resize(NOW, b' ');
    f.extend(lines.join("\n").bytes());
    f
}

fn blamed(f: &[u8]) -> Option<(String, Doing, How)> {
    read(f).blame.map(|b| (b.host, b.doing, b.how))
}

#[test]
fn the_plugin_that_was_named_in_the_crash_is_left_off() {
    for d in Doing::ALL {
        let line = format!("crash {} VST3:Big Pad", d.word());
        let got = blamed(&file("in load AU:Other", &["up", &line]));
        assert_eq!(got, Some(("VST3:Big Pad".into(), d, How::Crashed)));
    }
}

#[test]
fn without_a_name_its_the_plugin_nearest_the_top_of_the_stack() {
    let has = ["has Reverb\tVST3:Room", "has BigPad\tVST3:Big Pad"];
    // As JUCE writes a stack on Linux, a Mac and Windows.
    for frame in [
        "at /home/a/.vst3/BigPad.vst3/Contents/x86_64-linux/BigPad.so(+0x1139) [0x7f01]",
        "at 3   BigPad                 0x000000010f2 _ZN3foo3barEv + 12",
        "at 3: BigPad: foo::bar + 0x1c",
    ] {
        let mut l = has.to_vec();
        l.extend([
            "crash",
            "at 0 Backline 0x1 handler",
            frame,
            "at 9 Reverb 0x2 x",
        ]);
        let got = blamed(&file("", &l));
        assert_eq!(
            got,
            Some(("VST3:Big Pad".into(), Doing::Something, How::Crashed)),
            "{frame}"
        );
    }
}

#[test]
fn a_crash_of_our_own_blames_nobody() {
    let l = [
        "has Pad\tVST3:Pad",
        "up",
        "crash",
        "at 1 Backline x",
        "at 2 Launchpad 0x1 y",
    ];
    // The window's thread was in a plugin, but it's another one that crashed.
    let last = read(&file("in load VST3:Pad", &l));
    assert_eq!(
        last,
        Last {
            up: true,
            ended: false,
            blame: None
        }
    );
}

#[test]
fn a_program_that_was_killed_in_a_plugin_blames_that_one() {
    let got = blamed(&file("in window AudioUnit:Glue", &["up"]));
    assert_eq!(
        got,
        Some(("AudioUnit:Glue".into(), Doing::Window, How::Hung))
    );
    assert_eq!(
        blamed(&file("in window AudioUnit:Glue", &["up", "end"])),
        None
    );
    assert_eq!(blamed(&file("", &["up"])), None);
}

#[test]
fn switched_off_because_it_hung_wins_over_what_came_after() {
    let got = blamed(&file(
        "in play VST3:A",
        &["hung keep VST3:B", "crash play VST3:C"],
    ));
    assert_eq!(got, Some(("VST3:B".into(), Doing::Keep, How::Hung)));
}

#[test]
fn damaged_files_are_read_as_far_as_they_go() {
    for f in [
        &b""[..],
        b"in",
        b"in load ",
        &[0xff; 2_000],
        &[0; NOW],
        b"in load nocolon",
    ] {
        assert_eq!(read(f).blame, None);
    }
    let long = format!("crash play VST3:{}", "x".repeat(LONGEST));
    assert_eq!(blamed(&file("", &[&long])), None);
    assert_eq!(
        blamed(&file("", &["crash nonsense VST3:A"])).unwrap().1,
        Doing::Something
    );
    // Every cut, and every byte turned: never a panic.
    let whole = file(
        "in load VST3:Ä",
        &["has Ä\tVST3:Ä", "crash", "at 1 Ä x", "end"],
    );
    for n in 0..=whole.len() {
        read(&whole[..n]);
    }
    for i in 0..whole.len() {
        for x in [0x00, 0x0a, 0x80, 0xff] {
            let mut f = whole.clone();
            f[i] = x;
            read(&f);
        }
    }
}

fn call(host: &str, doing: Doing, ms: u64, window: bool) -> Call {
    Call {
        host: host.into(),
        doing,
        ms,
        window,
    }
}

/// What it says after looking twice a second for `ms`, all of it stuck.
fn after(w: &mut Watch, from: u64, ms: u64, c: &Call, still: bool) -> Option<Stuck> {
    let mut said = None;
    for t in (0..=ms).step_by(500) {
        let seen = Seen {
            still_ms: if still { t } else { 0 },
            calls: vec![Call { ms: t, ..c.clone() }],
            windows: vec![],
        };
        said = w.look(from + t, &seen);
    }
    said
}

#[test]
fn one_that_hangs_is_named_and_loading_gets_longer() {
    for d in Doing::ALL {
        let c = call("VST3:A", d, 0, true);
        let limit = if d == Doing::Load { 20_000 } else { 5_000 };
        assert_eq!(after(&mut Watch::default(), 1, limit - 500, &c, true), None);
        let s = after(&mut Watch::default(), 1, limit, &c, true).unwrap();
        assert_eq!(
            (s.blame.host.as_str(), s.blame.doing, s.sure),
            ("VST3:A", d, true)
        );
    }
    let c = call("VST3:A", Doing::Play, 0, false);
    assert!(after(&mut Watch::default(), 1, 2_500, &c, false).is_none());
    assert!(after(&mut Watch::default(), 1, 3_000, &c, false).is_some());
}

#[test]
fn waiting_asks_again_later_each_time() {
    let c = call("VST3:A", Doing::Play, 0, false);
    let mut w = Watch::default();
    assert!(after(&mut w, 1, 3_000, &c, false).is_some());
    w.wait();
    let mut at = |ms| {
        let seen = Seen {
            calls: vec![Call { ms, ..c.clone() }],
            ..Seen::default()
        };
        // Not a gap: it was looking all along.
        w.looked = Some(ms);
        w.look(ms, &seen).is_some()
    };
    assert!(!at(5_900) && at(6_000));
    // It came back: the next one is asked about as soon as the first was.
    w.look(6_500, &Seen::default());
    assert_eq!(w.waits, 0);
}

#[test]
fn a_computer_that_slept_blames_nobody() {
    let mut w = Watch::default();
    let seen = Seen {
        still_ms: 3_600_000,
        calls: vec![call("VST3:A", Doing::Play, 3_600_000, false)],
        windows: vec!["VST3:A".into()],
    };
    w.look(1_000, &Seen::default());
    assert_eq!(w.look(3_601_000, &seen), None);
    // Still stuck three seconds after it woke: then it is.
    for t in 1..6 {
        assert_eq!(w.look(3_601_000 + t * 500, &seen), None);
    }
    assert!(w.look(3_604_000, &seen).is_some());
}

#[test]
fn a_question_of_its_own_is_not_a_hang() {
    let c = call("VST3:A", Doing::Load, 0, true);
    assert_eq!(after(&mut Watch::default(), 1, 60_000, &c, false), None);
    let mut seen = Seen {
        calls: vec![Call { ms: 2_000, ..c }],
        ..Seen::default()
    };
    assert_eq!(asks(&seen), Some("VST3:A"));
    seen.still_ms = 2_000;
    assert_eq!(asks(&seen), None, "it's only slow");
}

#[test]
fn with_no_call_to_go_by_only_a_single_open_window_is_suspected() {
    let look = |windows: &[&str]| {
        let mut w = Watch::default();
        let windows: Vec<String> = windows.iter().map(|s| s.to_string()).collect();
        let mut said = None;
        for t in (0..=10_000).step_by(500) {
            let seen = Seen {
                still_ms: t,
                calls: vec![],
                windows: windows.clone(),
            };
            said = w.look(1 + t, &seen);
        }
        said
    };
    assert!(!look(&["VST3:A"]).unwrap().sure);
    assert_eq!(look(&["VST3:A", "VST3:B"]), None);
    assert_eq!(look(&[]), None);
}
