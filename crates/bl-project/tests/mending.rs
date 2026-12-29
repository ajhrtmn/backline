//! Alpha piece 3's exit test: songs made by seed, damaged by seed, opened and
//! mended. None crashes, none loses what could still be read, and every repair
//! can be taken back.
//!
//! `BL_SEED=7 BL_SONGS=1` plays one again; without them, 60 songs.

use bl_model::{NodeKind, ProjectSnapshot};
use bl_project::mend::{self, judge::Does, judge::State};
use bl_project::{alternates::MAIN, ProjectBundle, ProjectError};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// A small dice (SplitMix64): the same on every machine.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn of(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn wav(file: &Path, dice: &mut Dice) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: [48_000, 44_100][dice.of(2)],
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(file, spec).unwrap();
    for _ in 0..200 + dice.of(400) {
        w.write_sample(dice.next() as i16).unwrap();
    }
    w.finalize().unwrap();
}

/// What a song was, in each of its documents, as it was closed.
struct Was {
    root: PathBuf,
    docs: BTreeMap<String, ProjectSnapshot>,
}

fn make(dir: &Path, dice: &mut Dice) -> Was {
    let root = dir.join("Song.backline");
    let mut b = ProjectBundle::create(&root, "Song", None).unwrap();
    let mut now = 1_700_000_000_000;
    for i in 0..3 + dice.of(8) {
        now += 1 + dice.of(5_000_000) as i64;
        match dice.of(6) {
            0 => {
                b.autosave(now).unwrap();
            }
            1 => {
                b.project_mut().save_version(&format!("V{i}"), now).unwrap();
            }
            2 if b.alternates().len() < 4 => {
                b.new_alternate(&format!("Other {i}"), None, false, now)
                    .unwrap();
            }
            3 => {
                let ids: Vec<_> = b.alternates().iter().map(|a| a.id.clone()).collect();
                b.switch_alternate(&ids[dice.of(ids.len())]).unwrap();
            }
            _ => {
                let kind = NodeKind::AudioTrack;
                let t = b
                    .project_mut()
                    .add_node(None, kind, &format!("T{i}"))
                    .unwrap();
                let src = dir.join(format!("Take {i}.wav"));
                wav(&src, dice);
                b.import_audio(&src, t, dice.of(100_000) as i64).unwrap();
                fs::remove_file(src).unwrap();
            }
        }
    }
    let mut docs = BTreeMap::new();
    for a in b.alternates().to_vec() {
        let song = b.look_at(&a.id, |p| Ok(p.snapshot())).unwrap();
        docs.insert(a.id, song);
    }
    b.close().unwrap();
    Was { root, docs }
}

/// Every file of the song but the repairs' own.
fn all(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for e in fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                if !p.ends_with("Mended") && !p.ends_with("Cache") {
                    dirs.push(p);
                }
            } else {
                let name = p.strip_prefix(root).unwrap().to_string_lossy();
                out.insert(name.replace('\\', "/"), fs::read(&p).unwrap());
            }
        }
    }
    out
}

/// Spoil some files. Gives how.
fn damage(root: &Path, dice: &mut Dice) -> Vec<String> {
    let mut done = Vec::new();
    for _ in 0..1 + dice.of(4) {
        let names: Vec<String> = all(root).into_keys().collect();
        if names.is_empty() {
            break;
        }
        // The song's own files more often than chance would have it.
        let own = ["Project/song.loro", "Project/assets.json"];
        let pick = |dice: &mut Dice| match dice.of(3) {
            0 => own[dice.of(2)].to_owned(),
            _ => names[dice.of(names.len())].clone(),
        };
        let name = pick(dice);
        let file = root.join(&name);
        let Ok(mut bytes) = fs::read(&file) else {
            continue;
        };
        let how = match dice.of(4) {
            0 => {
                for _ in 0..1 + dice.of(6) {
                    let at = dice.of(bytes.len());
                    if let Some(b) = bytes.get_mut(at) {
                        *b ^= 1 << dice.of(8);
                    }
                }
                fs::write(&file, bytes).unwrap();
                "flipped"
            }
            1 => {
                bytes.truncate(dice.of(bytes.len()));
                fs::write(&file, bytes).unwrap();
                "cut off"
            }
            2 => {
                fs::remove_file(&file).unwrap();
                "gone"
            }
            _ => {
                let other = root.join(pick(dice));
                let Ok(theirs) = fs::read(&other) else {
                    continue;
                };
                fs::write(&file, theirs).unwrap();
                fs::write(&other, bytes).unwrap();
                done.push(format!("with {}", other.display()));
                "swapped"
            }
        };
        done.push(format!("{how}: {name}"));
    }
    done
}

/// A song in a few words, for when it's lost.
fn brief(s: &ProjectSnapshot) -> String {
    let names: Vec<_> = s.walk().iter().map(|(_, n)| n.name.clone()).collect();
    format!("{} {names:?}", s.title)
}

/// Whether a song can be read from any file there that's it, or that was made
/// from it.
fn readable(files: &BTreeMap<String, Vec<u8>>, id: &str, song: &ProjectSnapshot) -> bool {
    // An id ends in who began it: an Alternate nobody worked on looks the
    // same as what it was made from, and isn't it.
    let began = |p: &bl_model::Project| {
        let ends = |b: u64| id.ends_with(&format!("{:08x}", (b ^ (b >> 32)) as u32));
        id == MAIN || p.born_last().is_some_and(ends)
    };
    files.values().any(|b| {
        let p = Some(b).filter(|b| b.starts_with(b"loro"));
        let p = p.and_then(|b| bl_model::Project::load(b, None).ok());
        p.is_some_and(|p| began(&p) && p.snapshot() == *song)
    })
}

#[derive(Default, Debug)]
struct Tally {
    songs: usize,
    opened_as_they_were: usize,
    mended_to_open: usize,
    afresh: usize,
    whole_again: usize,
    repairs: usize,
}

fn one(seed: u64, tally: &mut Tally) {
    let d = tempfile::tempdir().unwrap();
    let mut dice = Dice(seed);
    let was = make(d.path(), &mut dice);
    let root = &was.root;
    let good = all(root);
    let how = damage(root, &mut dice);
    let spoilt = all(root);
    let why = format!("seed {seed}: {how:?}");
    let now = 1_800_000_000_000;
    tally.songs += 1;

    // Looking, and trying to open, changes nothing.
    let found = mend::look(root, true).expect(&why);
    assert_eq!(all(root), spoilt, "{why}");
    let opens = match ProjectBundle::open(root, None) {
        Ok((b, _)) => {
            b.release();
            true
        }
        Err(ProjectError::AlreadyOpen(_)) => panic!("{why}"),
        Err(_) => {
            assert_eq!(all(root), spoilt, "{why}");
            false
        }
    };
    assert_eq!(opens, found.opens(), "{why}: {found:?}");
    let troubles = found.troubles(now);
    assert_eq!(!opens, troubles.iter().any(|t| t.stops), "{why}");
    assert!(troubles.iter().all(|t| !t.fixes.is_empty()), "{why}");

    // One tap, and it opens.
    let spoilt = all(root); // a crash's leftover lock may be gone
    let done = mend::mend_to_open(root, now).unwrap_or_else(|e| panic!("{why}: {e}"));
    let afresh = done.iter().any(|s| s.starts_with("A new song"));
    let mut repairs = done.len();
    // What's left, mended one by one while it's open.
    let (mut b, _) = ProjectBundle::open(root, None).unwrap_or_else(|e| panic!("{why}: {e}"));
    for _ in 0..40 {
        let troubles = b.examine().troubles(now);
        assert!(troubles.iter().all(|t| !t.stops), "{why}");
        // The first fix of each that works.
        let fixes = troubles.iter().flat_map(|t| &t.fixes);
        let mut other = fixes.filter(|f| !matches!(f.does, Does::Open(_) | Does::Afresh));
        if !other.any(|f| b.mend(&f.does, now).is_ok()) {
            break;
        }
        repairs += 1;
    }

    // Nothing that could still be read is lost.
    let ids: Vec<_> = b.alternates().iter().map(|a| a.id.clone()).collect();
    let songs: Vec<_> = ids
        .iter()
        .filter_map(|id| b.look_at(id, |p| Ok(p.snapshot())).ok())
        .collect();
    if !afresh {
        for (id, song) in &was.docs {
            let there = readable(&spoilt, id, song);
            let left = || b.examine().troubles(now);
            let are = || songs.iter().map(brief).collect::<Vec<_>>().join("; ");
            assert!(
                !there || songs.contains(song),
                "{why}: {id} is lost: {:?} WAS {} ARE {}",
                left(),
                brief(song),
                are()
            );
        }
    }
    // Every sound that's whole somewhere in the folder is in the song.
    for (name, bytes) in &good {
        let sound = name.starts_with("Audio Files/");
        let hash = blake3::hash(bytes).to_hex().to_string();
        // It's known by where it lies, or by a song that plays it.
        let lies = |(n, b): (&String, &Vec<u8>)| n.starts_with("Audio Files/") && b == bytes;
        let plays = |s: &ProjectSnapshot| {
            let all = s.walk();
            let mut clips = all.iter().flat_map(|(_, n)| n.every_clip());
            clips.any(|c| c.asset == format!("a-{}", &hash[..16]))
        };
        let there = spoilt.values().any(|b| b == bytes);
        let known = spoilt.iter().any(lies) || songs.iter().any(plays);
        if sound && there && known {
            let a = b.folder().find_by_hash(&hash);
            let a = a.unwrap_or_else(|| panic!("{why}: {name} isn't listed"));
            let now = fs::read(b.folder().abs_path(a)).unwrap_or_default();
            assert_eq!(&now, bytes, "{why}: {name}");
        }
    }
    let healthy = b.examine().docs.iter().all(|d| d.state == State::Whole);
    // It's a song like any other: it saves, closes and opens.
    let t = b
        .project_mut()
        .add_node(None, NodeKind::AudioTrack, "After");
    t.unwrap();
    let after = b.project().snapshot();
    b.close().unwrap();
    let (b, _) = ProjectBundle::open(root, None).unwrap();
    assert_eq!(b.project().snapshot(), after, "{why}");
    b.release();

    // And all of it can be taken back, to the last byte of what was spoilt.
    for _ in 0..repairs {
        mend::unmend(root, false).unwrap_or_else(|e| panic!("{why}: {e}"));
    }
    assert!(mend::unmend(root, false).is_err(), "{why}");
    let back = all(root);
    for (name, bytes) in &spoilt {
        // What was worked on since is another matter for the open document
        // and its autosaves, if no repair touched them.
        let own = name.ends_with(".loro") || name.ends_with(".json");
        if !own || repairs > 0 && name.starts_with("Audio Files") {
            assert_eq!(back.get(name), Some(bytes), "{why}: {name}");
        }
    }

    tally.repairs += repairs;
    tally.whole_again += usize::from(healthy && !afresh);
    tally.afresh += usize::from(afresh);
    tally.opened_as_they_were += usize::from(opens);
    tally.mended_to_open += usize::from(!opens);
}

/// Split in eight, so that they run beside each other.
fn songs(part: u64) {
    let from = |k: &str, or: u64| {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(or)
    };
    let (seed, n) = (from("BL_SEED", 1), from("BL_SONGS", 60));
    let mut tally = Tally::default();
    for s in (seed..seed + n).filter(|s| s % 8 == part) {
        one(s, &mut tally);
    }
    println!("{tally:?}");
}

#[test]
fn damaged_songs_open_and_are_mended_1() {
    songs(0);
}
#[test]
fn damaged_songs_open_and_are_mended_2() {
    songs(1);
}
#[test]
fn damaged_songs_open_and_are_mended_3() {
    songs(2);
}
#[test]
fn damaged_songs_open_and_are_mended_4() {
    songs(3);
}
#[test]
fn damaged_songs_open_and_are_mended_5() {
    songs(4);
}
#[test]
fn damaged_songs_open_and_are_mended_6() {
    songs(5);
}
#[test]
fn damaged_songs_open_and_are_mended_7() {
    songs(6);
}
#[test]
fn damaged_songs_open_and_are_mended_8() {
    songs(7);
}
