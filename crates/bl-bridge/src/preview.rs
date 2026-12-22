//! The browser's preview, across the bridge: a deck that gets a loop ready
//! on its own thread (read, stretched to the song: the very code a dropped
//! clip goes through) and plays it on the audio thread after the master, so
//! it is heard but never metered, frozen, recorded or exported.
//!
//! Orders reach the audio thread through a lock-free queue, and sounds it is
//! finished with come back through another to be freed on the GUI's thread.
//! The rules of when and where it plays are `bl_dsp::preview`.

use bl_canvas::{PreviewAsk, PreviewRequest as Request, PreviewStatus as Status};
use bl_dsp::preview::{Place, Player, Sound, State};
use std::cell::UnsafeCell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};

const QUEUE: usize = 64;
/// Longer files are previewed from their start, this far.
const LONGEST: f64 = 120.0;
const PART: f64 = 60.0;
enum Order {
    Play(Arc<Sound>),
    Stop,
}

#[derive(Default)]
struct Asked {
    request: Option<Request>,
    /// The rate and tempo it was made for.
    rate: u32,
    bpm: f64,
    loading: bool,
    error: Option<String>,
}

struct Shared {
    /// Audio thread only, and only by whoever holds `busy`.
    player: UnsafeCell<Player>,
    orders: UnsafeCell<rtrb::Consumer<Order>>,
    done: UnsafeCell<rtrb::Producer<Arc<Sound>>>,
    /// Two engine graphs can overlap for a moment while one replaces the
    /// other: the second to come skips its block.
    busy: AtomicBool,
    inbox: Mutex<rtrb::Producer<Order>>,
    finished: Mutex<rtrb::Consumer<Arc<Sound>>>,
    asked: Mutex<Asked>,
    /// Goes up with every play and stop: a sound that took long to get
    /// ready isn't played if something else was asked for since.
    number: AtomicU64,
    rate: AtomicU32,
    /// f64 bits.
    bpm: AtomicU64,
    quarters: AtomicU64,
    /// Linear gain, f32 bits.
    level: AtomicU32,
    state: AtomicU8,
    progress: AtomicU32,
}

// SAFETY: the `UnsafeCell`s are touched only in `rt_preview`, by one caller
// at a time (`busy`); everything else is atomic or behind a lock the audio
// thread never takes.
unsafe impl Sync for Shared {}
unsafe impl Send for Shared {}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Preview {
    shared: Arc<Shared>,
    jobs: Sender<(u64, Request)>,
}

pub fn preview_new() -> Box<Preview> {
    let (order_in, order_out) = rtrb::RingBuffer::new(QUEUE);
    // Room for everything the audio thread can hold and be sent.
    let (done_in, done_out) = rtrb::RingBuffer::new(QUEUE * 4);
    let shared = Arc::new(Shared {
        player: UnsafeCell::new(Player::default()),
        orders: UnsafeCell::new(order_out),
        done: UnsafeCell::new(done_in),
        busy: AtomicBool::new(false),
        inbox: Mutex::new(order_in),
        finished: Mutex::new(done_out),
        asked: Mutex::new(Asked::default()),
        number: AtomicU64::new(0),
        rate: AtomicU32::new(0),
        bpm: AtomicU64::new(120f64.to_bits()),
        quarters: AtomicU64::new(4f64.to_bits()),
        level: AtomicU32::new(1f32.to_bits()),
        state: AtomicU8::new(0),
        progress: AtomicU32::new(0),
    });
    let (jobs, inbox) = channel();
    let made = std::thread::Builder::new().name("preview".into()).spawn({
        let shared = shared.clone();
        move || get_ready(&shared, &inbox)
    });
    if let Err(e) = made {
        tracing::error!("no preview: its thread didn't start: {e}");
    }
    Box::new(Preview { shared, jobs })
}

/// The deck's thread: one request at a time, always the newest. Ends when
/// the last [`Preview`] is gone.
fn get_ready(shared: &Shared, jobs: &Receiver<(u64, Request)>) {
    while let Ok(mut job) = jobs.recv() {
        while let Ok(newer) = jobs.try_recv() {
            job = newer;
        }
        let (number, request) = job;
        let current = || shared.number.load(Ordering::Acquire) == number;
        if !current() {
            continue;
        }
        let rate = shared.rate.load(Ordering::Acquire);
        let bpm = f64::from_bits(shared.bpm.load(Ordering::Acquire));
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            sound_for(&request, rate, bpm, &current)
        }))
        .unwrap_or_else(|_| Err("Backline couldn't make sense of this file".into()));
        let mut asked = lock(&shared.asked);
        // Checked with the lock held, as asking for something else takes it.
        if !current() {
            continue;
        }
        asked.loading = false;
        match made {
            Ok(sound) => {
                asked.rate = rate;
                asked.bpm = bpm;
                asked.error = None;
                if lock(&shared.inbox)
                    .push(Order::Play(Arc::new(sound)))
                    .is_err()
                {
                    asked.error = Some("the audio isn't running".into());
                }
            }
            Err(e) => {
                tracing::info!("preview: {}: {e}", request.path);
                asked.error = Some(e);
            }
        }
    }
}

/// Read and stretch a file as the song plays it, at the engine's rate,
/// for as long as `wanted`: a newer choice doesn't wait for an older one.
fn sound_for(r: &Request, rate: u32, bpm: f64, wanted: &dyn Fn() -> bool) -> Result<Sound, String> {
    if rate == 0 {
        return Err("the audio isn't running".into());
    }
    let (info, samples) = bl_project::media::conform_start(
        Path::new(&r.path),
        rate,
        r.stretch,
        (LONGEST, PART),
        wanted,
    )
    .map_err(|e| e.to_string())?;
    let ch = usize::from(info.channels.max(1));
    let channels: Vec<Vec<f32>> = (0..ch.min(2))
        .map(|c| samples.iter().skip(c).step_by(ch).copied().collect())
        .collect();
    let beats = info.frames as f64 / f64::from(rate) * bpm / 60.0;
    let whole = beats.round();
    Ok(Sound {
        channels,
        once: r.once,
        beats: (!r.once && whole >= 1.0 && (beats - whole).abs() < 0.1).then_some(whole as u32),
    })
}

impl Preview {
    /// Another handle on the same deck.
    pub fn share(&self) -> Box<Preview> {
        Box::new(Preview {
            shared: self.shared.clone(),
            jobs: self.jobs.clone(),
        })
    }

    /// Do what the browser asked.
    pub fn ask(&self, a: PreviewAsk) {
        match a {
            PreviewAsk::Play(r) => self.play(r),
            PreviewAsk::Stop => self.stop(),
            PreviewAsk::Level(db) => self.set_level(db),
        }
    }

    pub fn play(&self, r: Request) {
        let s = &self.shared;
        let mut asked = lock(&s.asked);
        let number = s.number.fetch_add(1, Ordering::AcqRel) + 1;
        asked.error = None;
        asked.loading = self.jobs.send((number, r.clone())).is_ok();
        asked.request = Some(r);
    }

    pub fn stop(&self) {
        let s = &self.shared;
        let mut asked = lock(&s.asked);
        s.number.fetch_add(1, Ordering::AcqRel);
        *asked = Asked::default();
        let _ = lock(&s.inbox).push(Order::Stop);
    }

    pub fn set_level(&self, db: f64) {
        let gain = if db.is_nan() || db <= bl_canvas::PREVIEW_LEVEL_MIN {
            0.0
        } else {
            10f64.powf(db.min(bl_canvas::PREVIEW_LEVEL_MAX) / 20.0)
        };
        self.shared
            .level
            .store((gain as f32).to_bits(), Ordering::Release);
    }

    /// The engine is about to play at this rate.
    pub fn prepare(&self, rate: f64) {
        if rate.is_finite() && (1_000.0..=768_000.0).contains(&rate) {
            self.shared.rate.store(rate as u32, Ordering::Release);
        }
    }

    /// The song's tempo and the length of its bars.
    pub fn set_song(&self, bpm: f64, quarters_per_bar: f64) {
        for (to, v) in [
            (&self.shared.bpm, bpm),
            (&self.shared.quarters, quarters_per_bar),
        ] {
            if v.is_finite() && v > 0.0 {
                to.store(v.to_bits(), Ordering::Release);
            }
        }
    }

    /// Call often, off the audio thread: frees what has finished, makes the
    /// sound again if the engine's rate changed, and says how it's going.
    pub fn poll(&self) -> Status {
        let s = &self.shared;
        while let Ok(sound) = lock(&s.finished).pop() {
            drop(sound);
        }
        let mut asked = lock(&s.asked);
        let state = s.state.load(Ordering::Acquire);
        let rate = s.rate.load(Ordering::Acquire);
        let stale = asked.error.is_none() && !asked.loading && asked.rate != rate;
        if let Some(r) = asked.request.clone().filter(|_| stale) {
            drop(asked);
            self.play(r);
            asked = lock(&s.asked);
        }
        Status {
            path: asked
                .request
                .as_ref()
                .map(|r| r.path.clone())
                .unwrap_or_default(),
            loading: asked.loading,
            waiting: state == 1,
            playing: state == 2,
            progress: f32::from_bits(s.progress.load(Ordering::Relaxed)),
            error: asked.error.clone(),
        }
    }

    /// Audio thread: add the preview to this block. `song` is the song's
    /// position in frames while it plays, or below 0 when it's stopped.
    ///
    /// # Safety
    /// `left` (and `right`, unless null) must point at `frames` samples that
    /// can be read and written during the call, and not at the same ones.
    pub unsafe fn rt_preview(&self, left: *mut f32, right: *mut f32, frames: u32, song: i64) {
        const MOST: u32 = 1 << 16;
        let s = &*self.shared;
        if left.is_null() || frames == 0 || frames > MOST || s.busy.swap(true, Ordering::Acquire) {
            return;
        }
        // SAFETY: `busy` makes this the only user of the cells.
        let (player, orders, done) = unsafe {
            (
                &mut *s.player.get(),
                &mut *s.orders.get(),
                &mut *s.done.get(),
            )
        };
        let mut trash = |sound: Arc<Sound>| {
            if let Err(rtrb::PushError::Full(sound)) = done.push(sound) {
                // Never freed here: losing its memory beats a dropout.
                std::mem::forget(sound);
            }
        };
        while let Ok(o) = orders.pop() {
            match o {
                Order::Play(sound) => player.play(sound, &mut trash),
                Order::Stop => player.stop(&mut trash),
            }
        }
        let n = frames as usize;
        // SAFETY: the caller promises `frames` samples behind each pointer.
        let l = unsafe { std::slice::from_raw_parts_mut(left, n) };
        let r = (!right.is_null() && right != left)
            .then(|| unsafe { std::slice::from_raw_parts_mut(right, n) });
        let rate = f64::from(s.rate.load(Ordering::Relaxed));
        let beat = rate * 60.0 / f64::from_bits(s.bpm.load(Ordering::Relaxed));
        let place = Place {
            song: (song >= 0).then_some(song),
            beat,
            bar: beat * f64::from_bits(s.quarters.load(Ordering::Relaxed)),
        };
        player.render(
            l,
            r,
            place,
            f32::from_bits(s.level.load(Ordering::Relaxed)),
            &mut trash,
        );
        let state = match player.state() {
            State::Idle => 0,
            State::Waiting => 1,
            State::Playing => 2,
        };
        s.state.store(state, Ordering::Release);
        s.progress
            .store(player.progress().to_bits(), Ordering::Relaxed);
        s.busy.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bl_model::Stretch;
    use std::time::{Duration, Instant};

    /// A loop at `bpm`, `beats` long, each beat a click and a note, 44.1 kHz.
    fn loop_wav(path: &Path, bpm: f64, beats: u32) {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        let beat = 44_100.0 * 60.0 / bpm;
        for i in 0..(beat * f64::from(beats)).round() as u32 {
            let since = (f64::from(i) % beat) as f32 / 44_100.0;
            let v = (-since * 20.0).exp() * (since * 440.0 * std::f32::consts::TAU).cos() * 0.5;
            w.write_sample(v).unwrap();
            w.write_sample(-v).unwrap();
        }
        w.finalize().unwrap();
    }

    fn block(p: &Preview, song: i64, n: usize) -> (Vec<f32>, Vec<f32>) {
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        unsafe { p.rt_preview(l.as_mut_ptr(), r.as_mut_ptr(), n as u32, song) };
        (l, r)
    }

    fn loaded(p: &Preview) -> Status {
        let t = Instant::now();
        loop {
            let s = p.poll();
            if !s.loading || t.elapsed() > Duration::from_secs(20) {
                return s;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn request(path: &Path, stretch: Stretch) -> Request {
        Request {
            path: path.to_string_lossy().into_owned(),
            stretch,
            once: false,
        }
    }

    /// The exit test's other half: what you hear follows the song.
    #[test]
    fn the_preview_is_the_clip_in_the_songs_tempo_and_on_its_bar() {
        let d = tempfile::tempdir().unwrap();
        let wav = d.path().join("Loop_100_Am.wav");
        loop_wav(&wav, 100.0, 8);
        let p = preview_new();
        p.prepare(48_000.0);
        p.set_song(125.0, 4.0);
        let facts = bl_assets::loops::listen(&wav).unwrap().facts;
        let song = bl_loops::Song {
            tempo: 125.0,
            key: "C minor".parse().ok(),
        };
        let how = bl_loops::fit(&facts, &song, bl_loops::Follow::default());
        assert_eq!((how.speed, how.transpose), (1.25, 3));
        p.play(request(&wav, how));
        assert_eq!(loaded(&p).error, None);
        // 125 BPM at 48 kHz: 23,040 frames a beat, 92,160 a bar.
        let from = 92_160 - 1_000;
        let mut heard = Vec::new();
        for i in 0..400 {
            let (l, _) = block(&p, from + i * 512, 512);
            heard.extend(l);
        }
        assert!(p.poll().playing);
        assert!(
            heard[..1_000].iter().all(|v| *v == 0.0),
            "it waits for the bar"
        );
        // Sample for sample what a clip dropped there would play.
        let (info, clip) = bl_project::media::conform(&wav, 48_000, how).unwrap();
        assert_eq!(info.frames, 8 * 23_040);
        for i in 0..info.frames as usize {
            assert_eq!(heard[1_000 + i], clip[i * 2], "frame {i}");
        }
        // And round again from the top, on the beat.
        assert_eq!(heard[1_000 + info.frames as usize], clip[0]);
        // The level is its own, and stopping stops.
        p.stop();
        block(&p, -1, 4_096);
        assert!(block(&p, -1, 512).0.iter().all(|v| *v == 0.0));
        let s = p.poll();
        assert!(!s.playing && s.path.is_empty());
    }

    #[test]
    fn a_new_choice_wins_over_one_still_loading_and_errors_are_said() {
        let d = tempfile::tempdir().unwrap();
        let (slow, quick) = (d.path().join("slow.wav"), d.path().join("quick.wav"));
        loop_wav(&slow, 60.0, 60);
        loop_wav(&quick, 120.0, 4);
        let p = preview_new();
        p.play(request(&quick, Stretch::NONE));
        assert!(loaded(&p).error.unwrap().contains("audio"), "no rate yet");
        p.prepare(44_100.0);
        p.play(request(&slow, Stretch::new(0.9, 2)));
        p.play(request(&quick, Stretch::NONE));
        let s = loaded(&p);
        assert!(s.path.ends_with("quick.wav") && s.error.is_none());
        let (l, r) = block(&p, -1, 256);
        assert!((l[0] - 0.5).abs() < 1e-3 && l[0] == -r[0]);
        std::thread::sleep(Duration::from_millis(50));
        assert!(p.poll().path.ends_with("quick.wav"));
        p.play(request(&d.path().join("gone.wav"), Stretch::NONE));
        assert!(loaded(&p).error.unwrap().contains("gone.wav"));
        // Stopped before it was ready: never heard.
        p.stop();
        block(&p, -1, 4_096);
        p.play(request(&slow, Stretch::new(0.8, 1)));
        p.stop();
        std::thread::sleep(Duration::from_millis(300));
        assert!(block(&p, -1, 512).0.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn a_change_of_rate_makes_the_sound_again() {
        let d = tempfile::tempdir().unwrap();
        let wav = d.path().join("a.wav");
        loop_wav(&wav, 120.0, 4);
        let p = preview_new();
        p.prepare(44_100.0);
        p.play(request(&wav, Stretch::NONE));
        assert_eq!(loaded(&p).error, None);
        assert_eq!(lock(&p.shared.asked).rate, 44_100);
        block(&p, -1, 64);
        p.prepare(96_000.0);
        // Not "it is loading now": a quick machine can be done by then.
        assert_eq!(loaded(&p).error, None);
        assert_eq!(lock(&p.shared.asked).rate, 96_000);
    }

    #[test]
    fn bad_blocks_are_ignored() {
        let p = preview_new();
        p.prepare(f64::NAN);
        p.set_song(0.0, f64::INFINITY);
        p.set_level(f64::NAN);
        let mut x = [0.0f32; 8];
        unsafe {
            p.rt_preview(std::ptr::null_mut(), x.as_mut_ptr(), 8, 0);
            p.rt_preview(x.as_mut_ptr(), std::ptr::null_mut(), 0, 0);
            p.rt_preview(x.as_mut_ptr(), std::ptr::null_mut(), u32::MAX, 0);
            p.rt_preview(x.as_mut_ptr(), std::ptr::null_mut(), 8, i64::MAX);
        }
        assert_eq!(x, [0.0; 8]);
    }
}
