use super::*;
use bl_model::{ClipId, NodeKind};
use std::fs;
use std::path::PathBuf;

const NOW: i64 = 1_800_000_000_000;

fn wav(file: &Path, seed: u32) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(file, spec).unwrap();
    for i in 0..500u32 {
        w.write_sample((i.wrapping_mul(seed * 77 + 1)) as i16)
            .unwrap();
    }
    w.finalize().unwrap();
}

struct Song {
    dir: tempfile::TempDir,
    root: PathBuf,
    b: ProjectBundle,
    track: bl_model::NodeId,
}

fn song() -> Song {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Song.backline");
    let mut b = ProjectBundle::create(&root, "Song", None).unwrap();
    let track = b
        .project_mut()
        .add_node(None, NodeKind::AudioTrack, "Gtr")
        .unwrap();
    Song {
        dir,
        root,
        b,
        track,
    }
}

impl Song {
    /// A sound at `at`; gives its clip.
    fn add(&mut self, name: &str, seed: u32, at: i64) -> ClipId {
        let file = self.dir.path().join(format!("{name}.wav"));
        wav(&file, seed);
        self.b.import_audio(&file, self.track, at).unwrap();
        let s = self.b.project().snapshot();
        let clips = &s.find(self.track).unwrap().clips;
        clips.iter().find(|c| c.start == at).unwrap().id.clone()
    }
    fn unused(&self) -> Vec<String> {
        let all = self.b.spares().unwrap().unused.into_iter();
        all.map(|s| s.path.rsplit('/').next().unwrap().to_owned())
            .collect()
    }
    fn there(&self, name: &str) -> bool {
        self.root.join("Audio Files").join(name).exists()
    }
}

#[test]
fn only_what_nothing_uses_goes_and_all_of_it_comes_back() {
    let mut s = song();
    s.add("kept", 1, 0);
    let c = s.add("dropped", 2, 10_000);
    assert!(s.unused().is_empty());
    assert!(s.b.clean_up(NOW).unwrap().is_empty());
    s.b.project_mut().delete_clip(&c).unwrap();
    assert_eq!(s.unused(), ["dropped.wav"]);
    let was = fs::read(s.root.join("Audio Files/dropped.wav")).unwrap();
    assert_eq!(s.b.clean_up(NOW).unwrap().len(), 1);
    assert!(!s.there("dropped.wav") && s.there("kept.wav"));
    // It isn't "missing", and is in the bin with its size.
    assert!(s.b.examine().troubles(NOW).is_empty());
    let bin = bin(&s.root);
    assert_eq!(
        (bin.len(), &bin[0].paths[..]),
        (1, &["Audio Files/dropped.wav".to_owned()][..])
    );
    assert!(bin[0].bytes >= was.len() as u64);
    assert_eq!(bin[0].until_ms - NOW, 30 * DAY_MS);
    // The clip that's undone finds it again.
    assert!(s.b.project_mut().undo().unwrap());
    assert_eq!(s.b.glance().sounds.len(), 1);
    assert_eq!(s.b.put_back(bin[0].number).unwrap(), 1);
    assert_eq!(
        fs::read(s.root.join("Audio Files/dropped.wav")).unwrap(),
        was
    );
    assert!(s.b.examine().troubles(NOW).is_empty() && super::bin(&s.root).is_empty());
    assert!(s.b.put_back(1).is_err());
}

#[test]
fn a_version_an_alternate_or_a_second_copy_keeps_its_sounds() {
    let mut s = song();
    for (n, at) in [("a", 0), ("b", 10_000), ("c", 20_000), ("d", 30_000)] {
        s.add(n, at as u32 + 3, at);
    }
    let clip = |s: &Song, at: i64| {
        let song = s.b.project().snapshot();
        let clips = song.find(s.track).unwrap().clips.clone();
        clips.iter().find(|c| c.start == at).unwrap().id.clone()
    };
    // "a" is in a Version only, "b" in an Alternate, "c" in a copy, "d" gone.
    s.b.new_alternate("Other", None, false, NOW).unwrap();
    for at in [0, 20_000, 30_000] {
        let c = clip(&s, at);
        s.b.project_mut().delete_clip(&c).unwrap();
    }
    s.b.switch_alternate("song").unwrap();
    for at in [10_000, 20_000, 30_000] {
        let c = clip(&s, at);
        s.b.project_mut().delete_clip(&c).unwrap();
    }
    s.b.project_mut().save_version("Early", NOW).unwrap();
    let c = clip(&s, 0);
    s.b.project_mut().delete_clip(&c).unwrap();
    s.b.save().unwrap();
    let all = s.b.spares().unwrap();
    let names = |v: &[Spare]| v.iter().map(|s| s.path.clone()).collect::<BTreeSet<_>>();
    let set = |v: &[&str]| {
        v.iter()
            .map(|n| format!("Audio Files/{n}.wav"))
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(names(&all.unused), set(&["c", "d"]));
    assert_eq!(names(&all.only_versions), set(&["a"]));
    assert_eq!(all.only_versions[0].versions, ["Early"]);
    // The copy still plays "c".
    let mut copy =
        Project::load(&fs::read(s.root.join("Project/song.loro")).unwrap(), None).unwrap();
    let id = all
        .unused
        .iter()
        .find(|s| s.path.ends_with("c.wav"))
        .unwrap()
        .id
        .clone();
    let t = copy.add_node(None, NodeKind::AudioTrack, "There").unwrap();
    let clip = bl_model::Clip {
        asset: id,
        length: 10,
        ..Default::default()
    };
    copy.add_clip(t, &clip).unwrap();
    fs::write(s.root.join("Project/song 2.loro"), copy.save().unwrap()).unwrap();
    assert_eq!(s.unused(), ["d.wav"]);
}

#[test]
fn nothing_is_thrown_away_while_an_alternate_cant_be_read() {
    let mut s = song();
    let c = s.add("x", 1, 0);
    let id = s.b.new_alternate("Other", None, false, NOW).unwrap();
    s.b.switch_alternate("song").unwrap();
    s.b.project_mut().delete_clip(&c).unwrap();
    let root = s.root.clone();
    s.b.close().unwrap();
    fs::write(
        root.join(format!("Project/Alternates/{id}.loro")),
        "loro no",
    )
    .unwrap();
    let mut b = ProjectBundle::open(&root, None).unwrap().0;
    let why = b.clean_up(NOW).unwrap_err().to_string();
    assert!(
        why.contains("mend that first") && why.contains("Other"),
        "{why}"
    );
    assert!(root.join("Audio Files/x.wav").exists());
}

#[test]
fn a_name_that_was_taken_since_costs_neither_sound() {
    let mut s = song();
    let c = s.add("Take", 1, 0);
    s.b.project_mut().delete_clip(&c).unwrap();
    let old = fs::read(s.root.join("Audio Files/Take.wav")).unwrap();
    s.b.clean_up(NOW).unwrap();
    s.add("Take", 2, 0);
    let new = fs::read(s.root.join("Audio Files/Take.wav")).unwrap();
    assert_ne!(old, new);
    // By number, and as the last repair, and made again.
    s.b.put_back(1).unwrap();
    assert_eq!(fs::read(s.root.join("Audio Files/Take.wav")).unwrap(), new);
    assert_eq!(
        fs::read(s.root.join("Audio Files/Take 2.wav")).unwrap(),
        old
    );
    s.b.unmend(true).unwrap();
    assert!(!s.there("Take 2.wav") && s.there("Take.wav"));
    s.b.unmend(false).unwrap();
    assert!(s.there("Take 2.wav") && s.there("Take.wav"));
    assert_eq!(s.b.folder().manifest().assets.len(), 2);
    assert!(s.b.examine().troubles(NOW).is_empty());
    // And when the song's closed.
    let root = s.root.clone();
    s.b.close().unwrap();
    crate::mend::unmend(&root, true).unwrap();
    crate::mend::unmend(&root, false).unwrap();
    let b = ProjectBundle::open(&root, None).unwrap().0;
    assert_eq!(b.folder().manifest().assets.len(), 2);
    assert!(b.examine().troubles(NOW).is_empty());
}

#[test]
fn what_was_recorded_after_a_repair_stays_when_the_repair_is_taken_back() {
    let mut s = song();
    s.add("a", 1, 0);
    s.b.save().unwrap();
    fs::copy(
        s.root.join("Audio Files/a.wav"),
        s.dir.path().join("away.wav"),
    )
    .unwrap();
    fs::remove_file(s.root.join("Audio Files/a.wav")).unwrap();
    let place = Some(s.dir.path().to_path_buf());
    s.b.mend(&crate::mend::judge::Does::Find(place), NOW)
        .unwrap();
    s.add("b", 2, 10_000);
    s.b.unmend(false).unwrap();
    let left = s.b.glance().sounds;
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(left[0].path.ends_with("a.wav"));
}

#[test]
fn the_bin_is_kept_a_month_whatever_the_clock_says_when_it_went_in() {
    let mut s = song();
    for (i, at) in [NOW, 5, NOW + 20 * DAY_MS, NOW + 9_000 * DAY_MS]
        .into_iter()
        .enumerate()
    {
        let c = s.add(&format!("s{i}"), 10 + i as u32, 0);
        s.b.project_mut().delete_clip(&c).unwrap();
        s.b.clean_up(at).unwrap();
    }
    let left = |s: &Song| bin(&s.root).iter().map(|b| b.number).collect::<Vec<_>>();
    empty_the_old(&s.root, NOW + 30 * DAY_MS);
    assert_eq!(left(&s), [4, 3, 2, 1]);
    empty_the_old(&s.root, NOW + 31 * DAY_MS);
    assert_eq!(left(&s), [4, 3, 2]);
    empty_the_old(&s.root, 0);
    empty_the_old(&s.root, i64::MIN);
    assert_eq!(left(&s), [4, 3, 2]);
    // By hand, all of it; and a repair's originals aren't part of that.
    crate::mend::step::make(&Real, &s.root, "x", NOW, &[]).unwrap();
    assert!(empty_bin(&s.root).unwrap() > 0);
    assert!(left(&s).is_empty());
    assert_eq!(step::made(&s.root).len(), 1);
}

#[test]
fn a_mix_that_was_exported_is_never_unused() {
    let mut s = song();
    let mix = s.dir.path().join("mix.wav");
    wav(&mix, 9);
    s.b.folder_mut()
        .import(&mix, AssetKind::Bounce, "Mix")
        .unwrap();
    assert!(s.unused().is_empty());
}

#[test]
fn a_join_says_what_it_was_made_of_and_its_sources_go_when_no_version_needs_them() {
    let mut s = song();
    let (a, b) = (s.add("a", 1, 0), s.add("b", 2, 500));
    s.b.project_mut().save_version("Before", NOW).unwrap();
    s.b.join_clips(&[a, b]).unwrap();
    let mut made = Vec::new();
    crate::made::read(&s.root, |m| {
        made.push(m);
        true
    });
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].of.len(), 2);
    assert!(s.b.folder().get(&made[0].made).is_some());
    // The place in the song's history can be gone back to.
    let hex = &made[0].moment;
    let key: Vec<u8> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    let then =
        s.b.project()
            .past()
            .unwrap()
            .moment(&key)
            .unwrap()
            .song()
            .unwrap();
    assert_eq!(then.find(s.track).unwrap().clips.len(), 2);
    let all = s.b.spares().unwrap();
    assert_eq!((all.unused.len(), all.only_versions.len()), (0, 2));
}

#[test]
fn what_was_found_before_the_song_changed_is_not_gone_by() {
    let mut s = song();
    let one = s.add("one", 1, 0);
    s.b.project_mut().delete_clip(&one).unwrap();
    let found = s.b.spares().unwrap();
    assert_eq!(found.unused.len(), 1);
    // It's played again, by the time the button is pressed.
    assert!(s.b.project_mut().undo().unwrap());
    s.b.expect_clean(found);
    assert!(s.b.clean_up(1).unwrap().is_empty());
    s.b.project_mut().delete_clip(&one).unwrap();
    let found = s.b.spares().unwrap();
    s.b.expect_clean(found);
    assert_eq!(s.b.clean_up(1).unwrap().len(), 1);
}

/// Undo doesn't know of files: a clip that comes back after a clean-up finds
/// its sound in the bin, by the same button as any that's missing.
#[test]
fn a_clip_thats_undone_after_a_clean_up_is_found_in_the_bin() {
    let mut s = song();
    let c = s.add("one", 1, 0);
    s.b.project_mut().delete_clip(&c).unwrap();
    assert_eq!(s.b.clean_up(NOW).unwrap().len(), 1);
    assert!(s.b.project_mut().undo().unwrap());
    assert_eq!(s.b.glance().sounds.len(), 1);
    s.b.mend(&crate::mend::judge::Does::Find(None), NOW)
        .unwrap();
    assert!(s.b.examine().troubles(NOW).is_empty());
    let clip = &s.b.project().snapshot().roots[0].clips[0];
    assert!(s.b.playable_path(&clip.asset).unwrap().is_file());
}
