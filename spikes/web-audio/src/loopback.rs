//! Times a sound from the engine out of the speaker and back in through the
//! microphone: play `click`, record, `find` it.

/// 20 ms from 800 Hz up to 6 kHz: what a phone's speaker can play, and unlike
/// anything a room does by itself.
pub fn click(rate: f64) -> Vec<f32> {
    let n = (rate * 0.02) as usize;
    (0..n)
        .map(|i| {
            let x = i as f64 / n as f64;
            let turns = 0.02 * (800.0 * x + 0.5 * 5_200.0 * x * x);
            let window = (std::f64::consts::PI * x).sin().powi(2);
            ((turns * std::f64::consts::TAU).sin() * window) as f32
        })
        .collect()
}

/// The frame at which the click begins, if it's there. Not for the audio thread.
pub fn find(heard: &[f32], rate: f64) -> Option<usize> {
    let click = click(rate);
    let own = click.iter().map(|s| s * s).sum::<f32>().sqrt();
    let heard: Vec<f32> = heard
        .iter()
        .map(|s| if s.is_finite() { *s } else { 0.0 })
        .collect();
    let mut best = (0.0f32, 0usize);
    for (at, w) in heard.windows(click.len()).enumerate() {
        let (mut like, mut loud) = (0.0f32, 1e-9f32);
        for (a, b) in w.iter().zip(&click) {
            like += a * b;
            loud += a * a;
        }
        let score = like.abs() / (loud.sqrt() * own);
        if score > best.0 {
            best = (score, at);
        }
    }
    // Noise alone reaches 0.15 in a second of trying.
    (best.0 > 0.25).then_some(best.1)
}
