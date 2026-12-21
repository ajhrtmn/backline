//! Nothing ships unexplained: every plugin Backline makes or hosts by name,
//! every setting on it, and every modulator and MIDI FX. This is the test
//! that fails when someone adds a knob without saying what it does.

use bl_explain::{card, pages, plugin_topic};

fn made_here() -> impl Iterator<Item = &'static bl_dsp::PluginSpec> {
    let kinds = [
        bl_dsp::CATALOG,
        bl_dsp::INSTRUMENTS,
        bl_dsp::MIDI_FX,
        bl_dsp::MODULATORS,
    ];
    kinds.into_iter().flatten()
}

#[test]
fn every_setting_of_every_built_in_plugin_is_explained() {
    let mut missing = Vec::new();
    for s in made_here().filter(|s| !s.kind.starts_with("airwindows_")) {
        if card(s.kind).is_none() {
            missing.push(s.kind.to_owned());
        }
        for p in s.params {
            let topic = format!("{}.{}", s.kind, p.id);
            if card(&topic).is_none() {
                missing.push(topic);
            }
        }
    }
    assert!(
        missing.is_empty(),
        "add these to content/explainers: {missing:?}"
    );
}

#[test]
fn plugin_pages_explain_only_settings_that_exist() {
    for page in pages() {
        let Some(spec) = made_here().find(|s| s.kind == page.key) else {
            continue; // the mixer, editing…
        };
        assert_eq!(page.intro.name, spec.name, "{}.md", page.key);
        for id in page.sections.iter().flat_map(|s| &s.ids) {
            assert!(
                spec.param(id).is_some(),
                "{}.md explains {id}, which isn't there",
                page.key
            );
        }
    }
}

#[test]
fn every_airwindows_effect_gets_its_kind_explained() {
    for s in bl_dsp::AIRWINDOWS {
        let topic = plugin_topic(s.kind, s.group, s.name);
        assert!(card(&topic).is_some());
        assert_ne!(topic, "plugins.other", "{} ({})", s.name, s.group);
    }
}
