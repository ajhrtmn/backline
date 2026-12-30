use super::*;

/// A run that ends as a crash does: nothing is tidied up.
fn dies(r: Run) {
    drop(r);
}

fn off(r: &Run) -> Vec<&str> {
    r.off().map(|o| o.host.as_str()).collect()
}

#[test]
fn after_a_crash_the_next_start_leaves_that_plugin_off_until_its_given_back() {
    let d = tempfile::tempdir().unwrap();
    let mut a = Run::start(d.path(), 0);
    a.up();
    a.notes.crashed("VST3:Big Pad", Doing::Play);
    dies(a);

    let mut b = Run::start(d.path(), 0);
    assert!(b.is_off("VST3:Big Pad") && b.is_off("vst3:big pad"));
    assert!(!b.is_off("AU:Big Pad"));
    assert_eq!(b.blamed().len(), 1);
    assert_eq!(
        b.blamed()[0].says(),
        "Backline closed while it was playing: Big Pad."
    );
    assert!(b.turn("VST3:Big Pad", true));
    assert!(!b.turn("VST3:Big Pad", true), "it's back already");
    b.end();

    let c = Run::start(d.path(), 0);
    assert!(!c.is_off("VST3:Big Pad") && c.blamed().is_empty());
    c.notes.crashed("VST3:Big Pad", Doing::Load);
    dies(c);
    let d2 = Run::start(d.path(), 0);
    assert!(d2.blamed()[0]
        .says()
        .ends_with("That has happened 2 times."));
}

#[test]
fn a_run_thats_still_open_is_left_alone_and_a_clean_one_leaves_nothing() {
    let d = tempfile::tempdir().unwrap();
    let first = Run::start(d.path(), 0);
    first.notes.enter("VST3:A", Doing::Load);
    let second = Run::start(d.path(), 0);
    assert!(off(&second).is_empty(), "the first one is alive");
    first.notes.out();
    first.end();
    second.end();
    assert!(runs(d.path()).is_empty());
    assert!(
        !d.path().join(LIST).exists(),
        "nothing happened, nothing kept"
    );
}

#[test]
fn the_window_killed_while_it_hung_counts_against_the_plugin() {
    let d = tempfile::tempdir().unwrap();
    let a = Run::start(d.path(), 0);
    a.notes.enter("VST3:Quite a long name", Doing::Window);
    a.notes.enter("VST3:A", Doing::Keep);
    dies(a);
    let b = Run::start(d.path(), 0);
    assert_eq!(
        b.blamed()[0].says(),
        "A stopped answering while its settings were being saved."
    );
    b.notes.enter("VST3:B", Doing::Load);
    b.notes.out();
    dies(b);
    assert_eq!(off(&Run::start(d.path(), 0)), ["VST3:A"]);
}

#[test]
fn the_copy_that_takes_over_waits_for_the_old_one_to_end() {
    let d = tempfile::tempdir().unwrap();
    let a = Run::start(d.path(), 0);
    a.notes.hung("VST3:A", Doing::Play);
    let ends = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        dies(a);
    });
    let b = Run::start(d.path(), std::process::id());
    assert_eq!(off(&b), ["VST3:A"]);
    ends.join().unwrap();
}

#[test]
fn a_safe_start_is_offered_after_two_that_failed_and_one_good_one_ends_it() {
    let d = tempfile::tempdir().unwrap();
    dies(Run::start(d.path(), 0));
    let b = Run::start(d.path(), 0);
    assert!(!b.offers_safe());
    dies(b);
    let mut c = Run::start(d.path(), 0);
    assert!(c.offers_safe());
    c.go_safe();
    assert!(c.is_off("VST3:Anything") && off(&c).is_empty() && !c.offers_safe());
    c.up();
    dies(c);
    let e = Run::start(d.path(), 0);
    assert!(
        !e.offers_safe() && !e.is_off("VST3:Anything"),
        "only that run was safe"
    );
}

#[test]
fn what_was_switched_off_by_hand_leaves_no_trace_once_its_back() {
    let d = tempfile::tempdir().unwrap();
    let mut a = Run::start(d.path(), 0);
    assert!(a.turn("VST3:A", false) && !a.turn("VST3:A", false));
    assert!(!a.turn("no plugin", false) && !a.turn("", false));
    assert_eq!(a.off().next().unwrap().says(), "A was switched off here.");
    assert!(a.turn("VST3:A", true));
    assert!(a.list.off.is_empty());
}

#[test]
fn a_damaged_list_or_a_folder_that_cant_be_written_never_stops_a_start() {
    let d = tempfile::tempdir().unwrap();
    for bad in [
        "",
        "{",
        "[]",
        r#"{"off":[{"host":"x\ny:z"},{"host":""}],"failed":-1}"#,
        r#"{"off":7}"#,
    ] {
        fs::write(d.path().join(LIST), bad).unwrap();
        fs::write(d.path().join("run-1-0.txt"), [0xffu8; 700]).unwrap();
        let r = Run::start(d.path(), 0);
        assert!(off(&r).is_empty(), "{bad}");
        r.end();
    }
    let file = d.path().join("a file");
    fs::write(&file, "x").unwrap();
    let mut r = Run::start(&file, 0);
    r.notes.enter("VST3:A", Doing::Load);
    r.notes.crashed("VST3:A", Doing::Load);
    assert!(
        r.turn("VST3:A", false) && r.is_off("VST3:A"),
        "this run knows"
    );
    r.end();
}

#[test]
fn names_that_would_break_a_line_or_dont_fit_do_no_harm() {
    let d = tempfile::tempdir().unwrap();
    let a = Run::start(d.path(), 0);
    a.notes.loaded("VST3:A\nend", "A\nup");
    a.notes
        .crashed(&format!("VST3:{}", "ä".repeat(900)), Doing::Play);
    a.notes.stack("0 x\n1 y");
    dies(a);
    let b = Run::start(d.path(), 0);
    assert!(off(&b).is_empty());
}

#[test]
fn many_threads_writing_at_once_keep_their_lines_whole() {
    let d = tempfile::tempdir().unwrap();
    let r = Run::start(d.path(), 0);
    std::thread::scope(|s| {
        for t in 0..8 {
            let r = &r;
            s.spawn(move || (0..200).for_each(|i| r.notes.loaded(&format!("VST3:{t}-{i}"), "M")));
        }
    });
    let p = r.notes.file.as_ref().unwrap().1.clone();
    dies(r);
    let text = fs::read_to_string(p).unwrap().split_off(NOW);
    let whole = text
        .lines()
        .filter(|l| l.starts_with("has M\tVST3:"))
        .count();
    assert_eq!(whole, 1_600);
}

/// Twice for every plugin each time the engine makes its graph again.
#[test]
fn going_in_and_out_of_a_plugin_costs_next_to_nothing() {
    let d = tempfile::tempdir().unwrap();
    let r = Run::start(d.path(), 0);
    let t = Instant::now();
    for _ in 0..1_000 {
        r.notes.enter("VST3:Big Pad", Doing::Prepare);
        r.notes.out();
    }
    let each = t.elapsed() / 1_000;
    assert!(each < Duration::from_micros(500), "{each:?}");
}
