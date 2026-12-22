//! How long the canvas takes to lay out a frame while the song plays
//! (M6 piece 1's budget: under 4 ms with 1,000 clips in view), and that it
//! asks for no frames at all when nothing moves. Run by the budget step:
//! `cargo test --release -p bl-canvas --test perf -- --ignored --test-threads=1`.

use bl_canvas::{Canvas, TransportState};
use bl_web::Session;
use std::time::Instant;

/// CI machines are slower than a person's: `BL_PERF_SLACK` widens the limit.
fn slack() -> f64 {
    std::env::var("BL_PERF_SLACK")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|s: &f64| s.is_finite() && *s >= 1.0)
        .unwrap_or(1.0)
}

/// 20 tracks of 50 clips, all in view.
fn big_song() -> Session {
    let mut s = Session::demo().unwrap();
    let names: Vec<String> = s.view().nodes.iter().map(|n| n.name.clone()).collect();
    for n in names {
        let _ = s.run(&format!("track.delete \"{n}\""), 0);
    }
    for t in 0..20 {
        s.run(&format!("track.add audio T{t}"), 0).unwrap();
        for c in 0..50 {
            s.run(&format!("clip.add T{t} take.wav {c}s 0.9s"), 0)
                .unwrap();
        }
    }
    s
}

fn state(position: i64, playing: bool) -> Option<TransportState> {
    Some(TransportState {
        position,
        playing,
        recording: false,
    })
}

fn canvas(song: &mut Session) -> Canvas {
    let mut c = Canvas::new(song);
    c.app_mut().edit.row_height = 32.0;
    c.app_mut().panes = bl_webui_panes();
    c.app_mut().set_transport(state(0, false));
    for _ in 0..5 {
        c.run(song, 1920, 1080, 1.0, 0);
    }
    c
}

fn bl_webui_panes() -> bl_webui::app::Panes {
    bl_webui::app::Panes {
        left: false,
        right: false,
        command: false,
    }
}

#[test]
#[ignore = "timing: run by the budget step"]
fn a_frame_while_playing_with_1000_clips_in_view_is_under_4_ms() {
    let mut song = big_song();
    let mut c = canvas(&mut song);
    assert!(
        c.app().edit.hits.len() >= 1000,
        "{} clips in view",
        c.app().edit.hits.len()
    );
    // The typical frame, so one stall on a busy machine isn't a failure.
    let mut ms: Vec<f64> = (0..200)
        .map(|k| {
            c.app_mut().set_transport(state(k * 800, true));
            let t = Instant::now();
            c.run(&mut song, 1920, 1080, 1.0, 0);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    let (typical, slow) = (ms[ms.len() / 2], ms[ms.len() * 9 / 10]);
    println!("frame while playing, 1,000 clips: {typical:.2} ms typical, {slow:.2} ms at the 90th percentile");
    assert!(typical < 4.0 * slack(), "{typical:.2} ms");
}

#[test]
fn a_stopped_idle_canvas_asks_for_no_frames() {
    let mut song = Session::demo().unwrap();
    let mut c = canvas(&mut song);
    let f = c.run(&mut song, 1920, 1080, 1.0, 0);
    assert_eq!(
        f.repaint_after_ms, None,
        "nothing moves, so nothing is drawn"
    );
}
