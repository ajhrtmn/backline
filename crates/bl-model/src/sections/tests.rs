//! Sections as they're marked and stored.

use super::*;

fn song() -> Project {
    Project::new(Some(1)).unwrap()
}

const BAR: i64 = 3_840;

fn shown(p: &Project) -> String {
    let all = p.snapshot().sections;
    let one = |s: &Section| format!("{} {}-{} {}", s.name, s.from, s.to, s.colour);
    all.iter().map(one).collect::<Vec<_>>().join(", ")
}

#[test]
fn a_section_is_marked_named_coloured_and_placed() {
    let mut p = song();
    let verse = p.add_section(0, 4 * BAR, "Verse", 2).unwrap();
    let hook = p.add_section(4 * BAR, 8 * BAR, "Hook", 3).unwrap();
    assert_eq!(shown(&p), "Verse 0-15360 2, Hook 15360-30720 3");
    let edit = SectionEdit {
        name: Some("Chorus".into()),
        colour: Some(5),
        place: Some((5 * BAR, 8 * BAR)),
    };
    p.edit_section(&hook, &edit).unwrap();
    assert_eq!(shown(&p), "Verse 0-15360 2, Chorus 19200-30720 5");
    p.undo().unwrap();
    assert_eq!(shown(&p), "Verse 0-15360 2, Hook 15360-30720 3");
    p.remove_section(&verse).unwrap();
    assert_eq!(shown(&p), "Hook 15360-30720 3");
    p.undo().unwrap();
    assert_eq!(
        p.snapshot().sections[0].id,
        verse,
        "it's the same one again"
    );
}

#[test]
fn sections_dont_overlap_and_arent_empty() {
    let mut p = song();
    let a = p.add_section(BAR, 4 * BAR, "A", 0).unwrap();
    for (from, to) in [
        (0, BAR + 1),
        (2 * BAR, 3 * BAR),
        (0, 9 * BAR),
        (5 * BAR, 5 * BAR),
        (6 * BAR, 5 * BAR),
        (-1, 5),
        (i64::MIN, i64::MAX),
        (0, i64::MAX),
        (5 * BAR, crate::MAX_TICK + 1),
    ] {
        assert!(p.add_section(from, to, "B", 0).is_err(), "{from}-{to}");
    }
    let b = p.add_section(4 * BAR, 5 * BAR, "B", 0).unwrap();
    let onto = SectionEdit {
        place: Some((3 * BAR, 5 * BAR)),
        ..Default::default()
    };
    let why = p.edit_section(&b, &onto).unwrap_err().to_string();
    assert!(why.contains("\"A\" is there already"), "{why}");
    let gone = SectionId("nobody".into());
    assert!(p.edit_section(&gone, &onto).is_err());
    assert!(p.remove_section(&gone).is_err());
    p.remove_section(&a).unwrap();
    p.edit_section(&b, &onto).unwrap();
}

#[test]
fn two_people_marking_at_once_end_with_sections_that_dont_overlap() {
    let (mut a, mut b) = (song(), Project::new(Some(2)).unwrap());
    b.import(&a.export_updates().unwrap()).unwrap();
    a.add_section(0, 4 * BAR, "Theirs", 1).unwrap();
    b.add_section(2 * BAR, 6 * BAR, "Mine", 2).unwrap();
    b.add_section(0, BAR, "Short", 3).unwrap();
    let (x, y) = (a.export_updates().unwrap(), b.export_updates().unwrap());
    a.import(&y).unwrap();
    b.import(&x).unwrap();
    assert_eq!(a.snapshot().sections, b.snapshot().sections);
    let all = a.snapshot().sections;
    assert!(
        all.windows(2).all(|w| w[0].to <= w[1].from),
        "{}",
        shown(&a)
    );
    assert!(all.iter().all(|s| s.from < s.to));
}

#[test]
fn two_people_naming_and_moving_one_both_keep_what_they_did() {
    let mut a = song();
    let id = a.add_section(0, BAR, "A", 1).unwrap();
    let mut b = Project::new(Some(2)).unwrap();
    b.import(&a.export_updates().unwrap()).unwrap();
    let name = SectionEdit {
        name: Some("Bridge".into()),
        ..Default::default()
    };
    let place = SectionEdit {
        place: Some((BAR, 3 * BAR)),
        ..Default::default()
    };
    a.edit_section(&id, &name).unwrap();
    b.edit_section(&id, &place).unwrap();
    a.import(&b.export_updates().unwrap()).unwrap();
    assert_eq!(shown(&a), "Bridge 3840-11520 1");
}

#[test]
fn what_isnt_a_section_isnt_read_as_one() {
    let p = song();
    let map = p.doc().get_map("song");
    let put = |id: &str, at: LoroValue| {
        let key = format!("{SECTION}{id}");
        let m = map.insert_container(&key, LoroMap::new()).unwrap();
        m.insert("at", at).unwrap();
        m.insert("name", "x\n\u{0}y".repeat(1_000).as_str())
            .unwrap();
        m.insert("colour", 1e300).unwrap();
    };
    let two = |a: i64, b: i64| LoroValue::List(vec![LoroValue::I64(a), LoroValue::I64(b)].into());
    put("a", two(i64::MIN, i64::MAX));
    put("b", two(9, 3));
    put("c", LoroValue::Double(f64::NAN));
    put(
        "d",
        LoroValue::List(vec![LoroValue::Null, LoroValue::I64(3)].into()),
    );
    put("", two(1, 2));
    put(&"e".repeat(500), two(1, 2));
    map.insert(&format!("{SECTION}f"), 7).unwrap();
    p.doc().commit();
    let all = p.sections();
    assert_eq!(all.len(), 1);
    assert_eq!(
        (all[0].from, all[0].to, all[0].colour),
        (0, crate::MAX_TICK, 0)
    );
    assert!(all[0].name.chars().count() <= limits::NAME_MAX_CHARS && !all[0].name.contains('\n'));
}

#[test]
fn sections_are_read_again_only_when_one_changes() {
    let mut p = song();
    let t = p.add_node(None, crate::NodeKind::AudioTrack, "T").unwrap();
    p.add_section(0, BAR, "A", 1).unwrap();
    let was = p.snapshot().sections;
    p.set_fader_db(t, -3.0).unwrap();
    assert!(std::sync::Arc::ptr_eq(&was, &p.snapshot().sections));
    p.add_section(BAR, 2 * BAR, "B", 1).unwrap();
    assert_eq!(p.snapshot().sections.len(), 2);
}

#[test]
fn a_song_holds_only_so_many() {
    let mut p = song();
    for i in 0..MAX_SECTIONS as i64 {
        p.add_section(i, i + 1, "", 0).unwrap();
    }
    let n = MAX_SECTIONS as i64;
    assert!(p.add_section(n, n + 1, "", 0).is_err());
}
