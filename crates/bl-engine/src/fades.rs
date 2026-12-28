//! How loud a clip is, frame by frame: its fades and its gain line.

use bl_model::FadeShape;
use bl_play::EngineClip;
use std::f64::consts::FRAC_PI_2;

/// A fade, `frames` long, along a part of its shape: 0 its silent end, 1 its
/// full one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Fade {
    frames: i64,
    shape: FadeShape,
    from: f64,
    to: f64,
}

impl Fade {
    fn new(frames: i64, shape: FadeShape, part: [f64; 2]) -> Option<Fade> {
        let [from, to] = part.map(|x| {
            if x.is_finite() {
                x.clamp(0.0, 1.0)
            } else {
                0.0
            }
        });
        (frames > 0).then_some(Fade {
            frames,
            shape,
            from,
            to,
        })
    }

    /// Put it on `env`, whose first frame is `at` frames from the fade's
    /// quiet end and each one after it `way` (1 or -1) further.
    fn put(&self, env: &mut [f32], at: i64, way: i64) {
        let per = (self.to - self.from) / self.frames as f64;
        shape(
            env,
            self.shape,
            self.from + per * at as f64,
            per * way as f64,
        );
    }
}

/// Multiply `env` by a fade's shape from `along` (0 to 1) on, `by` further
/// with every frame. `FadeShape::gain`, with the sines turned on from one
/// frame to the next instead of worked out for each.
fn shape(env: &mut [f32], shape: FadeShape, along: f64, by: f64) {
    if shape == FadeShape::Linear {
        for (i, e) in env.iter_mut().enumerate() {
            *e *= (along + by * i as f64) as f32;
        }
        return;
    }
    let (mut sin, mut cos) = (along * FRAC_PI_2).sin_cos();
    let (turn_sin, turn_cos) = (by * FRAC_PI_2).sin_cos();
    for (i, e) in env.iter_mut().enumerate() {
        let gain = match shape {
            FadeShape::Concave => 1.0 - cos,
            FadeShape::SCurve => {
                let a = along + by * i as f64;
                (1.0 - a) * (1.0 - cos) + a * sin
            }
            _ => sin,
        };
        *e *= gain as f32;
        (sin, cos) = (
            sin * turn_cos + cos * turn_sin,
            cos * turn_cos - sin * turn_sin,
        );
    }
}

/// Everything about a clip's loudness that isn't one number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Moves {
    up: Option<Fade>,
    down: Option<Fade>,
    /// It has a gain line: `EngineClip::gain_line`.
    line: bool,
}

impl Moves {
    /// None for a clip that's equally loud from start to end.
    pub fn of(c: &EngineClip) -> Option<Moves> {
        let moves = Moves {
            up: Fade::new(c.fade_in, c.fade_in_shape, c.fade_in_part),
            down: Fade::new(c.fade_out, c.fade_out_shape, c.fade_out_part),
            line: !c.gain_line.is_empty(),
        };
        (moves.up.is_some() || moves.down.is_some() || moves.line).then_some(moves)
    }

    /// Put it on `env`, gains for the frames of `c` from its frame `into` on.
    /// False if nothing moves there, and `env` is as it was.
    pub fn put(&self, c: &EngineClip, into: i64, env: &mut [f32]) -> bool {
        let frames = env.len() as i64;
        if let Some(f) = self.up.filter(|f| into < f.frames) {
            let n = (f.frames - into).min(frames) as usize;
            f.put(&mut env[..n], into, 1);
        }
        let left = c.length - into;
        let down = self.down.filter(|f| left - frames < f.frames);
        if let Some(f) = down {
            let first = (left - f.frames).max(0);
            f.put(&mut env[first as usize..], left - first, -1);
        }
        if self.line {
            line(c, c.start.saturating_add(into), env);
        }
        self.line || down.is_some() || self.up.is_some_and(|f| into < f.frames)
    }
}

/// Multiply `env` by a clip's gain line from song frame `at` on. It holds
/// still before its first entry and after its last.
fn line(c: &EngineClip, at: i64, env: &mut [f32]) {
    let gain = |k: i64| {
        let last = c.gain_line.len() as i64 - 1;
        let g = c.gain_line[k.clamp(0, last) as usize];
        // As the desktop takes it: no more than 24 dB up.
        if g.is_finite() {
            g.clamp(0.0, 16.0)
        } else {
            0.0
        }
    };
    let step = c.gain_line_step.max(1);
    let from = at.saturating_sub(c.gain_line_origin);
    let mut done = 0;
    while done < env.len() {
        let x = from.saturating_add(done as i64);
        let (k, part) = (x.div_euclid(step), x.rem_euclid(step));
        let n = usize::try_from(step - part).unwrap_or(usize::MAX);
        let n = n.min(env.len() - done);
        let (a, b) = (gain(k), gain(k.saturating_add(1)));
        for (i, e) in env[done..done + n].iter_mut().enumerate() {
            *e *= a + (b - a) * ((part + i as i64) as f32 / step as f32);
        }
        done += n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::{Fade as Model, FadeShape::*};
    use bl_play::engine_clip;

    fn clip(length: i64, up: (i64, FadeShape), down: (i64, FadeShape)) -> EngineClip {
        engine_clip(&bl_model::Clip {
            asset: "a".into(),
            start: 1_000,
            length,
            fade_in: Model::new(up.0, up.1),
            fade_out: Model::new(down.0, down.1),
            ..Default::default()
        })
    }

    /// Its gains, worked out `block` frames at a time.
    fn gains(c: &EngineClip, block: usize) -> Vec<f32> {
        let mut env = vec![1.0; c.length as usize];
        let moves = Moves::of(c);
        for (k, e) in env.chunks_mut(block).enumerate() {
            if let Some(m) = &moves {
                m.put(c, (k * block) as i64, e);
            }
        }
        env
    }

    #[test]
    fn fades_are_the_models_to_the_last_digit_that_counts() {
        for shape in [Linear, Convex, Concave, SCurve] {
            for (long, up, down) in [(3_000, 1_000, 2_000), (700, 1, 640), (50, 0, 50)] {
                let c = clip(long, (up, shape), (down, shape));
                let (up, down) = (Model::new(up, shape), Model::new(down, shape));
                for block in [1, 77, 512] {
                    for (i, g) in gains(&c, block).iter().enumerate() {
                        let (i, left) = (i as f64, long as f64 - i as f64);
                        let mut want = 1.0;
                        if i < up.length as f64 {
                            want *= up.gain(i / up.length as f64);
                        }
                        if left <= down.length as f64 && down.length > 0 {
                            want *= down.gain(left / down.length as f64);
                        }
                        let off = (f64::from(*g) - want).abs();
                        assert!(off < 1e-7, "{shape:?} at {i}: {g}, not {want}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_part_of_a_fade_goes_on_where_the_part_before_it_ended() {
        let whole = clip(1_000, (1_000, SCurve), (0, Linear));
        let mut second = clip(400, (400, SCurve), (0, Linear));
        second.fade_in_part = [0.6, 1.0];
        let (whole, second) = (gains(&whole, 512), gains(&second, 512));
        for (a, b) in whole[600..].iter().zip(&second) {
            assert!((a - b).abs() < 1e-6, "{a} {b}");
        }
    }

    #[test]
    fn a_gain_line_is_straight_between_its_entries_and_still_beyond_them() {
        let mut c = clip(400, (0, Linear), (0, Linear));
        c.gain_line = vec![1.0, 0.5, f32::NAN, 99.0];
        (c.gain_line_step, c.gain_line_origin) = (64, 1_032);
        for block in [1, 50, 400] {
            let g = gains(&c, block);
            assert_eq!((g[0], g[31], g[32]), (1.0, 1.0, 1.0));
            assert_eq!((g[64], g[96], g[160]), (0.75, 0.5, 0.0));
            assert_eq!((g[224], g[399]), (16.0, 16.0));
        }
    }

    #[test]
    fn a_clip_with_nothing_on_it_has_no_moves_and_nonsense_does_no_harm() {
        assert!(Moves::of(&clip(100, (0, Linear), (0, Convex))).is_none());
        let mut c = clip(100, (i64::MAX, Convex), (i64::MAX, SCurve));
        c.fade_in_part = [f64::NAN, f64::INFINITY];
        c.gain_line = vec![1.0];
        (c.gain_line_step, c.gain_line_origin) = (i64::MIN, i64::MIN);
        assert!(gains(&c, 512).iter().all(|g| g.is_finite()));
        let m = Moves::of(&clip(1_000, (10, Linear), (10, Linear))).unwrap();
        let mut env = [1.0; 100];
        assert!(!m.put(&clip(1_000, (10, Linear), (10, Linear)), 300, &mut env));
        assert_eq!(env, [1.0; 100]);
    }
}
