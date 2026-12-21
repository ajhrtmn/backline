//! What the explainers promise: every shipped page reads, any text is safe
//! to read, and typed words find the right card.

use super::*;
use proptest::prelude::*;

#[test]
fn every_page_reads_and_says_enough() {
    for (key, text) in FILES {
        let page = Page::parse(key, text).unwrap_or_else(|e| panic!("content/explainers/{e}"));
        for s in std::iter::once(&page.intro).chain(&page.sections) {
            let at = format!("{key}: {}", s.name);
            assert!(!s.text.is_empty(), "{at} has no words");
            let card = Card {
                page: &page,
                section: page.section(s.ids.first().map_or("", |i| i)),
            };
            let short = card.short();
            assert!(
                (10..=170).contains(&short.chars().count()),
                "{at}: the first sentence is its tooltip: {short}"
            );
            assert!(short.ends_with('.'), "{at}: a full sentence first: {short}");
            if let Some(f) = &s.figure {
                assert!(
                    !f.strokes.is_empty() && !f.caption.is_empty(),
                    "{at}: a figure draws something and has a caption"
                );
            }
            for l in s.text.iter().chain(&s.tips) {
                assert!(
                    l.chars().count() <= 420,
                    "{at}: a shorter paragraph, please"
                );
                assert!(
                    !l.contains('`') && !l.contains("**"),
                    "{at}: plain words only"
                );
            }
        }
    }
    assert_eq!(pages().len(), FILES.len());
    assert!(FILES.len() >= 25);
}

#[test]
fn cards_are_found_by_topic_and_by_what_people_type() {
    let c = card("compressor.ratio").unwrap();
    assert_eq!(
        (c.name(), c.topic().as_str()),
        ("Ratio", "compressor.ratio")
    );
    assert_eq!(c.short(), "How hard loud moments are pulled down.");
    assert!(c.figure().is_some() && !c.tips().is_empty());
    assert_eq!(card("multiband.high_gain").unwrap().name(), "Band level");
    for nothing in [
        "",
        ".",
        "compressor.",
        "compressor.nope",
        "nope",
        "compressor.ratio.x",
    ] {
        assert!(card(nothing).is_none(), "{nothing}");
    }
    let topics = |w: &str| search(w).iter().map(Card::topic).collect::<Vec<_>>();
    assert_eq!(topics("compressor ratio"), ["compressor.ratio"]);
    assert_eq!(topics("Ratio"), ["compressor.ratio"]);
    assert_eq!(topics("compressor"), ["compressor"]);
    assert_eq!(topics("low latency"), ["song.lowlatency"]);
    assert_eq!(topics("mixer.fader"), ["mixer.fader"]);
    assert_eq!(topics("FADER"), ["mixer.fader"]);
    assert_eq!(topics("slip"), ["edit.slip"]);
    assert!(topics("attack").len() > 3, "several plugins have one");
    assert!(topics("  ").is_empty() && topics("wobblefish").is_empty());
}

#[test]
fn other_peoples_plugins_get_their_kind_explained() {
    let of = |g: &str, n: &str| plugin_topic("airwindows_x", g, n);
    assert_eq!(of("Airwindows · Dynamics", "ADClip 7"), "plugins.dynamics");
    assert_eq!(
        of("Airwindows · Console & tape", "Console 5"),
        "plugins.tape"
    );
    assert_eq!(of("Airwindows · EQ", "Air"), "plugins.eq");
    assert_eq!(of("Fx|EQ", "Big One"), "plugins.eq");
    assert_eq!(of("Installed", "Super Reverb"), "plugins.reverb");
    assert_eq!(
        of("Installed", "Sequence Maker"),
        "plugins.other",
        "not an EQ"
    );
    assert_eq!(of("", ""), "plugins.other");
    assert_eq!(
        plugin_topic("compressor", "Dynamics", "Compressor"),
        "compressor"
    );
    for (id, _) in CATEGORIES {
        assert!(card(&format!("plugins.{id}")).is_some(), "{id}");
    }
    assert!(card("plugins.other").is_some());
}

#[test]
fn mistakes_say_what_and_where() {
    for (text, says) in [
        ("words first", "line 1: the page starts with #"),
        ("", "the page starts with #"),
        ("# A\n\n# B", "line 3: a page has one name"),
        ("# A\n## ratio", "line 2: a section starts with"),
        ("# A\n## a b: C", "line 2: an id is"),
        ("# A\n## a: B\n## a: C", "line 3: that id is already"),
        ("# A\n### deep", "line 2: only # and ##"),
        (
            "# A\n```figure\nline 1,1 2,2",
            "line 2: this figure never ends",
        ),
        (
            "# A\n```figure\nline 1,1\n```",
            "line 3: a line needs two points",
        ),
        (
            "# A\n```figure\nline 1,1 200,2\n```",
            "line 3: \"200,2\" isn't a point",
        ),
        (
            "# A\n```figure\nline 1,1 nan,2\n```",
            "line 3: \"nan,2\" isn't a point",
        ),
        ("# A\n```figure\nblob 1,1\n```", "line 3: \"blob\" isn't"),
        (
            "# A\n```figure\nwave 1,1 2,2 9999 3\n```",
            "line 3: \"9999\" isn't a number",
        ),
        ("# A\n```rust\n```", "line 2: only ```figure"),
    ] {
        let e = Page::parse("p", text).unwrap_err();
        assert!(e.contains(says), "{text:?}: {e}");
    }
    assert!(Page::parse("p", &"# x\n".repeat(100_000)).is_err());
}

#[test]
fn the_command_line_gets_the_whole_card_as_text() {
    let t = card("compressor.ratio").unwrap().plain();
    assert!(
        t.starts_with("Compressor: Ratio\n\n") && t.contains("\n\nTry: "),
        "{t}"
    );
    let t = card("compressor").unwrap().plain();
    assert!(t.contains("explain compressor <threshold|ratio"), "{t}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Whatever a page says, reading it gives a page or a reason, and what's
    /// drawn stays small and on the sheet.
    #[test]
    fn any_text_reads_or_is_refused(lines in prop::collection::vec(prop_oneof![
        "\\PC{0,40}",
        "(#|##|###) \\PC{0,20}",
        "## [a-z_,: ]{0,20}",
        "(line|curve|wave|label|caption)( faint)?( [-0-9.,e]{0,9}){0,60}",
        "(line|curve) (faint )?([0-9]{1,2},[0-4][0-9] ){0,60}",
        "wave [0-9]{1,2},[0-4]?[0-9] [0-9]{1,2},[0-4]?[0-9] [0-9]{1,3} [0-9]{1,3}",
        Just("```figure".to_owned()), Just("```".to_owned()), Just(String::new()), Just("# A".to_owned()),
    ], 0..40)) {
        if let Ok(p) = Page::parse("p", &lines.join("\n")) {
            for s in std::iter::once(&p.intro).chain(&p.sections) {
                let c = Card { page: &p, section: s.ids.first().and_then(|i| p.section(i)) };
                let _ = (c.short(), c.plain(), c.topic());
                if let Some(f) = &s.figure {
                    prop_assert!(f.strokes.len() <= MAX_STROKES);
                    for k in &f.strokes {
                        prop_assert!((2..=MAX_POINTS).contains(&k.points.len()));
                        for (x, y) in &k.points {
                            prop_assert!((0.0..=1.0).contains(x) && (0.0..=1.0).contains(y));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn any_words_are_safe_to_look_up(a in "\\PC{0,300}", b in "\\PC{0,300}") {
        let _ = card(&a);
        for c in search(&a) { prop_assert!(!c.text().is_empty()); }
        prop_assert!(card(&plugin_topic(&a, &b, &a)).is_some());
    }
}
