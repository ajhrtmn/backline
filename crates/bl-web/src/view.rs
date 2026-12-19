//! What the page draws: the song flattened into rows, with ids as strings
//! (a CRDT peer id is 64 bits; JavaScript numbers hold 53).

use bl_model::Project;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct SongView {
    pub title: String,
    pub tempo_bpm: f64,
    pub sample_rate: u32,
    pub nodes: Vec<NodeView>,
    pub versions: Vec<VersionView>,
    pub stream_safe: bool,
}

#[derive(Debug, Serialize)]
pub struct NodeView {
    pub id: String,
    pub kind: &'static str,
    pub name: String,
    pub path: String,
    pub depth: usize,
    pub fader_db: f64,
    pub pan: f64,
    pub mute: bool,
    pub solo: bool,
    /// (start, length) in project samples.
    pub clips: Vec<(i64, i64)>,
}

#[derive(Debug, Serialize)]
pub struct VersionView {
    pub id: String,
    pub name: String,
    pub created_ms: i64,
}

impl SongView {
    pub fn of(p: &Project) -> Self {
        let snap = p.snapshot();
        let mut nodes = Vec::new();
        let mut stack: Vec<String> = Vec::new();
        for (depth, n) in snap.walk() {
            stack.truncate(depth);
            stack.push(n.name.clone());
            nodes.push(NodeView {
                id: n.id.to_string(),
                kind: n.kind.as_str(),
                name: bl_privacy::redact(&n.name),
                path: bl_privacy::redact(&stack.join("/")),
                depth,
                fader_db: n.fader_db,
                pan: n.pan,
                mute: n.mute,
                solo: n.solo,
                clips: n.clips.iter().map(|c| (c.start, c.length)).collect(),
            });
        }
        SongView {
            title: bl_privacy::redact(&snap.title),
            tempo_bpm: snap.tempo_bpm,
            sample_rate: snap.sample_rate,
            nodes,
            versions: p
                .versions()
                .into_iter()
                .map(|v| VersionView {
                    id: v.id,
                    name: bl_privacy::redact(&v.name),
                    created_ms: v.created_ms,
                })
                .collect(),
            stream_safe: bl_privacy::stream_safe(),
        }
    }
}
