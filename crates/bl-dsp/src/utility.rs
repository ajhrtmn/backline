//! The utility shelf in one plugin: gain, polarity per side, width,
//! channel swap, mid/side encode or decode, and a DC filter.

use crate::{clamp_rate, clamped, coef, db_to_gain, faded, Processor};

pub struct Utility {
    rate: f32,
    target: f32,
    gain: f32,
    glide: f32,
    flip: [bool; 2],
    width: f32,
    swap: bool,
    /// 0 off, 1 encode (L/R → M/S), 2 decode (M/S → L/R).
    ms: u8,
    dc: bool,
    dc_state: [(f32, f32); 2],
}

impl Utility {
    pub fn new(rate: f64) -> Self {
        let rate = clamp_rate(rate);
        Utility {
            rate,
            target: 1.0,
            gain: 1.0,
            glide: coef(20.0, rate),
            flip: [false; 2],
            width: 1.0,
            swap: false,
            ms: 0,
            dc: false,
            dc_state: [(0.0, 0.0); 2],
        }
    }
}

impl Processor for Utility {
    fn set(&mut self, index: usize, value: f32) {
        const PARAMS: &[crate::ParamSpec] = crate::params_of(crate::CATALOG, "utility");
        let v = clamped(PARAMS, index, value);
        match index {
            0 => self.target = db_to_gain(v),
            1 => self.flip[0] = v >= 0.5,
            2 => self.flip[1] = v >= 0.5,
            3 => self.width = v / 100.0,
            4 => self.swap = v >= 0.5,
            5 => self.ms = v as u8,
            6 => self.dc = v >= 0.5,
            _ => {}
        }
    }

    fn process(&mut self, channels: &mut [&mut [f32]]) {
        let n = channels.iter().map(|c| c.len()).min().unwrap_or(0);
        // DC filter: one-pole high-pass at 5 Hz.
        let r = 1.0 - std::f32::consts::TAU * 5.0 / self.rate;
        let pol = [
            if self.flip[0] { -1.0 } else { 1.0 },
            if self.flip[1] { -1.0 } else { 1.0 },
        ];
        match channels {
            [l, r_ch, ..] => {
                for i in 0..n {
                    self.gain = self.target + (self.gain - self.target) * self.glide;
                    let (mut a, mut b) = (clean(l[i]), clean(r_ch[i]));
                    if self.dc {
                        a = dc(&mut self.dc_state[0], a, r);
                        b = dc(&mut self.dc_state[1], b, r);
                    }
                    a *= pol[0];
                    b *= pol[1];
                    if self.swap {
                        std::mem::swap(&mut a, &mut b);
                    }
                    // Width on mid/side: 0 is mono, 1 unchanged, 2 twice the side.
                    let (m, s) = ((a + b) * 0.5, (a - b) * 0.5 * self.width);
                    (a, b) = (m + s, m - s);
                    match self.ms {
                        1 => (a, b) = ((a + b) * 0.5, (a - b) * 0.5),
                        2 => (a, b) = (a + b, a - b),
                        _ => {}
                    }
                    l[i] = a * self.gain;
                    r_ch[i] = b * self.gain;
                }
            }
            [m] => {
                for x in m[..n].iter_mut() {
                    self.gain = self.target + (self.gain - self.target) * self.glide;
                    let mut a = clean(*x);
                    if self.dc {
                        a = dc(&mut self.dc_state[0], a, r);
                    }
                    *x = a * pol[0] * self.gain;
                }
            }
            [] => {}
        }
        self.dc_state = self.dc_state.map(|(x, y)| (faded(x), faded(y)));
    }

    fn reset(&mut self) {
        self.dc_state = [(0.0, 0.0); 2];
        self.gain = self.target;
    }
}

fn clean(x: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        0.0
    }
}

fn dc(s: &mut (f32, f32), x: f32, r: f32) -> f32 {
    let y = x - s.0 + r * s.1;
    *s = (x, y);
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(u: &mut Utility, l: f32, r: f32) -> (f32, f32) {
        let (mut a, mut b) = (vec![l; 8], vec![r; 8]);
        u.process(&mut [&mut a, &mut b]);
        (a[7], b[7])
    }

    #[test]
    fn each_control_does_what_it_says() {
        let mut u = Utility::new(48_000.0);
        assert_eq!(run(&mut u, 0.5, 0.25), (0.5, 0.25), "defaults pass through");
        u.set(1, 1.0);
        assert_eq!(run(&mut u, 0.5, 0.25), (-0.5, 0.25), "left polarity");
        u.set(1, 0.0);
        u.set(4, 1.0);
        assert_eq!(run(&mut u, 0.5, 0.25), (0.25, 0.5), "swap");
        u.set(4, 0.0);
        u.set(3, 0.0);
        assert_eq!(run(&mut u, 0.5, 0.25), (0.375, 0.375), "width 0 is mono");
        u.set(3, 100.0);
        u.set(5, 1.0);
        assert_eq!(run(&mut u, 0.5, 0.25), (0.375, 0.125), "encode to M/S");
        u.set(5, 2.0);
        assert_eq!(run(&mut u, 0.375, 0.125), (0.5, 0.25), "decode back");
    }

    #[test]
    fn gain_glides_and_dc_goes() {
        let mut u = Utility::new(48_000.0);
        u.set(0, -6.0);
        let mut x = vec![1.0f32; 48_000];
        u.process(&mut [&mut x]);
        assert!(
            x[0] > 0.9 && (x[47_999] - 0.501).abs() < 0.002,
            "{} … {}",
            x[0],
            x[47_999]
        );
        u.set(0, 0.0);
        u.set(6, 1.0);
        let mut y = vec![0.3f32; 96_000];
        u.process(&mut [&mut y]);
        assert!(y[95_999].abs() < 0.001, "DC removed: {}", y[95_999]);
    }
}
