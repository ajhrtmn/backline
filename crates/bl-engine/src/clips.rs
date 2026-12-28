//! A strip's clips: which of them sound at a place in the song, what they
//! read there, and how loud.

use crate::buffer::{Buffer, BLOCK};
use crate::fades::Moves;
use crate::sound::{Found, Shelf, Which, FARTHEST, PIECE};
use bl_play::EngineClip;
use std::ops::Range;
use std::sync::Arc;

/// What the audio path looks at first, in the order the clips start.
#[derive(Debug)]
struct Plays {
    start: i64,
    end: i64,
    /// The latest end of this clip and all those before it.
    until: i64,
    offset: i64,
    loop_start: i64,
    /// 0: it plays once.
    loop_length: i64,
    sound: u32,
    /// How many pieces that sound has.
    pieces: u32,
    gain: f32,
    /// Its place in `source`, where its fades and gain line are.
    clip: u32,
    moves: bool,
}

/// The clips of one strip, ready to be played.
#[derive(Debug)]
pub(crate) struct StripClips {
    source: Arc<[EngineClip]>,
    plays: Box<[Plays]>,
    /// Some of its sounds aren't there.
    pub lacks: bool,
}

impl Plays {
    /// Where in its sound the clip's frame `into` is, and for how many
    /// frames it goes straight on from there.
    fn place(&self, into: i64) -> (i64, i64) {
        let at = self.offset.saturating_add(into);
        if self.loop_length == 0 {
            return (at, i64::MAX);
        }
        let at = at.rem_euclid(self.loop_length);
        (self.loop_start + at, self.loop_length - at)
    }
}

/// A place or a length no song gets to is the farthest there is, so that
/// sums with it stay sums.
fn near(x: i64) -> i64 {
    x.clamp(-FARTHEST, FARTHEST)
}

impl StripClips {
    /// `sound` gives a sound's number in the mix and how many frames it has,
    /// or none if it isn't there.
    pub fn new(
        source: &Arc<[EngineClip]>,
        mut sound: impl FnMut(&str) -> Option<(u32, u64)>,
    ) -> StripClips {
        let mut lacks = false;
        let audio = |c: &&EngineClip| !c.asset.is_empty() && c.length > 0;
        let mut plays: Vec<Plays> = Vec::with_capacity(source.len());
        for (k, c) in source.iter().enumerate().filter(|(_, c)| audio(c)) {
            let Some((number, frames)) = sound(&c.asset) else {
                lacks = true;
                continue;
            };
            // Round and round one frame is no sound.
            if c.loop_length == 1 {
                continue;
            }
            let gain = (10.0f64).powf(c.gain_db / 20.0) as f32;
            plays.push(Plays {
                start: near(c.start),
                end: near(near(c.start) + near(c.length)),
                until: 0,
                offset: near(c.offset).max(0),
                loop_start: near(c.loop_start).max(0),
                loop_length: near(c.loop_length).max(0),
                sound: number,
                pieces: u32::try_from(frames.div_ceil(PIECE as u64)).unwrap_or(u32::MAX),
                // The model allows 48 dB; more than that is a damaged song.
                gain: if gain.is_finite() { gain.min(1e3) } else { 0.0 },
                clip: k as u32,
                moves: Moves::of(c).is_some(),
            });
        }
        plays.sort_by_key(|p| p.start);
        let mut until = i64::MIN;
        for p in &mut plays {
            until = until.max(p.end);
            p.until = until;
        }
        StripClips {
            source: source.clone(),
            plays: plays.into(),
            lacks,
        }
    }

    /// Whether these are the ones made from `source`.
    pub fn are_of(&self, source: &Arc<[EngineClip]>) -> bool {
        Arc::ptr_eq(&self.source, source)
    }

    pub fn is_empty(&self) -> bool {
        self.plays.is_empty()
    }

    /// The sounds they read, by number, some of them more than once.
    pub fn sounds(&self) -> impl Iterator<Item = u32> + '_ {
        self.plays.iter().map(|p| p.sound)
    }

    /// Those that sound between two places in the song.
    fn between(&self, from: i64, to: i64) -> impl Iterator<Item = &Plays> {
        let first = self.plays.partition_point(|p| p.until <= from);
        self.plays[first..]
            .iter()
            .take_while(move |p| p.start < to)
            .filter(move |p| p.end > from)
    }

    /// Add `n` frames of the song from `at` on to `out`. `env` is room to
    /// work in. Gives how many frames should have sounded and weren't there.
    /// Audio path.
    pub fn play(
        &self,
        shelf: &Shelf,
        at: i64,
        n: usize,
        out: &mut Buffer,
        env: &mut [f32; BLOCK],
    ) -> u64 {
        let mut late = 0;
        for p in self.between(at, at.saturating_add(n as i64)) {
            let from = (p.start - at).max(0) as usize;
            let to = (p.end - at).min(n as i64) as usize;
            let into = at + from as i64 - p.start;
            let env = &mut env[..to - from];
            let mut moving = false;
            if p.moves {
                let c = &self.source[p.clip as usize];
                env.fill(p.gain);
                moving = Moves::of(c).is_some_and(|m| m.put(c, into, env));
            }
            let mut done = 0;
            while done < env.len() {
                let (place, straight) = p.place(into + done as i64);
                let most = straight.min((env.len() - done) as i64) as usize;
                let (found, frames) = shelf.read(p.sound as usize, place, most);
                match found {
                    Found::Sound(sides) => {
                        for (out, x) in out.open(n).into_iter().zip(sides) {
                            let out = out[from + done..to].iter_mut().zip(x);
                            if moving {
                                out.zip(&env[done..]).for_each(|((o, x), g)| *o += x * g);
                            } else {
                                out.for_each(|(o, x)| *o += x * p.gain);
                            }
                        }
                    }
                    Found::Nothing => {}
                    Found::Late => late += frames as u64,
                }
                done += frames;
            }
        }
        late
    }

    /// The pieces of sound it takes to play from one place to another. The
    /// same one may come more than once.
    pub fn needs(&self, from: i64, to: i64, mut each: impl FnMut(Which)) {
        for p in self.between(from, to) {
            let a = from.max(p.start) - p.start;
            let frames = to.min(p.end) - p.start - a;
            let mut stretch = |r: Range<i64>| {
                let first = (r.start.max(0) / PIECE as i64).min(i64::from(p.pieces));
                let end = (r.end.max(0) as u64).div_ceil(PIECE as u64);
                let end = end.min(u64::from(p.pieces)) as u32;
                (first as u32..end).for_each(|piece| {
                    each(Which {
                        sound: p.sound,
                        piece,
                    })
                });
            };
            let (at, straight) = p.place(a);
            if frames <= straight {
                stretch(at..at.saturating_add(frames));
            } else {
                // Round the loop, all of it at most.
                stretch(at..at + straight);
                let rest = (frames - straight).min(p.loop_length);
                stretch(p.loop_start..p.loop_start + rest);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::Piece;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    fn clip(start: i64, length: i64, offset: i64) -> EngineClip {
        bl_play::engine_clip(&bl_model::Clip {
            asset: "a".into(),
            start,
            length,
            offset,
            ..Default::default()
        })
    }

    /// The sound: every frame says where in it that is.
    const LONG: usize = 3 * PIECE + 1_000;
    fn says(at: i64) -> f32 {
        if (0..LONG as i64).contains(&at) {
            1.0 + at as f32
        } else {
            0.0
        }
    }

    fn shelf(only: impl Fn(u32) -> bool) -> Shelf {
        let mut s = Shelf::new([LONG as u64].into_iter());
        for piece in (0..4).filter(|p| only(*p)) {
            let from = piece as usize * PIECE;
            let left = (from..LONG.min(from + PIECE)).map(|i| says(i as i64));
            let piece_of = Piece::new(left.collect(), None);
            s.put(Which { sound: 0, piece }, Some(piece_of));
        }
        s
    }

    fn strip(clips: Vec<EngineClip>) -> StripClips {
        StripClips::new(&clips.into(), |name| {
            (name == "a").then_some((0, LONG as u64))
        })
    }

    fn heard(s: &StripClips, shelf: &Shelf, from: i64, to: i64, block: usize) -> (Vec<f32>, u64) {
        let (mut all, mut late, mut at) = (Vec::new(), 0, from);
        while at < to {
            let n = block.min((to - at) as usize);
            let mut out = Buffer::new();
            late += s.play(shelf, at, n, &mut out, &mut [0.0; BLOCK]);
            all.extend_from_slice(out.open(n)[1]);
            at += n as i64;
        }
        (all, late)
    }

    /// What the model says is read at a place of an engine clip.
    fn read(c: &EngineClip, at: i64) -> f32 {
        let into = at - c.start;
        if !(0..c.length).contains(&into) {
            return 0.0;
        }
        says(match c.loop_length {
            0 => c.offset + into,
            l => c.loop_start + (c.offset + into) % l,
        })
    }

    #[test]
    fn clips_that_lie_over_each_other_add_up_and_a_missing_sound_is_silent() {
        let mut gone = clip(0, 900, 0);
        gone.asset = "b".into();
        let mut loud = clip(100, 400, 7);
        loud.gain_db = 20.0 * 2f64.log10();
        let s = strip(vec![loud, gone, clip(0, 1_000, 0), clip(300, 10, 50)]);
        assert!(s.lacks && !s.is_empty());
        let (x, late) = heard(&s, &shelf(|_| true), 0, 1_100, 512);
        assert_eq!((x[50], x[999], x[1_000], late), (51.0, 1_000.0, 0.0, 0));
        assert!((x[100] - (101.0 + 2.0 * 8.0)).abs() < 1e-3);
        assert!((x[305] - (306.0 + 2.0 * 213.0 + 56.0)).abs() < 1e-3);
    }

    #[test]
    fn a_piece_that_is_not_there_is_silence_of_that_length_and_counted() {
        let s = strip(vec![clip(0, LONG as i64 + 500, 0)]);
        let (x, late) = heard(&s, &shelf(|p| p != 1), 0, LONG as i64 + 500, 300);
        assert_eq!(late, PIECE as u64);
        for (i, x) in x.iter().enumerate() {
            let there = i / PIECE != 1;
            assert_eq!(*x, if there { says(i as i64) } else { 0.0 }, "at {i}");
        }
    }

    proptest! {
        /// Whatever a damaged song says of a clip, it plays something or
        /// nothing, and what comes out is a number.
        #[test]
        fn a_clip_with_absurd_numbers_does_no_harm(
            n in prop::collection::vec(prop_oneof![
                Just(i64::MIN), Just(i64::MAX), Just(-1), Just(0), Just(1), -90_000i64..90_000,
            ], 9),
            gain in prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(1e300), -60.0f64..48.0],
            at in prop_oneof![Just(-(1i64 << 58)), Just((1i64 << 58) - 600), -90_000i64..90_000],
        ) {
            let mut c = clip(n[0], n[1], n[2]);
            (c.loop_start, c.loop_length) = (n[3], n[4]);
            (c.fade_in, c.fade_out) = (n[5], n[6]);
            (c.gain_line, c.gain_line_step, c.gain_line_origin) = (vec![1.0, 0.5], n[7], n[8]);
            c.gain_db = gain;
            let s = strip(vec![c, clip(at, 100, 0)]);
            let shelf = shelf(|_| true);
            for n in [1, BLOCK] {
                let mut out = Buffer::new();
                s.play(&shelf, at, n, &mut out, &mut [0.0; BLOCK]);
                prop_assert!(out.open(n).iter().all(|s| s.iter().all(|x| x.is_finite())));
                let mut pieces = 0;
                s.needs(at, at + n as i64, |_| pieces += 1);
                prop_assert!(pieces <= 20, "{}", pieces);
            }
        }

        /// Any clips, looped or not, at any block size: every frame is the
        /// one the model says, and the pieces asked for are the ones read.
        #[test]
        fn every_frame_is_read_from_its_own_place(
            all in prop::collection::vec(
                (0i64..90_000, 1i64..60_000, 0i64..60_000, prop::option::of((0i64..50_000, 2i64..40_000))),
                1..6,
            ),
            from in 0i64..80_000,
            block in 1usize..=BLOCK,
        ) {
            let clips: Vec<EngineClip> = all.iter().map(|&(start, length, offset, r)| {
                let mut c = clip(start, length, offset);
                if let Some((at, long)) = r {
                    (c.loop_start, c.loop_length, c.offset) = (at, long, offset % long);
                }
                c
            }).collect();
            let s = strip(clips.clone());
            let mut needed = BTreeSet::new();
            s.needs(from, from + 9_000, |w| { needed.insert(w.piece); });
            let shelf = shelf(|p| needed.contains(&p));
            let (x, late) = heard(&s, &shelf, from, from + 9_000, block);
            prop_assert_eq!(late, 0);
            for (i, x) in x.iter().enumerate() {
                let want: f32 = clips.iter().map(|c| read(c, from + i as i64)).sum();
                prop_assert!((x - want).abs() <= want * 1e-6, "at {}: {} not {}", i, x, want);
            }
        }
    }
}
