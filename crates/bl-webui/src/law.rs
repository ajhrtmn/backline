//! Control laws (plan §2p): how a control's travel, 0 at the bottom to 1 at
//! the top, maps to the value it sets. Frequencies and times travel
//! logarithmically, so 20–200 Hz gets as much of the knob as 2–20 kHz;
//! levels use the fader taper (`taper`). One law per control, shared by
//! every knob that sets it, so a plugin's panel and, later, its automation
//! lane agree.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    Linear,
    /// Equal ratios take equal travel. Needs a range above zero; anything
    /// else falls back to linear.
    Log,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlLaw {
    pub shape: Shape,
    pub min: f64,
    pub max: f64,
}

impl ControlLaw {
    pub fn new(shape: Shape, min: f64, max: f64) -> Self {
        let ok = min.is_finite() && max.is_finite() && max > min && (max - min).is_finite();
        let (min, max) = if ok { (min, max) } else { (0.0, 1.0) };
        let shape = if shape == Shape::Log && min <= 0.0 {
            Shape::Linear
        } else {
            shape
        };
        ControlLaw { shape, min, max }
    }

    /// Where `v` sits along the travel (0..=1). NaN sits at the bottom.
    pub fn to_pos(&self, v: f64) -> f64 {
        if v.is_nan() {
            return 0.0;
        }
        let v = v.clamp(self.min, self.max);
        let p = match self.shape {
            Shape::Linear => (v - self.min) / (self.max - self.min),
            Shape::Log => (v / self.min).ln() / (self.max / self.min).ln(),
        };
        p.clamp(0.0, 1.0)
    }

    /// The value at a point of the travel (0..=1).
    pub fn from_pos(&self, p: f64) -> f64 {
        let p = if p.is_finite() {
            p.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let v = match self.shape {
            Shape::Linear => self.min + p * (self.max - self.min),
            Shape::Log => self.min * (self.max / self.min).powf(p),
        };
        v.clamp(self.min, self.max)
    }
}

/// A value as a readout: few digits, its unit, kHz above 1000 Hz.
pub fn value_text(v: f64, unit: &str) -> String {
    if !v.is_finite() {
        return "—".into();
    }
    let (v, unit) = if unit == "Hz" && v.abs() >= 1000.0 {
        (v / 1000.0, "kHz")
    } else {
        (v, unit)
    };
    let digits = match v.abs() {
        a if a >= 100.0 => 0,
        a if a >= 10.0 => 1,
        _ => 2,
    };
    let num = format!("{v:.digits$}");
    if unit.is_empty() {
        num
    } else if unit.starts_with(':') {
        format!("{num}{unit}")
    } else {
        format!("{num} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_travel_gives_each_decade_the_same_room() {
        let l = ControlLaw::new(Shape::Log, 20.0, 20_000.0);
        assert!((l.to_pos(200.0) - 1.0 / 3.0).abs() < 1e-9);
        assert!((l.to_pos(2_000.0) - 2.0 / 3.0).abs() < 1e-9);
        assert!((l.from_pos(0.5) - 632.455).abs() < 0.01);
    }

    #[test]
    fn positions_and_values_round_trip() {
        for l in [
            ControlLaw::new(Shape::Log, 0.05, 50.0),
            ControlLaw::new(Shape::Linear, -60.0, 0.0),
        ] {
            for i in 0..=100 {
                let p = i as f64 / 100.0;
                assert!((l.to_pos(l.from_pos(p)) - p).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn hostile_ranges_and_values_stay_in_bounds() {
        let odd = [f64::NAN, f64::INFINITY, -f64::INFINITY, -1e300, 0.0, 1e300];
        for &a in &odd {
            for &b in &odd {
                for shape in [Shape::Linear, Shape::Log] {
                    let l = ControlLaw::new(shape, a, b);
                    for &v in &odd {
                        let p = l.to_pos(v);
                        assert!((0.0..=1.0).contains(&p), "{a} {b} {v}");
                        let back = l.from_pos(v);
                        assert!(back.is_finite());
                    }
                }
            }
        }
        // Log below zero falls back to linear rather than NaN.
        assert_eq!(ControlLaw::new(Shape::Log, 0.0, 500.0).shape, Shape::Linear);
    }

    #[test]
    fn readouts_are_short() {
        assert_eq!(value_text(1500.0, "Hz"), "1.50 kHz");
        assert_eq!(value_text(4.0, ":1"), "4.00:1");
        assert_eq!(value_text(-18.0, "dB"), "-18.0 dB");
        assert_eq!(value_text(120.0, "ms"), "120 ms");
        assert_eq!(value_text(f64::NAN, "dB"), "—");
    }
}
