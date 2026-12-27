//! Filling in a few lost samples from what's around them: how a click is
//! smoothed (M6 piece 16). The sound before the gap is carried on into it
//! and the sound after it carried back, each by the resonances heard there
//! (linear prediction, Burg's method, which never runs away), and one fades
//! into the other. A tone goes on through; noise fades out towards the middle
//! of a long gap. Only arithmetic: the same in always gives the same out.

/// Samples of sound on each side that are worth giving to [`mend`].
pub const AROUND: usize = 4_096;
/// The most resonances looked for: half as many tones.
const MOST: usize = 512;

/// `n` samples to go between `before` and `after`.
pub fn mend(before: &[f32], after: &[f32], n: usize) -> Vec<f32> {
    if n == 0 {
        return Vec::new();
    }
    let clean = |x: &f32| if x.is_finite() { f64::from(*x) } else { 0.0 };
    let last = &before[before.len().saturating_sub(AROUND)..];
    let next = &after[..after.len().min(AROUND)];
    let a: Vec<f64> = last.iter().map(clean).collect();
    // The other way round, so that both are carried on.
    let b: Vec<f64> = next.iter().rev().map(clean).collect();
    let all = (a.len() + b.len()).max(1) as f64;
    let mean = a.iter().chain(&b).sum::<f64>() / all;
    let loudest = a
        .iter()
        .chain(&b)
        .fold(0.0f64, |m, v| m.max((v - mean).abs()));
    let (a, b) = (carry_on(&a, mean, n), carry_on(&b, mean, n));
    let share = |i: usize| match (before.is_empty(), after.is_empty()) {
        (false, true) => 0.0,
        (true, false) => 1.0,
        _ => {
            let t = (i + 1) as f64 / (n + 1) as f64;
            (t * std::f64::consts::FRAC_PI_2).sin().powi(2)
        }
    };
    (0..n)
        .map(|i| {
            let w = share(i);
            let y = a[i] * (1.0 - w) + b[n - 1 - i] * w;
            (mean + y.clamp(-loudest, loudest)) as f32
        })
        .collect()
}

/// The next `n` samples of `x` without its mean.
fn carry_on(x: &[f64], mean: f64, n: usize) -> Vec<f64> {
    let order = (3 * n + 32).min(MOST).min(x.len() / 3);
    let mut y: Vec<f64> = x.iter().map(|v| v - mean).collect();
    if order == 0 {
        // Too little to hear anything in: the last level fades away.
        let last = y.last().copied().unwrap_or(0.0);
        return (0..n).map(|i| last * (1.0 - i as f64 / n as f64)).collect();
    }
    let k = predictor(&y, order);
    let from = y.len();
    for _ in 0..n {
        let next: f64 = k.iter().zip(y.iter().rev()).map(|(k, v)| k * v).sum();
        y.push(if next.is_finite() { next } else { 0.0 });
    }
    y.split_off(from)
}

/// What each of the last samples adds to the next, the newest first.
fn predictor(x: &[f64], order: usize) -> Vec<f64> {
    let (mut f, mut b) = (x.to_vec(), x.to_vec());
    let mut a: Vec<f64> = Vec::with_capacity(order);
    for m in 0..order {
        // `f` from m+1 on goes with `b` one sample before.
        let (fs, bs) = (&f[m + 1..], &b[m..x.len() - 1]);
        let (mut top, mut under) = (0.0, 0.0);
        for (f, b) in fs.iter().zip(bs) {
            top += f * b;
            under += f * f + b * b;
        }
        if under <= 1e-18 {
            break; // it's all said, or it's silent
        }
        let k = 2.0 * top / under;
        let old = a.clone();
        for (i, v) in a.iter_mut().enumerate() {
            *v -= k * old[m - 1 - i];
        }
        a.push(k);
        for i in (m + 1..x.len()).rev() {
            let (fi, bi) = (f[i], b[i - 1]);
            f[i] = fi - k * bi;
            b[i] = bi - k * fi;
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn tones(n: usize) -> Vec<f32> {
        let one = |i: usize, hz: f64, by: f64| {
            (i as f64 * hz * std::f64::consts::TAU / 48_000.0).sin() * by
        };
        (0..n)
            .map(|i| (one(i, 220.0, 0.3) + one(i, 443.0, 0.2) + one(i, 3_100.0, 0.1)) as f32)
            .collect()
    }

    /// The farthest from what was there.
    fn off(x: &[f32], at: usize, n: usize) -> f32 {
        let y = mend(&x[..at], &x[at + n..], n);
        assert_eq!(y.len(), n);
        let far = y.iter().zip(&x[at..]).map(|(a, b)| (a - b).abs());
        far.fold(0.0, f32::max)
    }

    #[test]
    fn a_few_tones_go_on_through_a_click() {
        let x = tones(12_000);
        for (n, most) in [(1, 1e-4), (8, 1e-4), (40, 1e-3), (200, 2e-2)] {
            let off = off(&x, 6_000, n);
            assert!(off < most, "{n} samples: {off} off");
        }
    }

    #[test]
    fn silence_an_edge_and_too_little_to_go_by_are_quiet_not_wild() {
        assert!(mend(&[], &[], 0).is_empty());
        assert_eq!(mend(&[], &[], 3), [0.0; 3]);
        assert_eq!(mend(&[0.0; 500], &[0.0; 500], 5), [0.0; 5]);
        assert!(mend(&[0.5], &[0.5], 4)
            .iter()
            .all(|v| (v - 0.5).abs() < 1e-6));
        // At a recording's end there's only what was before.
        let x = tones(6_000);
        let y = mend(&x[..5_900], &[], 20);
        assert!(y.iter().zip(&x[5_900..]).all(|(a, b)| (a - b).abs() < 1e-2));
    }

    proptest! {
        #[test]
        fn anything_at_all_comes_out_finite_and_no_louder_than_whats_around(
            a in prop::collection::vec(any::<f32>(), 0..300),
            b in prop::collection::vec(-1.0f32..1.0, 0..300),
            n in 0usize..400,
        ) {
            let y = mend(&a, &b, n);
            prop_assert_eq!(y.len(), n);
            let far = |x: &[f32]| x.iter().filter(|v| v.is_finite()).fold(0.0f64, |m, v| m.max(f64::from(v.abs())));
            let most = far(&a).max(far(&b)) * 3.0 + 1e-6;
            for v in y {
                prop_assert!(v.is_finite() && f64::from(v.abs()) <= most.max(f64::from(f32::MIN_POSITIVE)), "{v} of {most}");
            }
        }
    }
}
