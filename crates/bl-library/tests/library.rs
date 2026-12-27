//! The library as the browser uses it: real folders, a real index.

use bl_commands::library::{SoundLibrary, SoundQuery};
use bl_library::Library;
use bl_loops::Song;
use std::path::{Path, PathBuf};
use std::time::Duration;

const SOON: Duration = Duration::from_secs(30);

/// A short WAV: a decaying note every `beat` samples.
fn wav(path: &Path, frames: u32, beat: u32, seed: u32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 22_050,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..frames {
        let since = (i % beat.max(1)) as f32 / 22_050.0;
        let v =
            (-since * 14.0).exp() * (since * (400.0 + seed as f32) * std::f32::consts::TAU).sin();
        w.write_sample((v * 20_000.0) as i16).unwrap();
    }
    w.finalize().unwrap();
}

struct Place {
    dir: tempfile::TempDir,
}

impl Place {
    fn new() -> Place {
        Place {
            dir: tempfile::tempdir().unwrap(),
        }
    }
    fn sounds(&self) -> PathBuf {
        // As the library stores it: links resolved.
        let p = self.dir.path().join("Sounds");
        std::fs::create_dir_all(&p).unwrap();
        let p = p.canonicalize().unwrap();
        PathBuf::from(p.to_str().unwrap().trim_start_matches(r"\\?\"))
    }
    fn open(&self) -> Library {
        Library::open(&self.dir.path().join("App"), &[]).unwrap()
    }
}

fn find(l: &Library, q: SoundQuery) -> Vec<String> {
    let q = SoundQuery { limit: 100, ..q };
    let p = l.search(&q).unwrap();
    assert_eq!(p.total, p.sounds.len());
    p.sounds.into_iter().map(|s| s.name).collect()
}

fn text(t: &str) -> SoundQuery {
    SoundQuery {
        text: t.into(),
        ..SoundQuery::default()
    }
}

/// Four sounds: three loops and a hit.
fn stocked() -> (Place, Library) {
    let p = Place::new();
    let s = p.sounds();
    wav(&s.join("Bass/Deep_120_Am.wav"), 44_100, 11_025, 1);
    wav(&s.join("Bass/Round_90_C.wav"), 58_800, 14_700, 2);
    wav(&s.join("Drums/Funky Beat 100bpm.wav"), 52_920, 13_230, 3);
    wav(&s.join("Drums/Kick One.wav"), 4_000, 4_000, 4);
    let mut l = p.open();
    l.add_folder(s.to_str().unwrap()).unwrap();
    assert!(l.settle(SOON));
    (p, l)
}

#[test]
fn sounds_are_found_by_name_folder_and_every_filter() {
    let (_p, l) = stocked();
    assert_eq!(l.state().sounds, 4);
    assert_eq!(l.state().to_hear, 0);
    assert_eq!(find(&l, text("")).len(), 4);
    assert_eq!(find(&l, text("BASS")), ["Deep_120_Am", "Round_90_C"]);
    assert_eq!(find(&l, text("beat funk")), ["Funky Beat 100bpm"]);
    // What looks like SQL or a wildcard is only text.
    for odd in ["%", "_1%", "' OR 1=1 --", "\"", "?"] {
        assert_eq!(find(&l, text(odd)).len(), 0, "{odd}");
    }
    let only = |loops| SoundQuery {
        loops: Some(loops),
        ..SoundQuery::default()
    };
    assert_eq!(find(&l, only(false)), ["Kick One"]);
    assert_eq!(find(&l, only(true)).len(), 3);
    assert_eq!(
        find(
            &l,
            SoundQuery {
                tempo: Some((95.0, 125.0)),
                ..SoundQuery::default()
            }
        ),
        ["Deep_120_Am", "Funky Beat 100bpm"]
    );
    assert_eq!(
        find(
            &l,
            SoundQuery {
                key: "Am"
                    .parse::<bl_model::Key>()
                    .ok()
                    .map(|k| bl_loops::LoopKey::new(k.tonic, Some(k.minor))),
                ..SoundQuery::default()
            }
        ),
        ["Deep_120_Am"]
    );
    let drums = l.search(&text("funky")).unwrap();
    assert_eq!(drums.total, 1);
}

#[test]
fn fits_agrees_with_the_rule_the_preview_uses() {
    let (_p, l) = stocked();
    let all = l
        .search(&SoundQuery {
            limit: 100,
            ..SoundQuery::default()
        })
        .unwrap()
        .sounds;
    for (tempo, key) in [
        (120.0, Some("Am")),
        (95.0, Some("C")),
        (174.0, None),
        (61.0, Some("F#")),
    ] {
        let song = Song {
            tempo,
            key: key.map(|k| k.parse().unwrap()),
        };
        let want: Vec<String> = all
            .iter()
            .filter(|s| bl_loops::fits_well(&s.facts, &song))
            .map(|s| s.name.clone())
            .collect();
        let got = find(
            &l,
            SoundQuery {
                fits: Some(song),
                ..SoundQuery::default()
            },
        );
        assert_eq!(got, want, "{song:?}");
    }
}

#[test]
fn new_changed_deleted_and_moved_files_are_noticed() {
    let (p, mut l) = stocked();
    let s = p.sounds();
    let kick = s.join("Drums/Kick One.wav");
    l.favourite(kick.to_str().unwrap(), Some(true)).unwrap();
    std::fs::create_dir_all(s.join("Hits")).unwrap();
    std::fs::rename(&kick, s.join("Hits/Kick Moved.wav")).unwrap();
    std::fs::remove_file(s.join("Bass/Round_90_C.wav")).unwrap();
    wav(&s.join("New Shaker.wav"), 3_000, 3_000, 9);
    l.rescan().unwrap();
    assert!(l.settle(SOON));
    assert_eq!(
        find(&l, text("")),
        [
            "Deep_120_Am",
            "Funky Beat 100bpm",
            "Kick Moved",
            "New Shaker"
        ]
    );
    let stars = SoundQuery {
        favourites: true,
        ..SoundQuery::default()
    };
    assert_eq!(
        find(&l, stars.clone()),
        ["Kick Moved"],
        "the star moved with it"
    );
    drop(l);
    // And it is remembered.
    let mut l = p.open();
    assert!(l.settle(SOON));
    assert_eq!(find(&l, stars), ["Kick Moved"]);
}

#[test]
fn a_drive_that_is_away_keeps_its_sounds_listed() {
    let (p, l) = stocked();
    drop(l);
    let s = p.sounds();
    std::fs::rename(&s, p.dir.path().join("Unplugged")).unwrap();
    let mut l = p.open();
    assert!(l.settle(SOON));
    let st = l.state();
    assert!(st.folders[0].missing);
    assert_eq!(st.sounds, 4);
}

#[test]
fn a_damaged_or_foreign_index_is_filled_again_and_stars_survive() {
    let (p, mut l) = stocked();
    let deep = p.sounds().join("Bass/Deep_120_Am.wav");
    l.favourite(deep.to_str().unwrap(), None).unwrap();
    drop(l);
    let db = p.dir.path().join("App/index.db");
    let good = std::fs::read(&db).unwrap();
    let mut torn = good.clone();
    torn.truncate(good.len() / 2);
    let mut scribbled = good;
    for b in scribbled.iter_mut().skip(4_096).step_by(7) {
        *b ^= 0x5a;
    }
    for (what, bytes) in [
        ("junk", b"not a database at all, but long enough".to_vec()),
        ("cut in half", torn),
        ("scribbled on", scribbled),
        ("empty", Vec::new()),
    ] {
        std::fs::write(&db, bytes).unwrap();
        let mut l = p.open();
        assert!(l.settle(SOON), "{what}");
        assert_eq!(find(&l, text("")).len(), 4, "{what}");
        assert_eq!(
            find(
                &l,
                SoundQuery {
                    favourites: true,
                    ..SoundQuery::default()
                }
            ),
            ["Deep_120_Am"],
            "{what}"
        );
    }
}

#[test]
fn folders_inside_each_other_are_never_searched_twice() {
    let (p, mut l) = stocked();
    let s = p.sounds();
    let inside = s.join("Bass");
    assert!(l
        .add_folder(s.to_str().unwrap())
        .unwrap_err()
        .contains("already"));
    assert!(l
        .add_folder(inside.to_str().unwrap())
        .unwrap_err()
        .contains("inside"));
    assert!(l
        .add_folder(p.dir.path().join("nope").to_str().unwrap())
        .is_err());
    assert!(l
        .add_folder(inside.join("Deep_120_Am.wav").to_str().unwrap())
        .unwrap_err()
        .contains("file"));
    l.remove_folder(s.to_str().unwrap()).unwrap();
    assert!(l.settle(SOON));
    assert_eq!(l.state().sounds, 0);
    assert!(l.remove_folder(s.to_str().unwrap()).is_err());
    // The other way round: the outer folder takes the inner one's place.
    l.add_folder(inside.to_str().unwrap()).unwrap();
    l.add_folder(s.to_str().unwrap()).unwrap();
    assert!(l.settle(SOON));
    let st = l.state();
    assert_eq!((st.folders.len(), st.sounds), (1, 4));
}

#[test]
fn folders_backline_found_can_be_left_out_and_put_back() {
    let p = Place::new();
    let s = p.sounds();
    wav(&s.join("Loop_100_E.wav"), 26_460, 13_230, 1);
    let app = p.dir.path().join("App");
    let gone = p.dir.path().join("not here");
    let mut l = Library::open(&app, &[s.clone(), gone.clone()]).unwrap();
    assert!(l.settle(SOON));
    let st = l.state();
    assert_eq!((st.folders.len(), st.sounds), (1, 1));
    assert!(st.folders[0].found);
    l.remove_folder(s.to_str().unwrap()).unwrap();
    drop(l);
    let mut l = Library::open(&app, std::slice::from_ref(&s)).unwrap();
    assert!(l.state().folders.is_empty(), "it stays out");
    l.add_folder(s.to_str().unwrap()).unwrap();
    assert!(l.settle(SOON));
    assert_eq!(l.state().sounds, 1);
}

#[test]
fn starring_and_removing_during_a_scan_wins_over_the_scan() {
    let p = Place::new();
    let s = p.sounds();
    for i in 0..600 {
        wav(&s.join(format!("Hit {i:03}.wav")), 60, 60, i);
    }
    let mut l = p.open();
    l.add_folder(s.to_str().unwrap()).unwrap();
    let first = s.join("Hit 000.wav");
    // Star one as soon as it turns up, unstar it, star it again.
    let mut done = false;
    for _ in 0..10_000 {
        if l.favourite(first.to_str().unwrap(), Some(true)).is_ok() {
            l.favourite(first.to_str().unwrap(), Some(false)).unwrap();
            done = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(done);
    l.rescan().unwrap();
    assert!(l.settle(SOON));
    assert_eq!(l.state().sounds, 600);
    assert!(find(
        &l,
        SoundQuery {
            favourites: true,
            ..SoundQuery::default()
        }
    )
    .is_empty());
    l.rescan().unwrap();
    l.remove_folder(s.to_str().unwrap()).unwrap();
    assert!(l.settle(SOON));
    assert_eq!(l.state().sounds, 0, "a scan under way didn't put them back");
}

#[test]
fn files_that_are_not_really_sounds_are_left_out() {
    let p = Place::new();
    let s = p.sounds();
    std::fs::write(s.join("Fake_120_Am.wav"), b"RIFF").unwrap();
    std::fs::write(s.join("Empty.mp3"), b"").unwrap();
    wav(&s.join("Real.wav"), 2_000, 2_000, 1);
    let mut l = p.open();
    l.add_folder(s.to_str().unwrap()).unwrap();
    assert!(l.settle(SOON));
    assert_eq!(find(&l, text("")), ["Real"]);
}

#[test]
fn a_folder_is_searched_however_its_path_is_typed() {
    let (p, l) = stocked();
    let sounds = p.sounds();
    let inside = |folder: &Path| {
        let q = SoundQuery {
            folder: Some(folder.to_str().unwrap().into()),
            ..SoundQuery::default()
        };
        find(&l, q).len()
    };
    assert_eq!(inside(&sounds), 4);
    assert_eq!(inside(&sounds.join("Bass")), 2);
    assert_eq!(inside(&sounds.join("Bass/../Drums")), 2);
    // A folder around the library's own holds all of it.
    assert_eq!(inside(sounds.parent().unwrap()), 4);
    assert_eq!(inside(&sounds.join("Not here")), 0);
    #[cfg(unix)]
    {
        let link = sounds.parent().unwrap().join("Link");
        std::os::unix::fs::symlink(&sounds, &link).unwrap();
        assert_eq!(inside(&link.join("Bass")), 2);
    }
}

#[test]
fn a_sound_is_found_however_its_path_is_typed() {
    let (p, mut l) = stocked();
    let sounds = p.sounds();
    let deep = sounds.join("Bass").join("Deep_120_Am.wav");
    let other = sounds.join("Bass/../Bass/Deep_120_Am.wav");
    let typed = other.to_str().unwrap();
    assert!(l.sound(typed).unwrap().is_some());
    assert!(l.favourite(typed, Some(true)).unwrap());
    // One star, under the path the library uses.
    let s = l.sound(deep.to_str().unwrap()).unwrap().unwrap();
    assert!(s.favourite);
    assert!(!l.favourite(typed, None).unwrap());
    assert!(l.favourite("nowhere/at/all.wav", None).is_err());
}

/// Tests and the app's smoke test say so: a Mac can have tens of thousands
/// of Apple's loops, and they'd be listened to for hours.
#[test]
fn without_a_home_none_of_this_computers_folders_are_looked_through() {
    assert!(bl_library::usual_folders(None).is_empty());
    let home = std::path::Path::new("/Users/someone");
    assert_eq!(
        bl_library::usual_folders(Some(home)).len(),
        if cfg!(target_os = "macos") { 2 } else { 0 }
    );
}
