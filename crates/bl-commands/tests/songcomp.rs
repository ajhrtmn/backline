//! Song comping (M6 piece 15): a song from the best sections of several
//! Alternates. How it sounds is `tests/cpp/Sections.cpp`; random swipes are
//! at the end.

use bl_model::ProjectSnapshot;
use bl_project::ProjectBundle;
use proptest::prelude::*;

#[path = "common/songs.rs"]
mod songs;
use songs::*;

/// Verse, chorus, outro of two bars each, all "a" in Main; all "b" in Bee and
/// all "c" in Cee, whose chorus is `long` bars.
fn three(long: i64) -> (tempfile::TempDir, ProjectBundle) {
    let d = tempfile::tempdir().unwrap();
    let mut b = ProjectBundle::create(d.path().join("Song.backline"), "Song", Some(1)).unwrap();
    for l in [
        "track.add audio Vox",
        "track.add audio Gtr",
        "track.add instrument Keys",
        "section.add Verse 1 3",
        "section.add Chorus 3 5",
        "section.add Outro 5 7",
        "clip.new Keys 2s 4s",
        "note.add Keys#1 60 0 4",
    ] {
        ok(&mut b, l);
    }
    put(&mut b, "Vox", "a", 1, 7);
    put(&mut b, "Gtr", "same", 1, 7);
    for (name, file, end) in [("Bee", "b", 7), ("Cee", "c", 5 + long)] {
        ok(&mut b, &format!("alt.new {name}"));
        ok(&mut b, "clip.delete Vox#1");
        if name == "Cee" && long != 2 {
            ok(&mut b, "section.remove Chorus");
            ok(&mut b, "section.remove Outro");
            ok(&mut b, &format!("section.add Chorus 3 {}", 3 + long));
            ok(
                &mut b,
                &format!("section.add Outro {} {}", 3 + long, 5 + long),
            );
        }
        put(&mut b, "Vox", file, 1, end);
        ok(&mut b, "alt Main");
    }
    (d, b)
}

fn from(s: &ProjectSnapshot) -> Vec<Option<String>> {
    let one = |x: &bl_model::Section| x.source.as_ref().map(|s| s.alternate.clone());
    s.sections.iter().map(one).collect()
}

/// Clips on a track that aren't muted, by start: file, start and end in bars.
fn clips(s: &ProjectSnapshot, track: &str) -> Vec<(String, f64, f64)> {
    let bar = |x: i64| (x as f64 / BAR as f64 * 100.0).round() / 100.0;
    let all = named(s, track).clips.iter().filter(|c| !c.muted);
    let mut all: Vec<_> = all
        .map(|c| (c.asset.clone(), bar(c.start), bar(c.end())))
        .collect();
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    all
}

#[test]
fn a_song_is_put_together_and_any_choice_is_changed_later() {
    let (_d, mut b) = three(2);
    let main = now(&b);
    assert!(ok(&mut b, "song.comp").starts_with("\"Comp\" is open, all of it from \"Main\" so far"));
    assert_eq!(from(&now(&b)), vec![Some("song".to_owned()); 3]);
    assert!(!b.project_mut().undo().unwrap(), "it begins like this");
    let said = ok(&mut b, "section.choose Chorus=Bee Outro=Cee");
    assert_eq!(
        said,
        "\"Chorus\" is from \"Bee\", \"Outro\" is from \"Cee\""
    );
    let s = now(&b);
    assert_eq!(heard(&s, "Vox", 7), "aabbcc-");
    // What an earlier choice brought isn't yours: no takes, no Versions.
    for (choice, is) in [
        ("Chorus=Cee", "aacccc-"),
        ("Verse=Bee", "bbcccc-"),
        ("Chorus=Bee", "bbbbcc-"),
        ("Outro=Bee", "bbbbbb-"),
        ("Verse=Main Chorus=Main Outro=Main", "aaaaaa-"),
    ] {
        ok(&mut b, &format!("section.choose {choice}"));
        let s = now(&b);
        assert_eq!(heard(&s, "Vox", 7), is, "{choice}");
        assert!(named(&s, "Vox").takes.is_empty(), "{choice}");
        assert_eq!(
            named(&s, "Gtr").clips,
            named(&main, "Gtr").clips,
            "{choice}"
        );
    }
    assert!(b.project().versions().is_empty());
    // All of it from one song again: one clip, as it was.
    assert_eq!(clips(&now(&b), "Vox"), [("a".to_owned(), 0.0, 6.0)]);
    let said = ok(&mut b, "section.choose Chorus=Main");
    assert!(said.ends_with("already"), "{said}");
    // Every choice was one step.
    for _ in 0..5 {
        ok(&mut b, "undo");
    }
    assert_eq!(now(&b), s);
    // The songs it's from were never touched.
    ok(&mut b, "alt Main");
    assert_eq!(now(&b), main);
}

#[test]
fn sections_beside_each_other_from_one_song_are_one_clip() {
    let (_d, mut b) = three(2);
    ok(&mut b, "song.comp Best");
    ok(&mut b, "section.choose Verse=Bee");
    ok(&mut b, "section.choose Chorus=Bee");
    let s = now(&b);
    let vox = clips(&s, "Vox");
    assert_eq!(vox.len(), 2, "{vox:?}");
    assert_eq!((vox[0].0.as_str(), vox[0].1), ("b", 0.0));
    assert_eq!(
        clips(&s, "Keys"),
        clips(
            &{
                ok(&mut b, "alt Main");
                now(&b)
            },
            "Keys"
        )
    );
}

#[test]
fn what_you_changed_yourself_is_kept_when_you_choose_again() {
    let (_d, mut b) = three(2);
    ok(&mut b, "song.comp");
    ok(&mut b, "section.choose Chorus=Bee");
    ok(&mut b, "clip.gain Vox#2 -7");
    let was = now(&b);
    let said = ok(&mut b, "section.choose Chorus=Cee");
    assert!(
        said.contains("what you had changed there is kept"),
        "{said}"
    );
    let s = now(&b);
    assert_eq!(heard(&s, "Vox", 7), "aaccaa-");
    let takes = &named(&s, "Vox").takes;
    assert_eq!((takes.len(), takes[0].clips[0].gain_db), (1, -7.0));
    assert_eq!(b.project().versions().len(), 1, "and the song before it");
    ok(&mut b, "undo");
    assert_eq!(now(&b), was);
}

#[test]
fn a_longer_or_shorter_section_moves_the_rest_and_back() {
    for long in [1, 3, 4] {
        let (_d, mut b) = three(long);
        ok(&mut b, "song.comp");
        let start = now(&b);
        ok(&mut b, "section.choose Chorus=Cee");
        let s = now(&b);
        let is = format!("aa{}aa-", "c".repeat(long as usize));
        assert_eq!(heard(&s, "Vox", 5 + long), is);
        assert!(named(&s, "Vox").takes.is_empty());
        ok(&mut b, "section.choose Chorus=Main");
        let s = now(&b);
        assert_eq!(heard(&s, "Vox", 7), "aaaaaa-", "{long}");
        let bars =
            |s: &ProjectSnapshot| -> Vec<_> { s.sections.iter().map(|x| (x.from, x.to)).collect() };
        assert_eq!(bars(&s), bars(&start));
        ok(&mut b, "undo");
        ok(&mut b, "undo");
        assert_eq!(now(&b), start);
    }
}

#[test]
fn what_it_is_from_stays_as_it_was_chosen() {
    let (_d, mut b) = three(2);
    ok(&mut b, "song.comp");
    ok(&mut b, "section.choose Chorus=Bee");
    let s = now(&b);
    // Bee goes on, and is taken off the list later.
    ok(&mut b, "alt Bee");
    ok(&mut b, "clip.gain Vox#1 -20");
    ok(&mut b, "alt Comp");
    assert_eq!(now(&b), s);
    ok(&mut b, "section.choose Chorus=Cee");
    assert!(
        named(&now(&b), "Vox").takes.is_empty(),
        "known by the moment it was chosen at"
    );
    ok(&mut b, "section.choose Chorus=Bee");
    let gain = |s: &ProjectSnapshot| named(s, "Vox").clips.iter().any(|c| c.gain_db == -20.0);
    assert!(gain(&now(&b)), "chosen now, it's Bee as it is now");
    ok(&mut b, "alt.remove Bee");
    ok(&mut b, "section.choose Chorus=Cee");
    let s = now(&b);
    assert_eq!(heard(&s, "Vox", 7), "aaccaa-");
    // While that moment is kept ready it's still known; without, it's yours.
    assert!(named(&s, "Vox").takes.len() <= 1);
}

#[test]
fn from_a_version_and_in_a_song_that_was_never_a_comp() {
    let (_d, mut b) = three(2);
    ok(&mut b, "version.save early");
    ok(&mut b, "clip.gain Vox#1 -7");
    ok(&mut b, "section.choose Chorus=early");
    let s = now(&b);
    assert_eq!(from(&s), [None, Some("song".into()), None]);
    assert_eq!(named(&s, "Vox").takes.len(), 1, "it was yours");
    ok(&mut b, "undo");
    assert_eq!(from(&now(&b)), [None, None, None]);
}

#[test]
fn nonsense_is_refused_in_words_and_changes_nothing() {
    let (_d, mut b) = three(2);
    ok(&mut b, "alt.new Bare");
    ok(&mut b, "section.remove Chorus");
    ok(&mut b, "alt Main");
    ok(&mut b, "song.comp");
    let was = now(&b);
    for (line, why) in [
        ("section.choose", "needs more to go on"),
        ("section.choose Chorus", "say which section and where"),
        ("section.choose Chorus=", "called \"\""),
        ("section.choose Nope=Bee", "no section \"Nope\""),
        ("section.choose Chorus=Nope", "no Version or Alternate"),
        ("section.choose Chorus=now", "the song that's open"),
        (
            "section.choose Chorus=Bare",
            "\"Bare\" has no one section called \"Chorus\"",
        ),
        ("section.choose Verse=Bee Chorus=Bare", "has no one section"),
        ("section.choose Chorus=Bee #2=Cee", "in there twice"),
    ] {
        let said = err(&mut b, line);
        assert!(said.contains(why), "{line}: {said}");
        assert_eq!(now(&b), was, "{line}");
    }
    ok(&mut b, "song.comp");
    assert_eq!(b.open_alternate().name, "Comp 2");
    let mut p = bl_model::Project::new(Some(1)).unwrap();
    assert!(err(&mut p, "song.comp").contains("mark the song's sections first"));
    ok(&mut p, "section.add A 1 3");
    assert!(err(&mut p, "song.comp").contains("save the song to a folder"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(
        std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(24)
    ))]

    /// Any swipes at all, sections of any length: what's heard is what was
    /// chosen, nothing piles up, and Undo goes back to the start.
    #[test]
    fn random_swipes_give_what_was_chosen(
        long in 1i64..5,
        swipes in proptest::collection::vec(proptest::collection::vec((0usize..3, 0usize..3), 1..4), 1..12),
    ) {
        let (_d, mut b) = three(long);
        ok(&mut b, "song.comp");
        let start = now(&b);
        let mut is = [0usize; 3];
        let mut steps = 0;
        for swipe in &swipes {
            let mut to = is;
            for (section, song) in swipe {
                to[*section] = *song;
            }
            let words: Vec<String> = (0..3)
                .filter(|k| swipe.iter().any(|s| s.0 == *k))
                .map(|k| format!("#{}={}", k + 1, ["Main", "Bee", "Cee"][to[k]]))
                .collect();
            let said = ok(&mut b, &format!("section.choose {}", words.join(" ")));
            steps += usize::from(!said.ends_with("already"));
            is = to;
            let s = now(&b);
            let bars = |k: usize| if k == 1 && is[1] == 2 { long as usize } else { 2 };
            let want: String = (0..3).map(|k| ["a", "b", "c"][is[k]].repeat(bars(k))).collect();
            let total: usize = (0..3).map(bars).sum();
            prop_assert_eq!(heard(&s, "Vox", total as i64), want);
            prop_assert!(named(&s, "Vox").takes.is_empty() && named(&s, "Gtr").takes.is_empty());
            prop_assert!(clips(&s, "Vox").len() <= 3, "{:?}", clips(&s, "Vox"));
            prop_assert!(s.walk().iter().all(|(_, n)| n.clips.iter().all(|c| !c.muted)));
        }
        for _ in 0..steps {
            ok(&mut b, "undo");
        }
        prop_assert_eq!(now(&b), start);
    }
}
