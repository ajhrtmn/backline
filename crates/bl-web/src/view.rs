//! What the page draws: the song flattened into rows, with ids as strings
//! (a CRDT peer id is 64 bits; JavaScript numbers hold 53).

use bl_model::Project;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct SongView {
    pub title: String,
    pub tempo_bpm: f64,
    pub sample_rate: u32,
    /// "4/4"
    pub meter: String,
    /// "" when no key is set
    pub key: String,
    /// off | recording | always
    pub click: &'static str,
    pub click_level_db: f64,
    pub count_in_bars: u8,
    pub master_mono: bool,
    pub nodes: Vec<NodeView>,
    pub versions: Vec<VersionView>,
    pub stream_safe: bool,
}

#[derive(Debug, Clone, Serialize)]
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
    pub mono: bool,
    pub armed: bool,
    pub clips: Vec<ClipView>,
}

/// One clip, positions in project samples.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClipView {
    pub id: String,
    pub start: i64,
    pub length: i64,
    pub offset: i64,
    pub gain_db: f64,
    pub fade_in: i64,
    pub fade_in_shape: &'static str,
    pub fade_out: i64,
    pub fade_out_shape: &'static str,
    /// (samples from the clip's start, dB)
    pub gain_points: Vec<(i64, f64)>,
}

impl ClipView {
    fn of(c: &bl_model::Clip) -> Self {
        let (fi, fo) = c.fade_lengths();
        ClipView {
            id: c.id.0.clone(),
            start: c.start,
            length: c.length,
            offset: c.offset,
            gain_db: c.gain_db,
            fade_in: fi,
            fade_in_shape: c.fade_in.shape.as_str(),
            fade_out: fo,
            fade_out_shape: c.fade_out.shape.as_str(),
            gain_points: c.gain_points.iter().map(|p| (p.at, p.db)).collect(),
        }
    }

    pub fn end(&self) -> i64 {
        self.start.saturating_add(self.length)
    }
}

#[derive(Debug, Clone, Serialize)]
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
                mono: n.mono,
                armed: n.armed,
                clips: n.clips.iter().map(ClipView::of).collect(),
            });
        }
        SongView {
            title: bl_privacy::redact(&snap.title),
            tempo_bpm: snap.tempo_bpm,
            sample_rate: snap.sample_rate,
            meter: snap.settings.meter.to_string(),
            key: snap.settings.key.map(|k| k.to_string()).unwrap_or_default(),
            click: snap.settings.click.as_str(),
            click_level_db: snap.settings.click_level_db,
            count_in_bars: snap.settings.count_in_bars,
            master_mono: snap.settings.master_mono,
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
