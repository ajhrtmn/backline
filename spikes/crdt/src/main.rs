//! M0 spike: Loro vs Automerge for Backline's project model.
//! Run with `cargo run --release` in this folder. Results go into ADR-0002.

use std::time::Instant;

const SCOPES: usize = 8;
const TRACKS_PER_SCOPE: usize = 8; // 64 tracks
const CLIPS_PER_TRACK: usize = 50; // 3200 clips
const FADER_EDITS: usize = 10_000;

fn main() {
    println!("scenario: {SCOPES} scopes x {TRACKS_PER_SCOPE} tracks x {CLIPS_PER_TRACK} clips, {FADER_EDITS} fader edits\n");
    loro_run();
    println!();
    automerge_run();
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

// ---------------------------------------------------------------- Loro
fn loro_run() {
    use loro::{ExportMode, LoroDoc, LoroValue, TreeParentId};
    println!("== Loro {}", "1.21");
    let doc = LoroDoc::new();
    doc.set_peer_id(1).unwrap();
    let tree = doc.get_tree("scopes");
    tree.enable_fractional_index(0);

    let t = Instant::now();
    let mut tracks = Vec::new();
    for s in 0..SCOPES {
        let scope = tree.create(TreeParentId::Root).unwrap();
        let m = tree.get_meta(scope).unwrap();
        m.insert("kind", "summing").unwrap();
        m.insert("name", format!("Stack {s}")).unwrap();
        for t_i in 0..TRACKS_PER_SCOPE {
            let tr = tree.create(TreeParentId::Node(scope)).unwrap();
            let tm = tree.get_meta(tr).unwrap();
            tm.insert("kind", "audio").unwrap();
            tm.insert("name", format!("Track {s}.{t_i}")).unwrap();
            tm.insert("fader_db", 0.0).unwrap();
            let clips = tm.insert_container("clips", loro::LoroList::new()).unwrap();
            for c in 0..CLIPS_PER_TRACK {
                let cm = clips.insert_container(c, loro::LoroMap::new()).unwrap();
                cm.insert("asset", format!("blake3:{s:02}{t_i:02}{c:04}")).unwrap();
                cm.insert("start", (c * 48_000) as i64).unwrap();
                cm.insert("len", 44_100i64).unwrap();
                cm.insert("gain_db", 0.0).unwrap();
            }
            tracks.push(tr);
        }
        doc.commit();
    }
    println!("build tree:            {:8.1} ms", ms(t));

    let t = Instant::now();
    let tm = tree.get_meta(tracks[0]).unwrap();
    for i in 0..FADER_EDITS {
        tm.insert("fader_db", -(i as f64 % 60.0) / 2.0).unwrap();
        if i % 10 == 0 {
            doc.commit();
        }
    }
    doc.commit();
    println!("{FADER_EDITS} fader edits:     {:8.1} ms", ms(t));

    let v1 = doc.oplog_frontiers();
    let snap = doc.export(ExportMode::Snapshot).unwrap();
    println!("snapshot size:         {:8.1} KiB", snap.len() as f64 / 1024.0);
    let shallow = doc.export(ExportMode::shallow_snapshot(&v1)).unwrap();
    println!("shallow (no history):  {:8.1} KiB", shallow.len() as f64 / 1024.0);

    let t = Instant::now();
    let loaded = LoroDoc::from_snapshot(&snap).unwrap();
    println!("load snapshot:         {:8.1} ms", ms(t));
    drop(loaded);

    // Versions: fork an alternate at v1, edit both, check out old version.
    let t = Instant::now();
    let alt = doc.fork_at(&v1).unwrap();
    println!("fork alternate at v1:  {:8.1} ms", ms(t));
    alt.set_peer_id(2).unwrap();

    // Concurrent move cycle test: A moves scope0 under scope1, B moves scope1 under scope0.
    let roots: Vec<_> = tree.roots();
    let (a0, a1) = (roots[0], roots[1]);
    tree.mov(a0, a1).unwrap();
    doc.commit();
    let alt_tree = alt.get_tree("scopes");
    alt_tree.mov(a1, a0).unwrap();
    alt.commit();
    let t = Instant::now();
    doc.import(&alt.export(ExportMode::all_updates()).unwrap()).unwrap();
    println!("merge alternate:       {:8.1} ms", ms(t));
    let p0 = tree.parent(a0);
    let p1 = tree.parent(a1);
    let cycle = matches!((&p0, &p1), (Some(TreeParentId::Node(x)), Some(TreeParentId::Node(y))) if *x == a1 && *y == a0);
    println!("concurrent move cycle: {}", if cycle { "CYCLE (bad)" } else { "resolved, no cycle" });

    let t = Instant::now();
    doc.checkout(&v1).unwrap();
    let back = tree.get_meta(tracks[0]).unwrap().get("fader_db");
    doc.checkout_to_latest();
    println!("checkout v1 + back:    {:8.1} ms (fader at v1 = {:?})", ms(t), back.map(|v| v.into_value().unwrap_or(LoroValue::Null)));
}

// ---------------------------------------------------------------- Automerge
fn automerge_run() {
    use automerge::{transaction::Transactable, AutoCommit, ObjType, ReadDoc, ScalarValue, Value, ROOT};
    println!("== Automerge 0.13");
    let mut doc = AutoCommit::new();
    // No movable tree: nodes map + parent pointer (last writer wins).
    let nodes = doc.put_object(ROOT, "nodes", ObjType::Map).unwrap();

    let t = Instant::now();
    let mut tracks = Vec::new();
    for s in 0..SCOPES {
        let sid = format!("s{s}");
        let scope = doc.put_object(&nodes, &sid, ObjType::Map).unwrap();
        doc.put(&scope, "parent", "").unwrap();
        doc.put(&scope, "kind", "summing").unwrap();
        doc.put(&scope, "name", format!("Stack {s}")).unwrap();
        for t_i in 0..TRACKS_PER_SCOPE {
            let tid = format!("t{s}.{t_i}");
            let tr = doc.put_object(&nodes, &tid, ObjType::Map).unwrap();
            doc.put(&tr, "parent", sid.as_str()).unwrap();
            doc.put(&tr, "kind", "audio").unwrap();
            doc.put(&tr, "name", format!("Track {s}.{t_i}")).unwrap();
            doc.put(&tr, "fader_db", 0.0).unwrap();
            let clips = doc.put_object(&tr, "clips", ObjType::List).unwrap();
            for c in 0..CLIPS_PER_TRACK {
                let cm = doc.insert_object(&clips, c, ObjType::Map).unwrap();
                doc.put(&cm, "asset", format!("blake3:{s:02}{t_i:02}{c:04}")).unwrap();
                doc.put(&cm, "start", (c * 48_000) as i64).unwrap();
                doc.put(&cm, "len", 44_100i64).unwrap();
                doc.put(&cm, "gain_db", 0.0).unwrap();
            }
            tracks.push(tr);
        }
        doc.commit();
    }
    println!("build tree:            {:8.1} ms", ms(t));

    let t = Instant::now();
    for i in 0..FADER_EDITS {
        doc.put(&tracks[0], "fader_db", -(i as f64 % 60.0) / 2.0).unwrap();
        if i % 10 == 0 {
            doc.commit();
        }
    }
    doc.commit();
    println!("{FADER_EDITS} fader edits:     {:8.1} ms", ms(t));

    let v1 = doc.get_heads();
    let bytes = doc.save();
    println!("save size:             {:8.1} KiB", bytes.len() as f64 / 1024.0);

    let t = Instant::now();
    let _loaded = AutoCommit::load(&bytes).unwrap();
    println!("load:                  {:8.1} ms", ms(t));

    let t = Instant::now();
    let mut alt = doc.fork_at(&v1).unwrap();
    println!("fork alternate at v1:  {:8.1} ms", ms(t));

    let s0 = doc.get(&nodes, "s0").unwrap().unwrap().1;
    doc.put(&s0, "parent", "s1").unwrap();
    doc.commit();
    let alt_nodes = alt.get(ROOT, "nodes").unwrap().unwrap().1;
    let s1 = alt.get(&alt_nodes, "s1").unwrap().unwrap().1;
    alt.put(&s1, "parent", "s0").unwrap();
    alt.commit();
    let t = Instant::now();
    doc.merge(&mut alt).unwrap();
    println!("merge alternate:       {:8.1} ms", ms(t));
    let parent = |d: &AutoCommit, o: &automerge::ObjId| match d.get(o, "parent").unwrap() {
        Some((Value::Scalar(s), _)) => match s.as_ref() {
            ScalarValue::Str(x) => x.to_string(),
            _ => String::new(),
        },
        _ => String::new(),
    };
    let cycle = parent(&doc, &s0) == "s1" && parent(&doc, &s1) == "s0";
    println!("concurrent move cycle: {}", if cycle { "CYCLE (app must repair)" } else { "no cycle" });

    let t = Instant::now();
    let back = doc.get_at(&tracks[0], "fader_db", &v1).unwrap().map(|(v, _)| v.to_string());
    println!("read at v1:            {:8.1} ms (fader at v1 = {:?})", ms(t), back);
}
