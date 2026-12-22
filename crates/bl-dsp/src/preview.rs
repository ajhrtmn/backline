//! The browser's preview player: one sound at a time, in step with the song.
//!
//! While the song plays, a loop starts on the next bar and its place in the
//! loop is worked out from the song's position, so it stays in time through
//! jumps and cycles for as long as it runs. While the song is stopped it
//! starts at once and runs freely. A one-shot always plays at once, once.
//!
//! [`Player::render`] runs on the audio thread: it never allocates, locks or
//! frees. A sound that is finished with goes to `trash`, for another thread
//! to free.

use std::sync::Arc;

/// Frames a voice takes to fade when it's cut off or put somewhere else.
const FADE: f32 = 256.0;

/// A sound ready to play: at the engine's rate, already in the song's key
/// and tempo.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sound {
    /// Equal lengths; the first two are heard.
    pub channels: Vec<Vec<f32>>,
    /// Play it once rather than round and round.
    pub once: bool,
    /// Its length in the song's beats (quarter notes), when it's a whole
    /// number of them: what keeps it in time.
    pub beats: Option<u32>,
    /// Frames to a beat, at the tempo it was made for (above 0).
    pub beat: f64,
}

impl Sound {
    pub fn frames(&self) -> usize {
        self.channels.iter().map(Vec::len).min().unwrap_or(0)
    }

    fn at(&self, i: usize) -> (f32, f32) {
        let get = |c: usize| self.channels.get(c).and_then(|c| c.get(i)).copied();
        let l = get(0).unwrap_or(0.0);
        (l, get(1).unwrap_or(l))
    }
}

/// Where the song is at a block's first frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// The song's position in frames, or `None` while it's stopped.
    pub song: Option<i64>,
    /// Where its bar starts, and the next bar line at or after it, in song
    /// frames.
    pub bar: f64,
    pub next_bar: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Idle,
    /// Loaded, and starting on the next bar.
    Waiting,
    Playing,
}

struct Voice {
    sound: Arc<Sound>,
    /// Frames into the sound.
    at: f64,
    /// The song frame its first beat fell on.
    anchor: f64,
    gain: f32,
    /// Added to the gain each frame.
    slope: f32,
}

impl Voice {
    /// How long one time round is: whole beats when it has them, so rounding
    /// never adds up.
    fn round(&self) -> f64 {
        match self.sound.beats {
            Some(b) => (f64::from(b) * self.sound.beat).max(1.0),
            None => self.sound.frames() as f64,
        }
    }

    /// Put it where the song says.
    fn lock(&mut self, song: f64) {
        if self.sound.beats.is_some() {
            self.at = (song - self.anchor).rem_euclid(self.round());
        }
    }

    /// One frame, and on to the next. `None` once it has finished.
    fn next(&mut self, round: f64) -> Option<(f32, f32)> {
        let frames = self.sound.frames();
        if self.at >= round {
            self.at -= round;
        }
        let i = self.at as usize;
        if self.gain <= 0.0 && self.slope <= 0.0 || self.sound.once && i >= frames {
            return None;
        }
        // The last beat's rounding can ask for a frame past the end.
        let (l, r) = if i < frames {
            self.sound.at(i)
        } else if i < frames + 2 {
            self.sound.at(frames - 1)
        } else {
            (0.0, 0.0)
        };
        let g = self.gain;
        self.gain = (g + self.slope).clamp(0.0, 1.0);
        if self.gain >= 1.0 {
            self.slope = 0.0;
        }
        self.at += 1.0;
        Some((l * g, r * g))
    }
}

/// One preview at a time, with the last one fading under it.
#[derive(Default)]
pub struct Player {
    now: Option<Voice>,
    old: Option<Voice>,
    /// Waits for the bar.
    next: Option<Arc<Sound>>,
    level: f32,
    /// Where the song should be at the next block, if nobody moves it.
    expect: Option<i64>,
}

impl Player {
    /// Play `sound` next. The one before keeps going until it starts.
    pub fn play(&mut self, sound: Arc<Sound>, trash: &mut impl FnMut(Arc<Sound>)) {
        if let Some(s) = self.next.replace(sound) {
            trash(s);
        }
    }

    pub fn stop(&mut self, trash: &mut impl FnMut(Arc<Sound>)) {
        if let Some(s) = self.next.take() {
            trash(s);
        }
        if let Some(v) = self.now.take() {
            self.fade_out(v, trash);
        }
    }

    /// Drop everything at once: the engine's rate changed.
    pub fn clear(&mut self, trash: &mut impl FnMut(Arc<Sound>)) {
        for v in [self.now.take(), self.old.take()].into_iter().flatten() {
            trash(v.sound);
        }
        if let Some(s) = self.next.take() {
            trash(s);
        }
        self.expect = None;
    }

    pub fn state(&self) -> State {
        if self.next.is_some() {
            State::Waiting
        } else if self.now.is_some() {
            State::Playing
        } else {
            State::Idle
        }
    }

    /// How far through the sound it is, 0 to 1.
    pub fn progress(&self) -> f32 {
        self.now.as_ref().map_or(0.0, |v| {
            (v.at / v.sound.frames().max(1) as f64).clamp(0.0, 1.0) as f32
        })
    }

    fn fade_out(&mut self, mut v: Voice, trash: &mut impl FnMut(Arc<Sound>)) {
        v.slope = -1.0 / FADE;
        if let Some(o) = self.old.replace(v) {
            trash(o.sound);
        }
    }

    /// Add this block's sound to `left` and `right`, at `level` (linear).
    pub fn render(
        &mut self,
        left: &mut [f32],
        mut right: Option<&mut [f32]>,
        place: Place,
        level: f32,
        trash: &mut impl FnMut(Arc<Sound>),
    ) {
        let n = left
            .len()
            .min(right.as_ref().map_or(usize::MAX, |r| r.len()));
        if n == 0 {
            return;
        }
        let bar_line = |v: f64| if v.is_finite() { v } else { 0.0 };
        let level = if level.is_finite() {
            level.clamp(0.0, 4.0)
        } else {
            0.0
        };

        // The song started, stopped or jumped under a loop: carry it over.
        if place.song != self.expect {
            if let (Some(song), Some(v)) = (place.song, &mut self.now) {
                if v.sound.beats.is_some() && !v.sound.once {
                    let from = Voice {
                        sound: v.sound.clone(),
                        ..*v
                    };
                    let song = song as f64;
                    if self.expect.is_none() {
                        // It ran freely: its first beat goes on this bar.
                        v.anchor = bar_line(place.bar);
                    }
                    v.lock(song);
                    if (v.at - from.at).abs() > 1.0 {
                        v.gain = 0.0;
                        v.slope = 1.0 / FADE;
                        self.fade_out(from, trash);
                    } else {
                        trash(from.sound);
                    }
                }
            }
        } else if let (Some(song), Some(v)) = (place.song, &mut self.now) {
            v.lock(song as f64);
        }
        self.expect = place.song.map(|s| s.saturating_add(n as i64));

        // Where in this block the waiting sound starts.
        let start = self.next.as_ref().and_then(|s| match place.song {
            Some(song) if !s.once => {
                let at = bar_line(place.next_bar);
                let k = (at - song as f64).ceil().max(0.0);
                (k < n as f64).then_some((k as usize, at))
            }
            _ => Some((0, place.song.unwrap_or(0) as f64)),
        });

        if self.now.is_none() && self.old.is_none() {
            // Nothing to glide: the first hit comes at its full level.
            self.level = level;
        }
        let slope = (level - self.level) / n as f32;
        for i in 0..n {
            if let Some((k, anchor)) = start {
                if i == k {
                    if let Some(sound) = self.next.take() {
                        if let Some(v) = self.now.take() {
                            self.fade_out(v, trash);
                        }
                        if sound.frames() == 0 {
                            trash(sound);
                        } else {
                            // At full level from its first frame: hits stay sharp.
                            self.now = Some(Voice {
                                sound,
                                at: 0.0,
                                anchor,
                                gain: 1.0,
                                slope: 0.0,
                            });
                        }
                    }
                }
            }
            self.level += slope;
            let (mut l, mut r) = (0.0, 0.0);
            for slot in [&mut self.now, &mut self.old] {
                let Some(v) = slot else { continue };
                let round = if v.sound.once {
                    f64::INFINITY
                } else {
                    v.round()
                };
                match v.next(round) {
                    Some((a, b)) => {
                        l += a;
                        r += b;
                    }
                    None => {
                        if let Some(v) = slot.take() {
                            trash(v.sound);
                        }
                    }
                }
            }
            match &mut right {
                Some(right) => {
                    left[i] += l * self.level;
                    right[i] += r * self.level;
                }
                None => left[i] += 0.5 * (l + r) * self.level,
            }
        }
        self.level = level;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 4 beats of 100 frames; every frame holds its own number.
    const PLACE: Place = Place {
        song: None,
        bar: 0.0,
        next_bar: 0.0,
    };

    /// `song` in a song of bars `bar` frames long.
    fn at(song: Option<i64>, bar: f64) -> Place {
        let bars = song.unwrap_or(0) as f64 / bar;
        Place {
            song,
            bar: bars.floor() * bar,
            next_bar: bars.ceil() * bar,
        }
    }

    fn counting(beats: u32) -> Arc<Sound> {
        Arc::new(Sound {
            channels: vec![(0..beats * 100).map(|i| i as f32 + 1.0).collect()],
            once: false,
            beats: Some(beats),
            beat: 100.0,
        })
    }

    /// Render `n` frames in blocks of `block`, the song at `song` if playing.
    fn run(p: &mut Player, song: Option<i64>, n: usize, block: usize) -> Vec<f32> {
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        let mut at = 0;
        while at < n {
            let end = (at + block).min(n);
            let place = super::tests::at(song.map(|s| s + at as i64), 400.0);
            p.render(
                &mut l[at..end],
                Some(&mut r[at..end]),
                place,
                1.0,
                &mut |_| {},
            );
            at = end;
        }
        assert_eq!(l, r);
        l
    }

    fn started() -> Player {
        Player {
            level: 1.0,
            ..Player::default()
        }
    }

    #[test]
    fn a_loop_starts_on_the_next_bar_and_stays_in_step_with_the_song() {
        for block in [1, 7, 64, 512] {
            let mut p = started();
            run(&mut p, Some(130), 20, block);
            p.play(counting(8), &mut |_| {});
            // The song is at 150; the next bar is at 400.
            let out = run(&mut p, Some(150), 2_000, block);
            for (i, v) in out.iter().enumerate() {
                let song = 150 + i as i64;
                let want = if song < 400 {
                    0.0
                } else {
                    ((song - 400) % 800) as f32 + 1.0
                };
                assert_eq!(*v, want, "block {block}, song frame {song}");
            }
            assert_eq!(p.state(), State::Playing);
        }
    }

    #[test]
    fn the_very_first_hit_is_at_full_level() {
        let mut p = Player::default();
        p.play(counting(4), &mut |_| {});
        assert_eq!(run(&mut p, None, 2, 2), [1.0, 2.0]);
    }

    #[test]
    fn a_loop_asked_for_exactly_on_a_bar_starts_there() {
        let mut p = started();
        p.play(counting(4), &mut |_| {});
        assert_eq!(run(&mut p, Some(800), 3, 3), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn beats_that_are_not_whole_frames_never_drift() {
        // 128.9 frames to a beat: an hour later it's still on the beat.
        let s = Arc::new(Sound {
            channels: vec![(0..516).map(|i| i as f32).collect()],
            once: false,
            beats: Some(4),
            beat: 128.9,
        });
        let mut p = started();
        p.play(s, &mut |_| {});
        // The song's first blocks, then an hour on.
        let mut song = 0i64;
        let mut out = [0.0f32; 512];
        for i in 0..200 {
            out = [0.0; 512];
            if i == 100 {
                song = 172_800_000;
            }
            let place = at(Some(song), 515.6);
            p.render(&mut out, None, place, 1.0, &mut |_| {});
            song += 512;
        }
        let first = (song - 512) as f64;
        for (i, v) in out.iter().enumerate() {
            let want = (first + i as f64).rem_euclid(515.6).floor();
            assert!(
                (f64::from(*v) - want).abs() <= 1.0,
                "frame {i}: {v}, not {want}"
            );
        }
    }

    #[test]
    fn stopped_it_starts_at_once_and_falls_in_when_the_song_plays() {
        let mut p = started();
        p.play(counting(8), &mut |_| {});
        let out = run(&mut p, None, 1_000, 64);
        assert_eq!((out[0], out[799], out[800]), (1.0, 800.0, 1.0));
        // Play from the middle of a bar: after a short fade it's on the beat.
        let out = run(&mut p, Some(450), 1_000, 64);
        assert_eq!(out[300], (450 + 300 - 400) as f32 + 1.0);
        // And stopping the song leaves it running.
        assert!(run(&mut p, None, 100, 64).iter().all(|v| *v > 0.0));
    }

    #[test]
    fn a_jump_keeps_it_on_the_beat() {
        let mut p = started();
        p.play(counting(4), &mut |_| {});
        run(&mut p, Some(0), 512, 64);
        let out = run(&mut p, Some(4_050), 512, 64);
        assert_eq!(out[400], ((4_050 + 400) % 400) as f32 + 1.0);
        // To before it started, too.
        let out = run(&mut p, Some(10), 512, 64);
        assert_eq!(out[300], 311.0);
    }

    #[test]
    fn a_new_loop_takes_over_on_the_bar_and_the_old_one_plays_until_then() {
        let mut p = started();
        p.play(counting(4), &mut |_| {});
        run(&mut p, Some(0), 100, 50);
        let tens = Arc::new(Sound {
            channels: vec![vec![10_000.0; 400]],
            once: false,
            beats: Some(4),
            beat: 100.0,
        });
        p.play(tens, &mut |_| {});
        assert_eq!(p.state(), State::Waiting);
        let out = run(&mut p, Some(100), 1_000, 50);
        assert_eq!(out[299], 400.0, "the old one's last frame");
        assert!(out[300] >= 10_000.0, "the new one's first, at full level");
        assert_eq!(out[900], 10_000.0);
    }

    #[test]
    fn a_one_shot_plays_at_once_and_only_once() {
        let mut p = started();
        let hit = Arc::new(Sound {
            channels: vec![vec![1.0; 50], vec![1.0; 50]],
            once: true,
            beats: None,
            beat: 100.0,
        });
        let mut freed = Vec::new();
        p.play(hit, &mut |_| {});
        let (mut l, mut r) = ([0.0; 100], [0.0; 100]);
        let place = at(Some(33), 400.0);
        p.render(&mut l, Some(&mut r), place, 1.0, &mut |s| freed.push(s));
        assert_eq!(l.iter().sum::<f32>(), 50.0);
        assert_eq!((l[0], l[49], l[50]), (1.0, 1.0, 0.0));
        assert_eq!(p.state(), State::Idle);
        assert_eq!(freed.len(), 1, "handed back to be freed elsewhere");
    }

    #[test]
    fn stopping_fades_and_hands_every_sound_back() {
        let sounds: Vec<Arc<Sound>> = (0..5).map(|_| counting(4)).collect();
        let mut back = 0;
        let mut p = started();
        for s in &sounds {
            p.play(s.clone(), &mut |_| back += 1);
            let mut l = [0.0; 64];
            p.render(&mut l, None, PLACE, 1.0, &mut |_| back += 1);
        }
        p.stop(&mut |_| back += 1);
        let mut l = [0.0; 512];
        p.render(&mut l, None, PLACE, 1.0, &mut |_| back += 1);
        assert!(l[0] > 0.0 && l[511] == 0.0);
        assert_eq!(p.state(), State::Idle);
        assert_eq!(back, 5);
        assert!(sounds
            .iter()
            .all(|s| Arc::strong_count(s) == 1 || back == 5));
    }

    #[test]
    fn nonsense_makes_silence_not_trouble() {
        let mut p = started();
        for (sound, once) in [
            (vec![], false),
            (vec![vec![]], true),
            (vec![vec![1.0], vec![]], false),
        ] {
            p.play(
                Arc::new(Sound {
                    channels: sound,
                    once,
                    beats: Some(0),
                    beat: 0.0,
                }),
                &mut |_| {},
            );
            for song in [None, Some(i64::MIN), Some(i64::MAX), Some(-5)] {
                for beat in [f64::NAN, 0.0, -1.0, f64::INFINITY, 1e300] {
                    let place = Place {
                        song,
                        bar: beat,
                        next_bar: beat,
                    };
                    let mut l = [0.0; 33];
                    p.render(&mut l, None, place, f32::NAN, &mut |_| {});
                    assert!(l.iter().all(|v| v.is_finite()));
                }
            }
        }
        p.render(&mut [], None, PLACE, 1.0, &mut |_| {});
    }
}
