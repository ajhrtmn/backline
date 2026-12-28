//! Which modulators play, and what they move.

use crate::types::EngineModulator;
use bl_dsp::BLEND;

/// The modulators that play: known kinds that are on and move something, on
/// a plugin Backline runs, with their settings in catalogue order.
pub(crate) fn modulators(
    plugin: &bl_model::Insert,
    spec: Option<&'static bl_dsp::PluginSpec>,
) -> Vec<EngineModulator> {
    let Some(spec) = spec.filter(|s| s.host == bl_dsp::Host::Backline) else {
        return Vec::new();
    };
    plugin
        .modulators
        .iter()
        .filter(|m| m.on)
        .filter_map(|m| {
            let kind = bl_dsp::modulator_spec(&m.kind)?;
            let (targets, depths): (Vec<u32>, Vec<f32>) = m
                .targets
                .iter()
                .filter_map(|(id, depth)| {
                    // An insert's blend comes after its plugin's own.
                    let blend = id == BLEND.id && bl_dsp::spec(&plugin.kind).is_some();
                    let blend = blend.then_some((spec.params.len(), &BLEND));
                    let (i, p) = spec.param(id).or(blend)?;
                    p.can_modulate().then_some((i as u32, *depth as f32))
                })
                .unzip();
            (!targets.is_empty()).then(|| EngineModulator {
                kind: m.kind.clone(),
                values: kind
                    .params
                    .iter()
                    .map(|p| p.clamp(m.param(p.id).map_or(p.default, |v| v as f32)))
                    .collect(),
                targets,
                depths,
            })
        })
        .collect()
}
