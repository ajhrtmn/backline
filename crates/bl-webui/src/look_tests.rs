//! A look goes out and comes back the same; a damaged or hostile one is
//! refused, and never more than that.

use super::*;
use crate::palette::stock;
use proptest::prelude::*;

fn full() -> Look {
    Look {
        name: "Late nights".into(),
        palette: Some(stock()[3].palette),
        parts: Some(vec![Part::Sends, Part::Name, Part::Level]),
        width: Some(412.0),
        cap: Some(Cap::Console),
        tint: Some(Tint::Cream),
        tracks: Some(true),
    }
}

/// The exit test of the desktop alpha's first piece.
#[test]
fn a_look_goes_out_and_comes_back_the_same() {
    for s in stock() {
        let look = Look {
            name: s.name.clone(),
            palette: Some(s.palette),
            ..full()
        };
        for text in [look.to_file(), look.to_line()] {
            let back = open(text.as_bytes()).unwrap();
            assert_eq!(back.look, look);
            assert_eq!(back.notes, [""; 0]);
            assert!(text.len() < MOST_BYTES / 8, "{} bytes", text.len());
        }
        assert!(!look.to_line().contains('\n'));
    }
    let only_a_cap = Look {
        name: "Caps".into(),
        cap: Some(Cap::Grip),
        ..Default::default()
    };
    assert_eq!(
        open(only_a_cap.to_file().as_bytes()).unwrap().look,
        only_a_cap
    );
}

fn with(change: impl Fn(&mut Value)) -> Result<Opened, String> {
    let mut v = full().value();
    change(&mut v);
    open(v.to_string().as_bytes())
}

#[test]
fn a_damaged_one_is_refused_whole() {
    let deep = "[".repeat(10_000);
    let huge = format!(
        "{{\"backline_look\":1,\"name\":\"{}\"}}",
        "x".repeat(MOST_BYTES)
    );
    for bad in [
        "",
        "null",
        "[]",
        "{}",
        "\u{0}",
        "PK\u{3}\u{4}",
        &deep,
        &huge,
        "{\"backline_look\":1}",
    ] {
        assert!(
            open(bad.as_bytes()).is_err(),
            "{}",
            &bad[..bad.len().min(40)]
        );
    }
    assert!(open(&[0xff, 0xfe, 0x00]).is_err());
    type Change = fn(&mut Value);
    let changes: [Change; 13] = [
        |v| v["backline_look"] = json!("1"),
        |v| v["backline_look"] = json!(0),
        |v| v["colours"]["bg"] = json!("url(x)"),
        |v| v["colours"]["bg"] = json!(7),
        |v| {
            v["colours"].as_object_mut().unwrap().remove("accent");
        },
        |v| v["colours"] = json!([]),
        |v| v["tracks"] = json!(["#111111"]),
        |v| {
            v.as_object_mut().unwrap().remove("tracks");
        },
        |v| v["header"]["width"] = json!(1e300),
        |v| v["header"]["width"] = json!(-5),
        |v| v["header"]["parts"] = json!("name"),
        |v| v["fader"] = json!(null),
        |v| v["controls_in_track_colour"] = json!("yes"),
    ];
    for (i, c) in changes.into_iter().enumerate() {
        let said = with(c).unwrap_err();
        assert!(said.contains("nothing was changed"), "{i}: {said}");
    }
}

#[test]
fn what_a_newer_one_added_is_skipped_and_said() {
    let o = with(|v| {
        v["backline_look"] = json!(9);
        v["glow"] = json!({"on": true});
        v["header"]["parts"] = json!(["name", "lyrics", "level", "level"]);
        v["fader"]["cap"] = json!("hologram");
    })
    .unwrap();
    assert_eq!(o.look.parts, Some(vec![Part::Name, Part::Level]));
    assert_eq!(o.look.cap, None, "the one you have stays");
    assert_eq!(o.look.palette, full().palette);
    assert_eq!(o.notes.len(), 1);
    for word in ["newer", "glow", "lyrics", "hologram"] {
        assert!(o.notes[0].contains(word), "{:?}", o.notes);
    }
    let many = with(|v| (0..300).for_each(|i| v[format!("k{i}")] = json!(1))).unwrap();
    assert!(many.notes[0].contains("and 296 more") && many.notes[0].len() < 200);
}

#[test]
fn colours_that_are_hard_to_read_are_said_and_unreadable_ones_refused() {
    let o = with(|v| v["colours"]["muted"] = json!("#4A5258")).unwrap();
    assert_eq!(o.notes, ["words are hard to read"]);
    let said = with(|v| {
        let ground = v["colours"]["bg"].clone();
        v["colours"]["text"] = ground;
    });
    assert!(said.unwrap_err().contains("can't be read"));
}

#[test]
fn a_name_is_one_short_line_that_hides_nothing() {
    assert_eq!(
        clean_name("  Late \n\t nights "),
        Some("Late nights".into())
    );
    assert_eq!(clean_name("evil\u{202E}kool"), Some("evilkool".into()));
    for none in ["", "   ", "\u{200B}\u{FEFF}", "\u{0}\u{7}"] {
        assert_eq!(clean_name(none), None);
    }
    let long = clean_name(&"é ".repeat(100_000)).unwrap();
    assert!(long.chars().count() <= MOST_NAME && !long.ends_with(' '));
    assert_eq!(file_name("a/b: c"), "a-b- c.backline-look");
    assert_eq!(file_name("con"), "con_.backline-look");
    assert!(is_look("C:/My looks/Late.Backline-Look") && !is_look("My song.backline"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Whatever is done to a good file, it's read or refused, and what's
    /// read can be written and read again.
    #[test]
    fn any_damage_is_read_or_refused(
        cuts in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>(), 0u8..3), 1..6)
    ) {
        let mut b = full().to_file().into_bytes();
        for (at, byte, how) in cuts {
            if b.is_empty() { break; }
            let i = at.index(b.len());
            match how {
                0 => b[i] = byte,
                1 => { b.remove(i); }
                _ => b.truncate(i),
            }
        }
        if let Ok(o) = open(&b) {
            let again = open(o.look.to_file().as_bytes()).unwrap();
            prop_assert_eq!(again.look, o.look);
        }
    }

    #[test]
    fn any_name_can_be_kept(name in "\\PC{0,60}|.{0,60}") {
        if let Some(n) = clean_name(&name) {
            prop_assert_eq!(clean_name(&n), Some(n.clone()));
            let look = Look { name: n, ..full() };
            prop_assert_eq!(open(look.to_line().as_bytes()).unwrap().look, look);
        }
    }
}
