//! Performance budgets for Backline's own plugins, in release builds
//! (debug numbers mean nothing). Budget: one second of 48 kHz stereo
//! through any built-in in well under 1% of a core (10 ms), the
//! multiband included.

use std::time::Instant;

#[test]
fn every_built_in_runs_a_second_of_stereo_in_under_ten_ms() {
    if cfg!(debug_assertions) {
        return;
    }
    for s in bl_dsp::CATALOG
        .iter()
        .filter(|s| s.host == bl_dsp::Host::Backline)
    {
        let mut p = bl_dsp::make(s.kind, 48_000.0).unwrap();
        let mut l = vec![0.0f32; 512];
        let mut r = vec![0.0f32; 512];
        let mut phase = 0.0f32;
        let start = Instant::now();
        for _ in 0..(48_000 / 512) {
            for (a, b) in l.iter_mut().zip(r.iter_mut()) {
                *a = 0.5 * phase.sin();
                *b = *a;
                phase += 0.13;
            }
            p.process(&mut [&mut l, &mut r]);
        }
        let ms = start.elapsed().as_secs_f64() * 1e3;
        println!("{}: {ms:.2} ms per second of stereo", s.kind);
        assert!(ms < 10.0, "{} took {ms:.2} ms", s.kind);
    }
}
