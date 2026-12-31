use super::*;
use egui::vec2;

fn sound(node: &str, pieces: &[(f64, f64, f64)], shape: usize) -> Sound {
    Sound {
        node: node.into(),
        pieces: pieces
            .iter()
            .map(|&(from, to, first)| Piece {
                from,
                to,
                first,
                grain: 480.0,
            })
            .collect(),
        shape: vec![0.5; shape],
    }
}

/// What it draws on a lane 1000 wide: how many shapes, and how far right.
fn drawn(taking: &Taking, node: &str) -> (usize, f32) {
    let ctx = egui::Context::default();
    let lane = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 60.0));
    let input = egui::RawInput {
        screen_rect: Some(lane),
        ..Default::default()
    };
    let tl = Timeline {
        samples_per_px: 96.0,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        let t = Theme::from_tokens();
        taking.draw(ui.painter(), &t, &tl, (node, t.text), lane);
    });
    out.textures_delta.clear();
    let shapes: Vec<_> = out
        .shapes
        .iter()
        .flat_map(|s| match &s.shape {
            Shape::Vec(v) => v.clone(),
            one => vec![one.clone()],
        })
        .collect();
    let right = shapes
        .iter()
        .map(|s| s.visual_bounding_rect().right())
        .fold(0.0, f32::max);
    (shapes.len(), right)
}

#[test]
fn a_take_is_drawn_as_far_as_it_is_on_its_own_track_only() {
    let t = Taking {
        sounds: vec![sound("vox", &[(0.0, 48_000.0, 0.0)], 100)],
        ..Default::default()
    };
    let (shapes, right) = drawn(&t, "vox");
    assert!(shapes > 400, "a line to each pixel: {shapes}");
    assert!((499.0..=503.0).contains(&right), "{right}");
    assert_eq!(drawn(&t, "bass"), (0, 0.0));
    assert_eq!(drawn(&Taking::default(), "vox"), (0, 0.0));
}

#[test]
fn an_instrument_track_has_a_clip_before_its_first_note() {
    let mut t = Taking {
        onto: vec!["keys".into()],
        span: (0, 48_000),
        ..Default::default()
    };
    let (empty, right) = drawn(&t, "keys");
    assert!(
        empty > 0 && (499.0..=503.0).contains(&right),
        "{empty} {right}"
    );
    for (from, to) in [(0, Some(9_600)), (24_000, None)] {
        t.notes.push(Played {
            node: "keys".into(),
            pitch: 60,
            velocity: 100,
            from,
            to,
        });
    }
    assert_eq!(drawn(&t, "keys").0, empty + 2);
}

#[test]
fn hours_and_nonsense_cost_no_more_than_the_lane_is_wide() {
    let hour = 48_000.0 * 3_600.0;
    let mut wild = vec![sound("vox", &[(0.0, hour, 0.0)], 360_000)];
    let odd = [f64::NAN, f64::INFINITY, -f64::INFINITY, -1.0, 0.0, 1e300];
    for a in odd {
        for b in odd {
            let mut s = sound("vox", &[(a, b, b), (0.0, 9e4, a)], 3);
            s.shape = vec![f32::NAN, f32::INFINITY, -1.0];
            s.pieces[1].grain = b;
            wild.push(s);
        }
    }
    for s in wild {
        let t = Taking {
            sounds: vec![s],
            ..Default::default()
        };
        assert!(drawn(&t, "vox").0 < 4_000);
    }
}
