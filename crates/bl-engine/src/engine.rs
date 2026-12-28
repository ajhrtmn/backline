//! What sits where the sound comes out: a mix, a place in it, and whether it
//! rolls.

use crate::buffer::BLOCK;
use crate::mix::{Crew, Mix, Now, STRETCH};
use crate::sound::{Piece, Which, FARTHEST};
use crate::trap::on_the_audio_path;

/// Plays a [`Mix`]. All of it but [`Self::play_together`] can be called where
/// there's a deadline.
pub struct Engine {
    mix: Box<Mix>,
    at: i64,
    rolls: bool,
    late: u64,
}

impl Engine {
    /// Stopped, at the song's start. `mix` is its maker's first one.
    pub fn new(mix: Box<Mix>) -> Engine {
        Engine {
            mix,
            at: 0,
            rolls: false,
            late: 0,
        }
    }

    /// Play another mix from the next block on: the one its maker made after
    /// this one. What both have in common goes on. Gives back the old one,
    /// to be let go of off the audio thread; or this one, if it isn't the
    /// next and would play with half of its plugins.
    pub fn put(&mut self, mut next: Box<Mix>) -> Result<Box<Mix>, Box<Mix>> {
        if !next.follows(&self.mix) {
            return Err(next);
        }
        on_the_audio_path(|| {
            if next.goes_on {
                next.go_on_from(&mut self.mix);
            }
            std::mem::swap(&mut self.mix, &mut next);
        });
        Ok(next)
    }

    pub fn mix(&self) -> &Mix {
        &self.mix
    }

    /// Go on by itself, or stand still.
    pub fn roll(&mut self, on: bool) {
        self.rolls = on;
    }

    /// Go to a frame of the song.
    pub fn go_to(&mut self, at: i64) {
        self.at = at.clamp(-FARTHEST, FARTHEST);
    }

    /// The frame of the song the next block reads. What's heard then is as
    /// much earlier as the mix is late.
    pub fn at(&self) -> i64 {
        self.at
    }

    /// How many frames of sound weren't there when they were due, on all
    /// strips together.
    pub fn late(&self) -> u64 {
        self.late
    }

    /// How many bytes of sound it holds.
    pub fn held(&self) -> usize {
        self.mix.shelf.bytes()
    }

    /// Put a piece of sound in its place, or (none) take one out. Gives back
    /// what isn't needed, to be let go of off the audio thread.
    pub fn give(&mut self, which: Which, piece: Option<Piece>) -> Option<Piece> {
        on_the_audio_path(|| self.mix.shelf.put(which, piece))
    }

    /// The next block, of any size.
    pub fn play(&mut self, left: &mut [f32], right: &mut [f32]) {
        on_the_audio_path(|| self.stretches(left, right, Mix::play));
    }

    /// The same, on as many cores as the crew has. For a render: with a
    /// deadline, [`Self::play`].
    pub fn play_together(&mut self, left: &mut [f32], right: &mut [f32], crew: &dyn Crew) {
        self.stretches(left, right, |mix, now| mix.play_together(now, crew));
    }

    fn stretches(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        mut play: impl FnMut(&mut Mix, Now),
    ) {
        const MOST: usize = STRETCH * BLOCK;
        for (l, r) in left.chunks_mut(MOST).zip(right.chunks_mut(MOST)) {
            let frames = l.len().min(r.len());
            let now = Now {
                at: self.at,
                rolls: self.rolls,
                frames,
            };
            play(&mut self.mix, now);
            let blocks = l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK));
            for (k, (l, r)) in blocks.enumerate() {
                let n = l.len().min(r.len());
                match self.mix.heard(k).filter(|b| !b.quiet) {
                    Some(b) => {
                        for (to, from) in [l, r].into_iter().zip(b.sides(n)) {
                            for (to, x) in to.iter_mut().zip(from) {
                                *to = if x.is_finite() { *x } else { 0.0 };
                            }
                        }
                    }
                    None => {
                        l.fill(0.0);
                        r.fill(0.0);
                    }
                }
            }
            self.late += self.mix.take_late();
            if self.rolls {
                self.at = (self.at + frames as i64).min(FARTHEST);
            }
        }
    }
}
