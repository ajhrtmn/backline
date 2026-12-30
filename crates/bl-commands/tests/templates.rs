//! Strips, patches and templates as people use them: saved from one song,
//! used in another, typed by name.

use bl_commands::templates::{fill_song, song_templates};
use bl_commands::{run, Context, WithLibrary};
use bl_model::Project;
use bl_templates::{Kind, MemoryStore, TemplateStore};

const CTX: Context = Context { now_ms: 0 };

struct Desk {
    song: Project,
    store: MemoryStore,
}

impl Desk {
    fn new() -> Desk {
        let mut song = Project::new(Some(1)).unwrap();
        bl_commands::start_song(&mut song).unwrap();
        Desk {
            song,
            store: MemoryStore::default(),
        }
    }
    fn go(&mut self, line: &str) -> Result<String, String> {
        let mut ws = WithLibrary {
            song: &mut self.song,
            library: None,
            templates: Some(&mut self.store),
        };
        run(&mut ws, line, &CTX)
            .map(|o| o.message)
            .map_err(|e| e.to_string())
    }
    fn ok(&mut self, line: &str) -> String {
        self.go(line).unwrap_or_else(|e| panic!("{line}: {e}"))
    }
    fn next_song(&mut self) {
        self.song = Project::new(Some(2)).unwrap();
    }
}

#[test]
fn a_saved_strip_goes_on_any_track_and_can_be_the_usual_one() {
    let mut d = Desk::new();
    d.ok("track.add audio Vox");
    d.ok("strip.apply Vox vocal");
    d.ok("insert.add Vox reverb");
    assert!(d
        .go("strip.save Vox Vocal")
        .unwrap_err()
        .contains("comes with Backline"));
    assert!(d.ok("strip.save Vox \"My vocal\"").contains("saved strip"));
    let e = d.go("strip.save Vox \"my VOCAL\"").unwrap_err();
    assert!(e.contains("--replace"), "{e}");
    assert!(d
        .ok("strip.save Vox \"my vocal\" --replace")
        .contains("Old Copies"));
    assert!(d.ok("strips").contains("my vocal"));

    d.next_song();
    d.ok("track.add audio A");
    assert!(d.ok("strip.apply A \"My Vocal\"").contains("my vocal"));
    assert_eq!(d.song.snapshot().roots[0].inserts.len(), 4);
    d.ok("strip.default audio \"my vocal\"");
    assert!(d.ok("track.add audio B").contains("my vocal strip"));
    assert_eq!(d.song.snapshot().roots[1].inserts.len(), 4);
    assert!(d.song.undo().unwrap());
    assert_eq!(d.song.snapshot().roots.len(), 1, "one undo step");
    // Gone from this computer: the track still comes, and it says so.
    d.ok("strip.remove \"my vocal\"");
    let said = d.ok("track.add audio C");
    assert!(said.contains("\"my vocal\" isn't here"), "{said}");
    let e = d.go("strip.apply A nope").unwrap_err();
    assert!(e.contains("mix bus"), "{e}");
    d.ok("track.add audio Bare");
    d.ok("strip.apply Bare empty");
    assert!(d
        .go("strip.save Bare x")
        .unwrap_err()
        .contains("no inserts"));
}

#[test]
fn a_patch_is_saved_applied_and_added() {
    let mut d = Desk::new();
    assert!(d.ok("patches").contains("no patches yet"));
    d.ok("track.add aux Plate");
    d.ok("track.add instrument Pad");
    d.ok("instrument.set Pad keys");
    d.ok("send.set Pad Plate -10");
    d.ok("patch.save Pad");
    assert_eq!(d.ok("patches"), "Pad");

    d.next_song();
    d.ok("track.add instrument Lead");
    d.ok("track.add audio Gtr");
    let said = d.ok("patch.apply Lead pad");
    assert!(
        said.contains("sounds like \"Pad\"") && said.contains("no \"Plate\""),
        "{said}"
    );
    let lead = d.song.snapshot().roots[0].clone();
    assert_eq!(lead.name, "Lead");
    assert_eq!(lead.instrument.unwrap().kind, "keys");
    assert!(d.go("patch.apply Gtr Pad").is_err());
    d.ok("track.add stack Synths");
    assert!(d.ok("patch.add Pad --in Synths").contains("\"Synths/Pad\""));
    d.ok("patch.add Pad");
    d.ok("patch.add Pad");
    let names: Vec<String> = d
        .song
        .snapshot()
        .roots
        .iter()
        .map(|n| n.name.clone())
        .collect();
    assert_eq!(names, ["Lead", "Gtr", "Synths", "Pad", "Pad 2"]);
    assert!(d
        .go("patch.add Nope")
        .unwrap_err()
        .contains("there are Pad"));
    d.ok("patch.remove Pad");
    assert!(d
        .go("patch.add Pad")
        .unwrap_err()
        .contains("haven't saved any"));
}

#[test]
fn every_stock_template_makes_a_song_with_nothing_to_undo() {
    let all = song_templates(None).unwrap();
    assert!(all.len() >= 4 && all.iter().all(|(_, stock)| *stock));
    for (t, _) in all {
        let mut p = Project::new(Some(5)).unwrap();
        let said = fill_song(&mut p, &t.name).unwrap_or_else(|e| panic!("{}: {e}", t.name));
        assert_eq!(said, "", "{}", t.name);
        assert!(p.snapshot().roots.len() >= 3, "{}", t.name);
        assert!(!p.undo().unwrap(), "{}: nothing to undo", t.name);
        assert_eq!(p.master_inserts().len(), 1);
    }
}

#[test]
fn a_song_becomes_a_template_and_a_song_again() {
    let mut d = Desk::new();
    d.ok("template.add Band");
    d.ok("song.tempo 97");
    d.ok("song.key \"F# minor\"");
    assert!(d
        .go("template.save band")
        .unwrap_err()
        .contains("comes with Backline"));
    d.ok("template.save \"Us live\"");
    assert!(d.ok("templates").starts_with("Us live"));
    let before = d.song.snapshot();
    let mut p = Project::new(Some(9)).unwrap();
    let mut ws = WithLibrary {
        song: &mut p,
        library: None,
        templates: Some(&mut d.store),
    };
    assert_eq!(fill_song(&mut ws, "us live").unwrap(), "");
    assert!(fill_song(&mut ws, "nope").is_err());
    let s = p.snapshot();
    assert_eq!(
        (s.tempo.start_bpm(), s.settings.key),
        (97.0, before.settings.key)
    );
    assert_eq!(s.walk().len(), before.walk().len());
}

#[test]
fn installed_plugins_keep_their_settings_through_a_patch() {
    // A store that keeps states, as the one on disk does.
    #[derive(Default)]
    struct Keeper(MemoryStore, Vec<(String, Vec<u8>)>);
    impl TemplateStore for Keeper {
        fn list(&self, k: Kind) -> Result<Vec<bl_templates::Entry>, String> {
            self.0.list(k)
        }
        fn load(&self, k: Kind, n: &str) -> Result<Option<bl_templates::Template>, String> {
            self.0.load(k, n)
        }
        fn save(
            &mut self,
            t: &bl_templates::Template,
            r: bool,
        ) -> Result<bool, bl_templates::SaveError> {
            self.0.save(t, r)
        }
        fn remove(&mut self, k: Kind, n: &str) -> Result<(), String> {
            self.0.remove(k, n)
        }
        fn state(&self, h: &str) -> Result<Vec<u8>, String> {
            self.1
                .iter()
                .find(|(k, _)| k == h)
                .map(|(_, b)| b.clone())
                .ok_or("gone".into())
        }
        fn keep_state(&mut self, b: &[u8]) -> Result<String, String> {
            let d = tempfile::tempdir().unwrap();
            let h = bl_assets::states::write_state(d.path(), b).map_err(|e| e.to_string())?;
            self.1.push((h.clone(), b.to_vec()));
            Ok(h)
        }
    }
    let d = tempfile::tempdir().unwrap();
    let mut store = Keeper::default();
    let mut a =
        bl_project::ProjectBundle::create(d.path().join("A.backline"), "A", Some(1)).unwrap();
    let mut b =
        bl_project::ProjectBundle::create(d.path().join("B.backline"), "B", Some(2)).unwrap();
    let mut go = |song: &mut dyn bl_commands::Workspace, line: &str| {
        let mut ws = WithLibrary {
            song,
            library: None,
            templates: Some(&mut store),
        };
        run(&mut ws, line, &CTX)
            .map(|o| o.message)
            .unwrap_or_else(|e| panic!("{line}: {e}"))
    };
    go(&mut a, "track.add audio Vox");
    let vox = a.project().snapshot().roots[0].id;
    let hash = bl_assets::states::write_state(a.root(), b"its own settings").unwrap();
    let mut eq = bl_model::Insert::new("ext:VST3:Big EQ", vec![]);
    eq.state = Some(hash.clone());
    a.project_mut().set_inserts(vox, &[eq]).unwrap();
    assert_eq!(go(&mut a, "patch.save Vox"), "saved patch \"Vox\"");
    go(&mut b, "patch.add Vox");
    assert_eq!(
        b.project().snapshot().roots[0].inserts[0].state.as_deref(),
        Some(&*hash)
    );
    assert_eq!(
        bl_assets::states::read_state(b.root(), &hash).unwrap(),
        b"its own settings"
    );
    // With no folder there's nowhere to put them: the plugin comes, and it says so.
    let mut loose = Project::new(Some(3)).unwrap();
    let said = go(&mut loose, "patch.add Vox");
    assert!(
        said.contains("without the settings of Big EQ") && said.contains("folder first"),
        "{said}"
    );
    assert!(loose.snapshot().roots[0].inserts[0].state.is_none());
}

mod fuzz {
    use super::*;
    use bl_commands::quote;
    use proptest::prelude::*;

    fn track() -> impl Strategy<Value = String> {
        prop::sample::select(vec![
            "Vox", "Pad", "Band", "Kick", "Plate", "master", "nope",
        ])
        .prop_map(String::from)
    }

    fn saved() -> impl Strategy<Value = String> {
        prop_oneof![
            4 => prop::sample::select(vec!["one", "Two", "ONE", "Band", "vocal"]).prop_map(String::from),
            1 => prop::sample::select(vec!["", "../x", "a/b", "CON", "x.", "\u{202e}x"]).prop_map(String::from),
            1 => ".{0,90}",
        ]
    }

    fn command() -> impl Strategy<Value = String> {
        let flag = || prop::sample::select(vec!["", " --replace"]);
        prop_oneof![
            2 => (track(), saved(), flag()).prop_map(|(t, n, f)| format!("strip.save {t} {}{f}", quote(&n))),
            3 => (track(), saved(), flag()).prop_map(|(t, n, f)| format!("patch.save {t} {}{f}", quote(&n))),
            2 => (saved(), flag()).prop_map(|(n, f)| format!("template.save {}{f}", quote(&n))),
            2 => (track(), saved()).prop_map(|(t, n)| format!("strip.apply {t} {}", quote(&n))),
            3 => (track(), saved()).prop_map(|(t, n)| format!("patch.apply {t} {}", quote(&n))),
            3 => saved().prop_map(|n| format!("patch.add {}", quote(&n))),
            1 => (saved(), track()).prop_map(|(n, t)| format!("patch.add {} --in {t}", quote(&n))),
            2 => saved().prop_map(|n| format!("template.add {}", quote(&n))),
            1 => (prop::sample::select(vec!["strip", "patch", "template"]), saved())
                .prop_map(|(k, n)| format!("{k}.remove {}", quote(&n))),
            1 => track().prop_map(|t| format!("track.delete {t}")),
            1 => prop::sample::select(vec!["strips", "patches", "templates", "undo", "redo"])
                .prop_map(String::from),
        ]
    }

    proptest! {
        // `PROPTEST_CASES` raises it (nightly).
        #![proptest_config(ProptestConfig::with_cases(
            std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(48)
        ))]

        /// Any run of saves and uses, sensible or not: a refused command
        /// changes nothing, one that worked is one undo step, saving never
        /// touches the song, and the song still loads.
        #[test]
        fn any_run_of_saves_and_uses_leaves_a_sound_song(lines in proptest::collection::vec(command(), 1..14)) {
            let mut d = Desk::new();
            for l in [
                "track.add aux Plate",
                "track.add stack Band",
                "track.add audio Kick --in Band",
                "track.add audio Vox",
                "strip.apply Vox vocal",
                "send.add Vox Plate -12",
                "track.add instrument Pad",
            ] {
                d.ok(l);
            }
            for l in &lines {
                let before = d.song.snapshot();
                let done = d.go(l);
                let after = d.song.snapshot();
                if done.is_err() || bl_commands::templates::is_store_command(l) {
                    prop_assert_eq!(&before, &after, "{}", l);
                } else if before != after && l != "undo" && l != "redo" {
                    prop_assert!(d.song.undo().unwrap());
                    prop_assert_eq!(&before, &d.song.snapshot(), "one undo step: {}", l);
                    prop_assert!(d.song.redo().unwrap());
                }
                prop_assert!(after.walk().len() <= bl_model::limits::MAX_NODES);
            }
            let again = Project::load(&d.song.save().unwrap(), Some(9)).unwrap();
            prop_assert_eq!(again.snapshot(), d.song.snapshot());
        }
    }
}

/// What an installed plugin is set to now is asked of it first, or a copy
/// would start with what it was set to when the song was last saved.
#[test]
fn copies_ask_the_plugins_for_their_settings_first() {
    use bl_commands::templates::needs_plugins;
    for line in [
        "track.duplicate Vox",
        "insert.copy Vox 1",
        "insert.duplicate Vox 1",
    ] {
        assert!(needs_plugins(line), "{line}");
    }
    assert!(!needs_plugins("track.rename Vox Lead"));
}
