//! What's held in memory, and for how long (AJ: memory is for what's being
//! worked on). Every byte asked for is counted, so these are exact, and the
//! budgets are pass or fail in any build. One test: they'd count each
//! other's.

use bl_model::{Clip, NodeKind, Project};
use bl_project::ProjectBundle;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};

struct Count;
static HELD: AtomicIsize = AtomicIsize::new(0);

// SAFETY: every call goes to the system allocator unchanged.
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        HELD.fetch_add(l.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        HELD.fetch_sub(l.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static COUNT: Count = Count;

fn held() -> isize {
    HELD.load(Ordering::Relaxed) / 1_000
}

/// 64 tracks of 40 clips, 200 Versions with 8 edits before each.
fn long_life(p: &mut Project) {
    let mut tracks = Vec::new();
    let mut clips = Vec::new();
    for i in 0..64 {
        let kind = NodeKind::AudioTrack;
        let t = p.add_node(None, kind, &format!("Track {i}")).unwrap();
        for k in 0..40i64 {
            let c = Clip {
                asset: format!("sha256-of-file-{k}"),
                start: k * 96_000,
                length: 90_000,
                ..Clip::default()
            };
            clips.push(p.add_clip(t, &c).unwrap());
        }
        tracks.push(t);
    }
    for v in 0..200usize {
        for e in 0..4usize {
            let t = tracks[(v * 7 + e) % 64];
            p.set_fader_db(t, -((v + e) as f64 % 20.0)).unwrap();
            let c = &clips[(v + e) % 64 * 40 + e];
            p.set_clip_gain(c, -(e as f64)).unwrap();
        }
        p.save_version(&format!("mix {v}"), v as i64).unwrap();
    }
}

#[test]
fn only_what_is_worked_on_is_held() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("Song.backline");
    let mut b = ProjectBundle::create(&root, "Song", Some(1)).unwrap();
    long_life(b.project_mut());
    for k in 0..8 {
        b.new_alternate(&format!("Alternate {k}"), None, false, 1_000 + k)
            .unwrap();
        b.project_mut().save_version("own", 2_000 + k).unwrap();
        b.switch_alternate("song").unwrap();
    }
    b.close().unwrap();

    let (mut b, _) = ProjectBundle::open(&root, None).unwrap();
    let now = b.project().snapshot();
    // Once, for what opening a song's history needs from here on.
    let first = b.history();
    let base = held();
    drop(b.history());
    assert!(held() - base <= 50, "looking again: {} KB", held() - base);
    let marks: usize = first.iter().map(|r| r.marks.len()).sum();
    assert_eq!(marks, 208);

    // The marks of nine Alternates, none of them loaded.
    drop(first);
    let with_marks = held();
    println!("song open, marks of 9 Alternates: {with_marks} KB");

    // Scrubbing over 60 of them leaves one song, which is only what changed.
    let ids: Vec<String> = b.history()[0].marks.iter().map(|v| v.id.clone()).collect();
    let mut at = None;
    let mut alone = 0;
    let settled = held();
    for id in ids.iter().step_by(4) {
        drop(at.take());
        let mut s = b.song_at("song", id).unwrap();
        let before = held();
        s.share_with(&now);
        alone = alone.max(before - held());
        at = Some(s);
    }
    let scrubbed = held() - settled;
    println!("after scrubbing 50 Versions: {scrubbed} KB more; sharing gave back up to {alone} KB");
    assert!(scrubbed <= 400, "{scrubbed} KB held after scrubbing");
    drop(at);
    let left = held() - settled;
    println!("and {left} KB once it's closed");
    assert!(left <= 50, "{left} KB left behind");

    // One that's left rests: its song and undo, none of what made it quick.
    b.switch_alternate(&b.alternates()[1].id.clone()).unwrap();
    drop(b.project().snapshot());
    let working = held();
    b.switch_alternate("song").unwrap();
    let resting = held();
    println!("two Alternates: {working} KB; just switched, before the first look: {resting} KB");

    // What joins and bounces were made of stays on the disk, and looking a
    // song over keeps nothing.
    b.glance();
    let before = held();
    let line =
        r#"{"made":"a-0123456789abcdef","how":"join","start":0,"rate":48000,"moment":"","of":[]}"#;
    let file = root.join("Project").join("made-from.jsonl");
    std::fs::write(&file, format!("{line}\n").repeat(50_000)).unwrap();
    b.close().unwrap();
    let (b, _) = ProjectBundle::open(&root, None).unwrap();
    // Any song that's shown has this.
    drop(b.project().snapshot());
    let opened = held();
    b.glance();
    drop(b.spares().unwrap());
    let over = held() - opened;
    println!(
        "open with 50,000 joins noted: {opened} KB (was {before}); looked over: {over} KB more"
    );
    assert!(opened - before <= 500, "{opened} KB, not {before}");
    assert!(over <= 50, "{over} KB held after looking over");
}
