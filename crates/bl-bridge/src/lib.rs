//! The `cxx` bridge between Backline's Rust core and the C++ app.
//! Rust owns logic; C++ owns engine integration and GUI.
//! Functions named `rt_*` are the only ones the audio thread may call.

use std::path::Path;

#[cxx::bridge(namespace = "bl")]
mod ffi {
    /// One track or stack, depth-first. `parent` is the index of the parent
    /// in the same list, or -1 at the top level.
    #[derive(Debug, Clone)]
    struct BridgeNode {
        id: String,
        kind: String,
        name: String,
        depth: u32,
        parent: i32,
        fader_db: f64,
        pan: f64,
        mute: bool,
        solo: bool,
    }

    /// A clip; `node` is the index of its track in `nodes()`.
    #[derive(Debug, Clone)]
    struct BridgeClip {
        node: u32,
        asset: String,
        start: i64,
        length: i64,
        offset: i64,
        gain_db: f64,
    }

    #[derive(Debug, Clone, Copy)]
    struct MetricsSnapshot {
        xruns: u64,
        dropped_events: u64,
        audio_load: f32,
        audio_load_peak: f32,
        ui_frame_ms: f32,
    }

    extern "Rust" {
        type Project;

        fn project_new() -> Result<Box<Project>>;
        fn project_demo() -> Result<Box<Project>>;
        fn project_load(bytes: &[u8]) -> Result<Box<Project>>;
        fn save(self: &Project) -> Result<Vec<u8>>;
        fn title(self: &Project) -> String;
        fn sample_rate(self: &Project) -> u32;
        fn tempo_bpm(self: &Project) -> f64;
        fn nodes(self: &Project) -> Vec<BridgeNode>;
        fn clips(self: &Project) -> Vec<BridgeClip>;
        fn snapshot_json(self: &Project) -> String;
        fn set_fader_db(self: &mut Project, node_id: &str, db: f64) -> Result<()>;
        fn undo(self: &mut Project) -> Result<bool>;
        fn redo(self: &mut Project) -> Result<bool>;
        fn save_version(self: &mut Project, name: &str, now_ms: i64) -> Result<String>;
        fn version_names(self: &Project) -> Vec<String>;

        fn core_version() -> String;

        // Logging and metrics (any thread except audio).
        fn init_logging(dir: &str) -> Result<()>;
        fn log_info(msg: &str);
        fn log_warn(msg: &str);
        fn log_error(msg: &str);
        fn ui_frame_ms(ms: f32);
        fn metrics_snapshot() -> MetricsSnapshot;
        fn metrics_reset_peak();
        fn recent_events(max: u32) -> Vec<String>;
        fn track_times_ns(count: u32) -> Vec<u32>;
        fn metrics_warm_up();

        // Audio thread only: never allocate, lock or block.
        fn rt_xrun(at_sample: u64);
        fn rt_audio_load(load: f32);
        fn rt_track_time(track: u32, nanos: u32);
        fn rt_plugin_latency_changed(track: u32, samples: u32);
    }
}

use ffi::{BridgeClip, BridgeNode, MetricsSnapshot};

pub struct Project(bl_model::Project);

fn project_new() -> Result<Box<Project>, bl_model::ModelError> {
    Ok(Box::new(Project(bl_model::Project::new(None)?)))
}

fn project_demo() -> Result<Box<Project>, bl_model::ModelError> {
    Ok(Box::new(Project(bl_model::demo_project(None)?)))
}

fn project_load(bytes: &[u8]) -> Result<Box<Project>, bl_model::ModelError> {
    Ok(Box::new(Project(bl_model::Project::load(bytes, None)?)))
}

fn kind_str(k: bl_model::NodeKind) -> &'static str {
    use bl_model::NodeKind::*;
    match k {
        SummingStack => "summing_stack",
        FolderStack => "folder_stack",
        AudioTrack => "audio_track",
        InstrumentTrack => "instrument_track",
        AuxTrack => "aux_track",
        VcaTrack => "vca_track",
    }
}

impl Project {
    fn save(&self) -> Result<Vec<u8>, bl_model::ModelError> {
        self.0.save()
    }
    fn title(&self) -> String {
        self.0.snapshot().title
    }
    fn sample_rate(&self) -> u32 {
        self.0.snapshot().sample_rate
    }
    fn tempo_bpm(&self) -> f64 {
        self.0.snapshot().tempo_bpm
    }

    fn flatten(&self) -> (Vec<BridgeNode>, Vec<BridgeClip>) {
        fn go(
            n: &bl_model::NodeSnapshot,
            depth: u32,
            parent: i32,
            nodes: &mut Vec<BridgeNode>,
            clips: &mut Vec<BridgeClip>,
        ) {
            let me = nodes.len() as u32;
            nodes.push(BridgeNode {
                id: n.id.to_string(),
                kind: kind_str(n.kind).into(),
                name: n.name.clone(),
                depth,
                parent,
                fader_db: n.fader_db,
                pan: n.pan,
                mute: n.mute,
                solo: n.solo,
            });
            for c in &n.clips {
                clips.push(BridgeClip {
                    node: me,
                    asset: c.asset.clone(),
                    start: c.start,
                    length: c.length,
                    offset: c.offset,
                    gain_db: c.gain_db,
                });
            }
            for ch in &n.children {
                go(ch, depth + 1, me as i32, nodes, clips);
            }
        }
        let s = self.0.snapshot();
        let (mut nodes, mut clips) = (Vec::new(), Vec::new());
        for r in &s.roots {
            go(r, 0, -1, &mut nodes, &mut clips);
        }
        (nodes, clips)
    }

    fn nodes(&self) -> Vec<BridgeNode> {
        self.flatten().0
    }
    fn clips(&self) -> Vec<BridgeClip> {
        self.flatten().1
    }
    fn snapshot_json(&self) -> String {
        serde_json_string(&self.0.snapshot())
    }

    fn find(&self, node_id: &str) -> Result<bl_model::NodeId, bl_model::ModelError> {
        self.0
            .snapshot()
            .walk()
            .into_iter()
            .map(|(_, n)| n.id)
            .find(|id| id.to_string() == node_id)
            .ok_or(bl_model::ModelError::NoSuchVersion(format!(
                "node {node_id}"
            )))
    }

    fn set_fader_db(&mut self, node_id: &str, db: f64) -> Result<(), bl_model::ModelError> {
        let id = self.find(node_id)?;
        self.0.set_fader_db(id, db)
    }
    fn undo(&mut self) -> Result<bool, bl_model::ModelError> {
        self.0.undo()
    }
    fn redo(&mut self) -> Result<bool, bl_model::ModelError> {
        self.0.redo()
    }
    fn save_version(&mut self, name: &str, now_ms: i64) -> Result<String, bl_model::ModelError> {
        Ok(self.0.save_version(name, now_ms)?.id)
    }
    fn version_names(&self) -> Vec<String> {
        self.0.versions().into_iter().map(|v| v.name).collect()
    }
}

fn serde_json_string<T: std::fmt::Debug>(v: &T) -> String {
    // The snapshot is plain data; Debug is enough for golden tests and the
    // inspector without pulling serde_json into the bridge's public surface.
    format!("{v:#?}")
}

fn core_version() -> String {
    format!("backline-core {}", env!("CARGO_PKG_VERSION"))
}

fn init_logging(dir: &str) -> std::io::Result<()> {
    bl_metrics::init_logging(Path::new(dir))
}

fn log_info(msg: &str) {
    tracing::info!(target: "app", "{msg}");
    bl_metrics::remember(format!("info: {msg}"));
}
fn log_warn(msg: &str) {
    tracing::warn!(target: "app", "{msg}");
    bl_metrics::remember(format!("warn: {msg}"));
}
fn log_error(msg: &str) {
    tracing::error!(target: "app", "{msg}");
    bl_metrics::remember(format!("error: {msg}"));
}

fn ui_frame_ms(ms: f32) {
    bl_metrics::ui_frame_ms(ms)
}

fn metrics_snapshot() -> MetricsSnapshot {
    let s = bl_metrics::snapshot();
    MetricsSnapshot {
        xruns: s.xruns,
        dropped_events: s.dropped_events,
        audio_load: s.audio_load,
        audio_load_peak: s.audio_load_peak,
        ui_frame_ms: s.ui_frame_ms,
    }
}
fn metrics_reset_peak() {
    bl_metrics::reset_peak()
}
fn recent_events(max: u32) -> Vec<String> {
    bl_metrics::recent(max as usize)
}
fn track_times_ns(count: u32) -> Vec<u32> {
    bl_metrics::track_times_ns(count as usize)
}
fn metrics_warm_up() {
    bl_metrics::warm_up()
}

fn rt_xrun(at_sample: u64) {
    bl_metrics::rt_xrun(at_sample)
}
fn rt_audio_load(load: f32) {
    bl_metrics::rt_audio_load(load)
}
fn rt_track_time(track: u32, nanos: u32) {
    bl_metrics::rt_track_time(track as usize, nanos)
}
fn rt_plugin_latency_changed(track: u32, samples: u32) {
    bl_metrics::rt_event(bl_metrics::RtEvent::PluginLatencyChanged { track, samples })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_flattens_depth_first_with_parents() {
        let p = project_demo().unwrap();
        let n = p.nodes();
        let rows: Vec<_> = n
            .iter()
            .map(|x| (x.depth, x.parent, x.name.as_str()))
            .collect();
        assert_eq!(rows[0], (0, -1, "Drums"));
        assert_eq!(rows[3], (1, 0, "Cymbals"));
        assert_eq!(rows[4], (2, 3, "Hi-Hat"));
        assert_eq!(rows[6], (0, -1, "Guitars"));
        let c = p.clips();
        assert_eq!(c.len(), 2);
        assert_eq!(n[c[0].node as usize].name, "Kick In");
    }

    #[test]
    fn round_trip_through_bytes() {
        let mut p = project_demo().unwrap();
        let id = p.nodes()[1].id.clone();
        p.set_fader_db(&id, -4.5).unwrap();
        p.save_version("mix 1", 10).unwrap();
        let q = project_load(&p.save().unwrap()).unwrap();
        assert_eq!(q.nodes()[1].fader_db, -4.5);
        assert_eq!(q.version_names(), vec!["mix 1".to_string()]);
    }
}
