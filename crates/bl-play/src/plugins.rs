//! A plugin of the song as it plays: who runs it, and its settings in
//! catalogue order.

use crate::modulation::modulators;
use crate::types::{EnginePlugin, RunBy};

/// A built-in plugin's spec: an effect's or an instrument's.
pub fn spec_of(kind: &str) -> Option<&'static bl_dsp::PluginSpec> {
    bl_dsp::spec(kind)
        .or_else(|| bl_dsp::instrument_spec(kind))
        .or_else(|| bl_dsp::midi_fx_spec(kind))
}

/// How many settings a built-in plugin has.
pub fn catalogue_settings(kind: &str) -> usize {
    spec_of(kind).map_or(0, |s| s.params.len())
}

pub fn run_by(kind: &str) -> RunBy {
    if bl_dsp::hosted_id(kind).is_some() {
        return RunBy::Installed;
    }
    match spec_of(kind).map(|s| s.host) {
        Some(bl_dsp::Host::Backline) => RunBy::Backline,
        Some(bl_dsp::Host::Engine(_)) => RunBy::Engine,
        Some(bl_dsp::Host::External(_)) => RunBy::Installed,
        None => RunBy::Nobody,
    }
}

/// An insert as it plays. One that's installed keeps its settings itself.
pub(crate) fn engine_plugin(i: &bl_model::Insert) -> EnginePlugin {
    let spec = match bl_dsp::hosted_id(&i.kind) {
        Some(_) => None,
        None => spec_of(&i.kind),
    };
    let value = |p: &bl_dsp::ParamSpec| p.clamp(i.param(p.id).map_or(p.default, |v| v as f32));
    EnginePlugin {
        kind: i.kind.clone(),
        bypass: i.bypass,
        values: spec.map_or_else(Vec::new, |s| s.params.iter().map(value).collect()),
        run_by: run_by(&i.kind),
        gain_match: i.gain_match,
        delta: i.delta,
        mix: i.mix as f32,
        state: i.state.clone().unwrap_or_default(),
        sidechain: i.sidechain,
        uid: i.uid.clone(),
        modulators: modulators(i, spec),
    }
}
