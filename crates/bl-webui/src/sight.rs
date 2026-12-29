//! What eyes can tell apart: how well one colour is read on another, and how
//! far two are from each other, for colour-blind eyes too (BL-ENC-05). Pure
//! arithmetic, for the themes and for looks that come from somewhere else.

use egui::Color32;

/// Red, green and blue as light, 0 to 1.
fn lit(c: Color32) -> [f32; 3] {
    [c.r(), c.g(), c.b()].map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
}

/// How light it is, 0 to 1 (WCAG's relative luminance).
pub fn light(c: Color32) -> f32 {
    let [r, g, b] = lit(c);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// How well one is read on the other, 1 to 21 (WCAG).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Black or white, whichever is read better on a lit colour.
pub fn ink_on(c: Color32) -> Color32 {
    if contrast(c, Color32::BLACK) >= contrast(c, Color32::WHITE) {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

type Matrix = [[f32; 3]; 3];

/// How others see it: Machado, Oliveira and Fernandes, "A physiologically-based
/// model for simulation of color vision deficiency" (2009), at its strongest.
/// All eyes first, then those without red, green and blue cones.
const EYES: [Matrix; 4] = [
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    [
        [0.152286, 1.052583, -0.204868],
        [0.114503, 0.786281, 0.099216],
        [-0.003882, -0.048116, 1.051998],
    ],
    [
        [0.367322, 0.860646, -0.227968],
        [0.280085, 0.672501, 0.047413],
        [-0.011820, 0.042940, 0.968881],
    ],
    [
        [1.255528, -0.076749, -0.178779],
        [-0.078411, 0.930809, 0.147602],
        [0.004733, 0.691367, 0.303900],
    ],
];

fn by(m: &Matrix, v: [f32; 3]) -> [f32; 3] {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

/// In Oklab, where a step is about as big as it looks.
fn seen(c: Color32, eyes: &Matrix) -> [f32; 3] {
    let v = by(eyes, lit(c)).map(|x| x.clamp(0.0, 1.0));
    let cones = [
        [0.412_221_46, 0.536_332_55, 0.051_445_995],
        [0.211_903_5, 0.680_699_5, 0.107_396_96],
        [0.088_302_46, 0.281_718_85, 0.629_978_7],
    ];
    let lab = [
        [0.210_454_26, 0.793_617_8, -0.004_072_047],
        [1.977_998_5, -2.428_592_2, 0.450_593_7],
        [0.025_904_037, 0.782_771_77, -0.808_675_77],
    ];
    by(&lab, by(&cones, v).map(f32::cbrt))
}

/// How far apart two are to the eyes that tell them apart worst. Over 9 is
/// plain at a glance.
pub fn apart(a: Color32, b: Color32) -> f32 {
    let one = |eyes| {
        let (a, b) = (seen(a, eyes), seen(b, eyes));
        let sum: f32 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum();
        100.0 * sum.sqrt()
    };
    EYES.iter().map(one).fold(f32::INFINITY, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_is_as_the_standard_has_it() {
        let grey = Color32::from_rgb(0x76, 0x76, 0x76);
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(grey, Color32::WHITE) - 4.54).abs() < 0.01);
        assert_eq!(contrast(grey, grey), 1.0);
        assert_eq!(ink_on(Color32::from_rgb(250, 240, 120)), Color32::BLACK);
        assert_eq!(ink_on(Color32::from_rgb(90, 0, 40)), Color32::WHITE);
    }

    #[test]
    fn red_and_green_of_one_lightness_are_one_colour_to_some() {
        let (red, green) = (
            Color32::from_rgb(0xC8, 0x50, 0x30),
            Color32::from_rgb(0x80, 0x80, 0x20),
        );
        let all = [Color32::BLACK, Color32::WHITE];
        assert!(apart(red, green) < 6.0, "{}", apart(red, green));
        assert!(apart(all[0], all[1]) > 99.0);
        assert_eq!(apart(red, red), 0.0);
    }
}
