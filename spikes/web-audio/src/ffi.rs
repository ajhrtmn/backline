//! What the page calls: plain numbers in and out, so an audio thread needs no
//! glue. One engine per copy of the module, and one thread per copy.

use crate::{clock::Clock, engine::*, loopback, song};
use std::cell::RefCell;

/// Sound handed over in either direction: two seconds of stereo.
const HAND: usize = 1 << 18;

struct All {
    engine: Engine,
    clock: Clock,
    hand: Vec<f32>,
    out: [*const f32; 2],
    made: Vec<f32>,
    rate: f64,
}
thread_local!(static ALL: RefCell<Option<All>> = const { RefCell::new(None) });

fn with<T: Default>(f: impl FnOnce(&mut All) -> T) -> T {
    ALL.with(|a| {
        a.try_borrow_mut()
            .ok()
            .and_then(|mut a| a.as_mut().map(f))
            .unwrap_or_default()
    })
}

macro_rules! page {
    ($($name:ident($($arg:ident: $t:ty),*) $(-> $r:ty)? = $f:expr;)*) => {$(
        #[no_mangle]
        pub extern "C" fn $name($($arg: $t),*) $(-> $r)? { with($f) }
    )*};
}

#[no_mangle]
pub extern "C" fn init(rate: f64) {
    let all = All {
        engine: Engine::new(rate),
        clock: Clock::new(rate),
        hand: vec![0.0; HAND],
        out: [std::ptr::null(); 2],
        made: vec![],
        rate,
    };
    ALL.with(|a| *a.borrow_mut() = Some(all));
}

page! {
    hand() -> usize = |a| a.hand.as_ptr() as usize;
    push(track: u32, floats: u32) -> u32 = |a| {
        let sound = a.hand.get(..floats as usize).unwrap_or(&[]);
        a.engine.push(track as usize, sound) as u32
    };
    process(frames: u32, wall_ms: f64) = |a| {
        a.clock.tick(wall_ms, frames as usize);
        let (l, r) = a.engine.process(frames as usize);
        a.out = [l.as_ptr(), r.as_ptr()];
    };
    out(side: u32) -> usize = |a| a.out[(side & 1) as usize] as usize;
    play(on: u32) = |a| a.engine.play(on != 0);
    gain(track: u32, gain: f32) = |a| a.engine.gain(track as usize, gain);
    mute(track: u32, on: u32) = |a| a.engine.mute(track as usize, on != 0);
    note(player: u32, pitch: u32, velocity: u32) =
        |a| a.engine.note(player as usize, pitch.min(127) as u8, velocity.min(127) as u8);
    position() -> f64 = |a| a.engine.position() as f64;
    starved() -> u32 = |a| a.engine.starved();
    peak(track: u32) -> f32 = |a| a.engine.peak(track as usize);
    clock_rest() = |a| a.clock.rest();
    clock_restart() = |a| a.clock.restart();
    clock_clear() = |a| a.clock.clear();
    clock_allow(ms: f64) = |a| a.clock.allow(ms);
    lost_ms() -> f64 = |a| a.clock.lost_ms();
    gaps() -> u32 = |a| a.clock.gaps();
    longest_ms() -> f64 = |a| a.clock.longest_ms();
    late() -> u32 = |a| a.clock.late();
    song_frames() -> u32 = |a| song::frames(a.rate) as u32;
    song_track(track: u32) -> usize = |a| {
        a.made = song::track(track as usize, a.rate);
        a.made.as_ptr() as usize
    };
    click() -> usize = |a| {
        a.made = loopback::click(a.rate);
        a.made.as_ptr() as usize
    };
    click_frames() -> u32 = |a| loopback::click(a.rate).len() as u32;
}

/// Where the click is in the first `frames` of `hand` (one channel), or -1.
#[no_mangle]
pub extern "C" fn find(frames: u32) -> i32 {
    with(|a| {
        let heard = a.hand.get(..frames as usize).unwrap_or(&[]);
        Some(loopback::find(heard, a.rate).map_or(-1, |at| at as i32))
    })
    .unwrap_or(-1)
}
