//! How much this computer can play live, and how much a song asks (plan
//! §2q). A budget in units, one unit being one of Backline's own plugins
//! on a stereo track at the current block size; a song's cost in the same
//! units. Past the budget the window says so, calmly; it never refuses.

use bl_web::{NodeView, SongView};

/// Of each block's time, how much the budget lets the song use: the rest
/// is headroom for the driver, the GUI and a busy moment.
const HEADROOM: f64 = 0.6;

/// The budget, in units, for `frames`-sample blocks at `rate` on a machine
/// with `cores` cores where one strip (three plugins) takes `strip_secs`
/// per block. Clamped to something sane whatever the inputs.
pub fn budget_units(strip_secs: f64, frames: usize, rate: f64, cores: usize) -> f32 {
    let unit = (strip_secs / 3.0).max(1e-9);
    let block = frames.clamp(16, 8192) as f64
        / if rate.is_finite() {
            rate.clamp(8_000.0, 768_000.0)
        } else {
            48_000.0
        };
    // One core is left for the system and the window; the rest don't add
    // up perfectly in the engine's graph.
    let usable = cores.clamp(1, 64).saturating_sub(1).max(1) as f64;
    let spread = 1.0 + 0.7 * (usable - 1.0);
    ((block * HEADROOM / unit) * spread).clamp(16.0, 1.0e6) as f32
}

/// The page has no engine, so nothing plays live there, and no clock std can
/// read (asking for one stops the page): an ordinary computer's budget.
#[cfg(target_arch = "wasm32")]
pub fn measure(frames: usize, rate: f64) -> f32 {
    budget_units(20e-6, frames, rate, 4)
}

/// Measure this machine now (a few milliseconds).
#[cfg(not(target_arch = "wasm32"))]
pub fn measure(frames: usize, rate: f64) -> f32 {
    let strip =
        bl_dsp::bench::strip_block_seconds(frames, rate, std::time::Duration::from_millis(8));
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    budget_units(strip, frames, rate, cores)
}

/// What one track or stack costs: itself, then each plugin on it by what
/// it is (an installed plugin counts most), nothing for one that's off or
/// bypassed, and only itself once frozen.
pub fn node_cost(n: &NodeView) -> f32 {
    if !n.on {
        return 0.0;
    }
    let base = 1.0;
    if n.frozen == 1 {
        return base;
    }
    let plugin = |kind: &str, bypass: bool| -> f32 {
        if bypass {
            0.0
        } else if bl_dsp::hosted_id(kind).is_some() {
            4.0
        } else if matches!(
            bl_dsp::spec(kind).map(|s| s.host),
            Some(bl_dsp::Host::Engine(_))
        ) {
            1.5
        } else {
            1.0
        }
    };
    let inserts: f32 = n.inserts.iter().map(|i| plugin(&i.kind, i.bypass)).sum();
    let instrument = n
        .instrument
        .as_ref()
        .map_or(0.0, |i| 2.0 + plugin(&i.kind, i.bypass));
    let fx = 0.2 * n.midi_fx.len() as f32;
    base + inserts + instrument + fx
}

/// A whole song's cost, the master included.
pub fn song_cost(v: &SongView, master_inserts: usize) -> f32 {
    v.nodes.iter().map(node_cost).sum::<f32>() + 1.0 + master_inserts as f32
}

/// What the window says about it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Advice {
    Fine,
    /// Near or past what this computer plays live.
    Near,
}

/// `live`: the engine's measured load (0..1) while playing, when known. A
/// song that plays comfortably isn't warned about whatever the estimate
/// says; one that strains is, whatever the estimate says.
pub fn advice(cost: f32, budget: f32, live: Option<f32>) -> Advice {
    match live.filter(|l| l.is_finite()) {
        Some(l) if l >= 0.85 => Advice::Near,
        Some(l) if l < 0.5 => Advice::Fine,
        _ if cost.is_finite() && budget.is_finite() && cost > budget * 0.9 => Advice::Near,
        _ => Advice::Fine,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budgets_grow_with_blocks_and_cores_and_stay_sane() {
        let b = |s, f, r, c| budget_units(s, f, r, c);
        assert!(b(1e-5, 512, 48_000.0, 4) > b(1e-5, 128, 48_000.0, 4));
        assert!(b(1e-5, 256, 48_000.0, 8) > b(1e-5, 256, 48_000.0, 2));
        assert!(b(1e-5, 256, 48_000.0, 4) > b(1e-4, 256, 48_000.0, 4));
        for v in [
            b(0.0, 0, f64::NAN, 0),
            b(f64::INFINITY, usize::MAX, -1.0, usize::MAX),
            b(-1.0, 1, 1e30, 1),
        ] {
            assert!(v.is_finite() && (16.0..=1.0e6).contains(&v), "{v}");
        }
        let m = measure(256, 48_000.0);
        assert!(m >= 16.0);
    }

    #[test]
    fn songs_cost_by_what_they_hold_and_advice_follows_the_live_load() {
        let mut song = bl_web::Session::demo().unwrap();
        let name = song.view().nodes[0].name.clone();
        song.run(&format!("insert.add \"{name}\" compressor"), 0)
            .unwrap();
        let v = song.view();
        let c = song_cost(&v, 1);
        assert!(c > v.nodes.len() as f32);
        assert_eq!(advice(c, c * 2.0, None), Advice::Fine);
        assert_eq!(advice(c, c * 0.5, None), Advice::Near);
        assert_eq!(
            advice(c, c * 0.5, Some(0.3)),
            Advice::Fine,
            "it plays fine: no warning"
        );
        assert_eq!(
            advice(c, c * 4.0, Some(0.95)),
            Advice::Near,
            "it strains: say so"
        );
        assert_eq!(
            advice(f32::NAN, f32::INFINITY, Some(f32::NAN)),
            Advice::Fine
        );
        // Off and frozen tracks cost little.
        let mut n = v
            .nodes
            .iter()
            .find(|n| !n.inserts.is_empty())
            .unwrap()
            .clone();
        let full = node_cost(&n);
        n.frozen = 1;
        assert!(node_cost(&n) < full);
        n.on = false;
        assert_eq!(node_cost(&n), 0.0);
    }
}
