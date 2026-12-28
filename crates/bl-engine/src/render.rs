//! A song from start to end, as fast as it goes: an export, a bounce, a
//! test. There's no deadline here, so sound is read when it's due.

use crate::buffer::BLOCK;
use crate::engine::Engine;
use crate::feed::Feeder;
use crate::maker::Maker;
use crate::mix::{Crew, STRETCH};
use crate::sound::{Sounds, PIECE};
use bl_play::EngineSong;

/// The most that sounds after the last clip, in seconds: reverbs and delays.
const TAIL: f64 = 20.0;
/// It ends earlier once it has been silent for this long.
const QUIET: f64 = 3.0;
/// What counts as silent.
const SILENCE: f32 = 1e-7;
/// So many parts of a song at once, if there are hands for it. Not as many
/// as this machine has: then a render would be another on another machine.
const SHARES: usize = 8;

/// See the module.
pub struct Render {
    engine: Engine,
    feeder: Feeder,
    out: [Box<[f32]>; 2],
    /// The song is fed up to here.
    fed: i64,
    /// Frames still to be left out: how late the mix is.
    skip: usize,
    /// Of the song, played and silent since.
    done: i64,
    quiet: i64,
    song_end: i64,
    tail: i64,
    silence: i64,
}

impl Render {
    pub fn new(song: &EngineSong, sounds: &mut dyn Sounds) -> Render {
        // Long enough to be worth it for whoever helps.
        Render::in_blocks(song, sounds, STRETCH * BLOCK)
    }

    /// `block` frames at a time.
    pub fn in_blocks(song: &EngineSong, sounds: &mut dyn Sounds, block: usize) -> Render {
        let mix = Maker::for_hands(SHARES).make(song, sounds);
        let ends = (0..song.rows().len()).flat_map(|r| song.clips_of(r));
        let rate = f64::from(song.rate());
        let block = block.max(1);
        let side = || vec![0.0; block].into_boxed_slice();
        let mut feeder = Feeder::default();
        feeder.follow(mix.score());
        let mut render = Render {
            skip: mix.latency(),
            engine: Engine::new(mix),
            feeder,
            out: [side(), side()],
            fed: i64::MIN,
            done: 0,
            quiet: 0,
            song_end: ends
                .map(|c| c.start.saturating_add(c.length))
                .max()
                .unwrap_or(0),
            tail: (TAIL * rate) as i64,
            silence: (QUIET * rate) as i64,
        };
        // A song that's over before it begins has nothing to settle for.
        if !render.is_over() {
            render.settle(rate);
        }
        render
    }

    /// Half a second for the plugins to settle, the first half of it
    /// standing still, as the desktop has it. What sounds by itself, a tone
    /// or a noise, is then where it is there too.
    fn settle(&mut self, rate: f64) {
        let blocks = (rate / 2.0) as usize / BLOCK + 1;
        let rolling = blocks / 2;
        self.engine.go_to(-((rolling * BLOCK) as i64));
        let (mut l, mut r) = ([0.0; BLOCK], [0.0; BLOCK]);
        for k in 0..blocks {
            self.engine.roll(k >= blocks - rolling);
            self.engine.play(&mut l, &mut r);
        }
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// The next stretch of the song, left and right; none after the last.
    /// An error if a sound can't be read.
    pub fn next(
        &mut self,
        sounds: &mut dyn Sounds,
        crew: &dyn Crew,
    ) -> Result<Option<[&[f32]; 2]>, String> {
        if self.is_over() {
            return Ok(None);
        }
        let mut from = self.out[0].len();
        while from >= self.out[0].len() {
            self.feed(sounds)?;
            let [l, r] = &mut self.out;
            self.engine.play_together(l, r, crew);
            from = self.skip.min(l.len());
            self.skip -= from;
        }
        // It ends with a block, however many are played at a time: an export
        // is as long as the desktop's.
        let mut to = from;
        while to < self.out[0].len() && !self.is_over() {
            let end = ((to / BLOCK + 1) * BLOCK).min(self.out[0].len());
            self.count(to, end);
            to = end;
        }
        Ok(Some([&self.out[0][from..to], &self.out[1][from..to]]))
    }

    /// So much after the last clip that there's nothing more to come.
    fn is_over(&self) -> bool {
        let past = self.done - self.song_end;
        self.song_end <= 0 || past >= self.tail || (past >= 0 && self.quiet >= self.silence)
    }

    /// These frames are played, and maybe silent.
    fn count(&mut self, from: usize, to: usize) {
        let loud = |i: &usize| self.out.iter().any(|side| side[*i].abs() > SILENCE);
        match (from..to).rev().find(loud) {
            Some(last) => self.quiet = (to - 1 - last) as i64,
            None => self.quiet += (to - from) as i64,
        }
        self.done += (to - from) as i64;
    }

    fn feed(&mut self, sounds: &mut dyn Sounds) -> Result<(), String> {
        let (from, to) = (
            self.engine.at(),
            self.engine.at() + self.out[0].len() as i64,
        );
        if to <= self.fed {
            return Ok(());
        }
        self.fed = to + PIECE as i64;
        let feed = self.feeder.next(from, self.fed);
        for which in feed.go {
            self.engine.give(which, None);
        }
        for (which, name) in feed.come {
            let at = u64::from(which.piece) * PIECE as u64;
            let piece = sounds.read(&name, at, PIECE)?;
            self.engine.give(which, Some(piece));
        }
        Ok(())
    }
}
