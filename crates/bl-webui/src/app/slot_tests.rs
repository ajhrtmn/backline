//! What a plugin's slot and a send have to take hold of, by mouse and by
//! finger: the blend, and the sends in the mixer.

use super::around_tests::Hand;
use super::*;
use egui::{pos2, vec2, Pos2, Rect};

/// "Kick In" with one insert of `kind`, its settings open.
fn slot(kind: &str) -> Hand {
    let mut h = Hand::new(&[&format!("insert.add \"Kick In\" {kind}")]);
    let id = h.id("Kick In");
    h.app.edit.selected_track = Some(id.clone());
    h.app.panes.left = true;
    h.app.left = Left::Inspector;
    h.app.open_insert = Some((id, 0));
    h.rest();
    h
}

fn word(h: &mut Hand, text: &str) -> Option<Rect> {
    h.words().into_iter().find(|w| w.0 == text).map(|w| w.1)
}

/// The middle of the knob under a name.
fn knob_under(h: &mut Hand, name: &str) -> Pos2 {
    let r = word(h, name).unwrap_or_else(|| panic!("no {name}"));
    pos2(r.left() + 18.0, r.bottom() + 22.0)
}

fn blend(h: &Hand) -> f64 {
    let id = h.id("Kick In");
    let n = h.app.view.nodes.iter().find(|n| n.id == id).unwrap();
    n.inserts[0].blend.value
}

#[test]
fn every_slot_has_a_blend_to_turn_whoever_made_the_plugin() {
    let installed = bl_dsp::hosted_kind("VST3", "Big Verb").unwrap();
    for kind in ["compressor", bl_dsp::AIRWINDOWS[0].kind, &quote(&installed)] {
        let mut h = slot(kind);
        assert_eq!(blend(&h), 100.0, "{kind}");
        let at = knob_under(&mut h, "Blend");
        h.drag(at, at + vec2(0.0, 40.0));
        let now = blend(&h);
        assert!((0.0..90.0).contains(&now), "{kind}: {now}");
        h.app.run(&mut h.song, "undo", 0);
        assert_eq!(blend(&h), 100.0, "{kind}: one step");
        assert!(word(&mut h, "Gain match").is_some(), "{kind}");
    }
}

#[test]
fn the_instrument_and_midi_fx_have_no_blend() {
    let mut h = Hand::new(&["track.add instrument Keys", "midifx.add Keys arp"]);
    h.app.edit.selected_track = Some(h.id("Keys"));
    h.app.panes.left = true;
    h.app.left = Left::Inspector;
    h.rest();
    assert!(word(&mut h, "Blend").is_none());
}

#[test]
fn a_blend_is_explained_and_can_be_drawn_in_a_lane() {
    assert_eq!(
        crate::explain::setting_topic("eq", "EQ", bl_dsp::BLEND.id),
        "mixer.blend"
    );
    let card = bl_explain::card("mixer.blend").expect("there's a card");
    let says = card.short();
    assert!(says.contains("plugin"), "{says}");
    let mut h = slot("compressor");
    h.app.run(
        &mut h.song,
        "auto.draw \"Kick In\" 1.blend 1.1=20,3.1=20",
        0,
    );
    h.step(vec![]);
    let n = h.app.view.nodes.iter().find(|n| n.name == "Kick In");
    assert_eq!(n.unwrap().lanes.len(), 1);
}

/// The mixer, with `count` sends on "Kick In".
fn mixer(count: usize) -> Hand {
    let mut lines: Vec<String> = Vec::new();
    for i in 1..=count {
        lines.push(format!("track.add aux Bus{i}"));
        lines.push(format!("send.set \"Kick In\" Bus{i} -12"));
    }
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let mut h = Hand::new(&lines);
    h.app.tab = View::Mixer;
    h.size = vec2(1600.0, 1100.0);
    h.app.panes.left = false;
    h.rest();
    h
}

fn sends(h: &Hand) -> Vec<bl_web::SendView> {
    let n = h.app.view.nodes.iter().find(|n| n.name == "Kick In");
    n.unwrap().sends.clone()
}

/// The first place a send is named in: "Kick In" comes before the busses.
fn name_of(h: &mut Hand, bus: &str) -> Option<Rect> {
    word(h, bus)
}

#[test]
fn a_strip_shows_its_sends_with_a_knob_a_switch_and_a_side() {
    let mut h = mixer(3);
    for i in 1..=3 {
        let r = name_of(&mut h, &format!("Bus{i}")).expect("it's shown");
        let knob = pos2(r.left() - 32.0, r.center().y + 4.0);
        h.drag(knob, knob - vec2(0.0, 20.0));
        let got = sends(&h);
        assert!(got[i - 1].level_db > -12.0, "{got:?}");
        assert!(got[i..].iter().all(|s| s.level_db == -12.0), "{got:?}");
    }
    let r = name_of(&mut h, "Bus2").unwrap();
    h.click(pos2(r.left() - 9.0, r.center().y));
    let on: Vec<bool> = sends(&h).iter().map(|s| s.on).collect();
    assert_eq!(on, [true, false, true]);
    // Turning a send that's off leaves it off.
    let level = sends(&h)[1].level_db;
    let knob = pos2(r.left() - 32.0, r.center().y + 4.0);
    h.drag(knob, knob + vec2(0.0, 20.0));
    let s = sends(&h)[1].clone();
    assert!(!s.on && s.level_db < level, "{s:?}");
    let r = name_of(&mut h, "Bus1").unwrap();
    let words = h.words().into_iter();
    let near = |w: &(String, Rect)| w.0 == "POST" && (w.1.top() - r.bottom()).abs() < 12.0;
    let post = words
        .filter(near)
        .min_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    h.click(post.expect("it says POST").1.center());
    assert!(sends(&h)[0].pre && !sends(&h)[1].pre);
}

#[test]
fn a_click_on_a_sends_name_opens_all_it_can_do() {
    let mut h = mixer(1);
    for (word_, done) in [
        ("Turn off", (false, false)),
        ("Take it before the fader", (false, true)),
        ("Turn on", (true, true)),
    ] {
        let r = name_of(&mut h, "Bus1").unwrap();
        h.click(r.center());
        let all = h.words();
        let item = word(&mut h, word_).unwrap_or_else(|| panic!("no {word_} in {all:?}"));
        h.click(item.center());
        h.rest();
        let s = sends(&h)[0].clone();
        assert_eq!((s.on, s.pre), done, "{word_}");
    }
    let r = name_of(&mut h, "Bus1").unwrap();
    h.click(r.center());
    let item = word(&mut h, "Remove").expect("it can go");
    h.click(item.center());
    assert!(sends(&h).is_empty());
}

#[test]
fn every_send_can_be_reached_and_the_faders_stay_long_and_level() {
    let tall = |h: &Hand| -> Vec<Rect> { h.app.fader_hits.iter().map(|f| f.1).collect() };
    let mut h = mixer(8);
    h.size.y = 800.0;
    h.rest();
    let faders = tall(&h);
    assert!(faders.iter().all(|r| r.height() >= 120.0), "{faders:?}");
    let tops: Vec<f32> = faders.iter().map(|r| r.top()).collect();
    assert!(tops[..4].iter().all(|y| *y == tops[0]), "{tops:?}");
    // Down to the last, by wheel.
    let first = name_of(&mut h, "Bus1").expect("the first is in sight");
    let over = first.center();
    for _ in 0..12 {
        h.wheel(over, -40.0, egui::Modifiers::NONE);
    }
    let strip_top = first.top() - 60.0;
    let last = h.words().into_iter().find(|w| w.0 == "Bus8").unwrap().1;
    assert!(
        last.top() > strip_top && last.bottom() < tops[0],
        "{last:?}"
    );
    assert_eq!(sends(&h).iter().filter(|s| s.level_db != -12.0).count(), 0);
}
