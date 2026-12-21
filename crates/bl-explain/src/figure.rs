//! A small figure, drawn from a few lines of text: strokes and labels on a
//! sheet 100 wide and 50 high, up being up. The page says what to draw; the
//! GUI brings the colours. Curves come out as smooth (Catmull-Rom) lines,
//! ready to draw.

/// Strokes in one figure, and points in one stroke once smoothed.
pub const MAX_STROKES: usize = 12;
pub const MAX_POINTS: usize = 512;
const MAX_LABELS: usize = 8;
/// Given points in one stroke.
const MAX_GIVEN: usize = 48;
/// Points drawn between two given ones on a curve.
const STEPS: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    /// Each 0..=1 across and 0..=1 up.
    pub points: Vec<(f32, f32)>,
    /// What it was before, or a guide: drawn quietly.
    pub faint: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// Where its middle is, 0..=1 across and up.
    pub at: (f32, f32),
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Figure {
    /// What it shows, in words, for screen readers.
    pub caption: String,
    pub strokes: Vec<Stroke>,
    pub labels: Vec<Label>,
}

pub(crate) const WIDTH: f32 = 100.0;
pub(crate) const HEIGHT: f32 = 50.0;

/// `12,40` on the sheet, as 0..=1 each way.
fn point(w: &str) -> Result<(f32, f32), String> {
    let bad = || format!("\"{w}\" isn't a point like 20,35 (0-100 across, 0-50 up)");
    let (x, y) = w.split_once(',').ok_or_else(bad)?;
    let read = |v: &str, max: f32| {
        let v = v.trim().parse::<f32>().ok()?;
        (0.0..=max).contains(&v).then_some(v / max)
    };
    Ok((
        read(x, WIDTH).ok_or_else(bad)?,
        read(y, HEIGHT).ok_or_else(bad)?,
    ))
}

impl Figure {
    /// Add one line of a figure:
    /// `caption The curve bends at the threshold`,
    /// `line [faint] x,y x,y …`, `curve [faint] x,y x,y …`,
    /// `wave [faint] x,y x,y cycles height` (a sine from one point to the
    /// other), `label x,y words`.
    pub(crate) fn line(&mut self, l: &str) -> Result<(), String> {
        let (what, rest) = l.split_once(' ').unwrap_or((l, ""));
        let rest = rest.trim();
        if what == "caption" {
            self.caption = rest.to_owned();
            return Ok(());
        }
        if what == "label" {
            let (at, text) = rest.split_once(' ').ok_or("a label is: label x,y words")?;
            if self.labels.len() == MAX_LABELS {
                return Err("too many labels".into());
            }
            self.labels.push(Label {
                at: point(at)?,
                text: text.trim().to_owned(),
            });
            return Ok(());
        }
        let (faint, rest) = match rest.strip_prefix("faint ") {
            Some(r) => (true, r),
            None => (false, rest),
        };
        let words: Vec<&str> = rest.split_whitespace().take(MAX_GIVEN + 1).collect();
        if words.len() > MAX_GIVEN {
            return Err(format!("more than {MAX_GIVEN} points"));
        }
        let points = match what {
            "line" | "curve" => {
                let given = words
                    .iter()
                    .map(|w| point(w))
                    .collect::<Result<Vec<_>, _>>()?;
                if given.len() < 2 {
                    return Err(format!("a {what} needs two points or more"));
                }
                if what == "curve" {
                    smooth(&given)
                } else {
                    given
                }
            }
            "wave" => wave(&words)?,
            _ => {
                return Err(format!(
                    "\"{what}\" isn't caption, line, curve, wave or label"
                ))
            }
        };
        if self.strokes.len() == MAX_STROKES {
            return Err("too many strokes".into());
        }
        self.strokes.push(Stroke { points, faint });
        Ok(())
    }
}

/// A sine from one point to another: cycles, then its height on the sheet.
fn wave(words: &[&str]) -> Result<Vec<(f32, f32)>, String> {
    let [from, to, cycles, height] = words else {
        return Err("a wave is: wave x,y x,y cycles height".into());
    };
    let (from, to) = (point(from)?, point(to)?);
    let number = |w: &str, max: f32| {
        let v = w.parse::<f32>().ok().filter(|v| (0.0..=max).contains(v));
        v.ok_or_else(|| format!("\"{w}\" isn't a number from 0 to {max}"))
    };
    let (cycles, height) = (number(cycles, 24.0)?, number(height, HEIGHT)? / HEIGHT);
    let n = ((cycles * 20.0).ceil() as usize).clamp(2, MAX_POINTS - 1);
    Ok((0..=n)
        .map(|i| {
            let f = i as f32 / n as f32;
            let up = (f * cycles * std::f32::consts::TAU).sin() * height;
            let y = from.1 + (to.1 - from.1) * f + up;
            (from.0 + (to.0 - from.0) * f, y.clamp(0.0, 1.0))
        })
        .collect())
}

/// A Catmull-Rom curve through the points, kept on the sheet.
fn smooth(p: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let last = p.len() - 1;
    let mut out = Vec::with_capacity(last * STEPS + 1);
    for i in 0..last {
        let (a, b, c, d) = (p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(last)]);
        for s in 0..STEPS {
            let t = s as f32 / STEPS as f32;
            let on = |a: f32, b: f32, c: f32, d: f32| {
                let v = b + 0.5
                    * t
                    * ((c - a)
                        + t * ((2.0 * a - 5.0 * b + 4.0 * c - d) + t * (3.0 * (b - c) + d - a)));
                v.clamp(0.0, 1.0)
            };
            out.push((on(a.0, b.0, c.0, d.0), on(a.1, b.1, c.1, d.1)));
        }
    }
    out.push(p[last]);
    out
}
