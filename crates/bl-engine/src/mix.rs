//! A song made ready to play: what a block takes, step by step, and all the
//! memory for it. `maker.rs` makes it; here it's played. Nothing in here
//! allocates, locks or waits, and every number in a step was checked when it
//! was made.
//!
//! It's in one part, or in several that can be played at the same time, on
//! as many cores. Each has everything it changes to itself, and gives what
//! it leads into another part to that one as a sum.

use crate::buffer::{two, Buffer, BLOCK};
use crate::clips::StripClips;
use crate::delay::Delay;
use crate::sound::Shelf;
use bl_dsp::automation::LaneSet;
use bl_dsp::slot::{Set, Slot};
use bl_dsp::{GainMatch, GainStage, StripGains};
use bl_model::TempoMap;
use std::collections::HashMap;
use std::sync::Arc;

/// The most blocks a part plays in one go.
pub(crate) const STRETCH: usize = 32;

/// One thing a block does. Numbers are places in the lists of a [`Part`];
/// `late` is how far behind the song the sound is there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Step {
    /// A buffer begins, quiet.
    Start(u32),
    /// Add a strip's clips.
    Clips {
        strip: u32,
        to: u32,
    },
    /// Hold a buffer's sound back.
    Wait {
        delay: u32,
        buffer: u32,
    },
    /// Through a plugin, that may listen to another buffer.
    Slot {
        slot: u32,
        buffer: u32,
        key: Option<u32>,
        late: i64,
    },
    Mono(u32),
    /// A fader, a pan and a mute.
    Gain {
        stage: u32,
        buffer: u32,
        late: i64,
    },
    /// A part of it goes into another buffer as well.
    Send {
        stage: u32,
        from: u32,
        to: u32,
        delay: Option<u32>,
        late: i64,
    },
    /// All of it goes into another buffer.
    Add {
        from: u32,
        to: u32,
        delay: Option<u32>,
    },
    /// What an earlier part left for this one goes into a buffer.
    Take {
        part: u32,
        left: u32,
        to: u32,
    },
    /// A buffer is what this part leaves for another, or for whoever
    /// listens.
    Leave {
        from: u32,
        left: u32,
    },
}

/// A plugin and how it's set.
pub(crate) struct Fitted {
    /// None until it's taken over from the mix before.
    pub slot: Option<Box<Slot>>,
    /// For one that's taken over and couldn't match so far.
    pub matcher: Option<Box<GainMatch>>,
    /// Its settings, and its blend last.
    pub knobs: Box<[f32]>,
    pub lanes: LaneSet,
    pub bypass: bool,
    pub gain_match: bool,
    pub delta: bool,
    /// It hasn't been told of these settings yet.
    pub news: bool,
    /// It hasn't played yet: it begins at its settings, and doesn't glide
    /// there from its defaults.
    pub fresh: bool,
}

/// A fader, or the level of a send.
pub(crate) struct Stage {
    /// None until it's taken over from the mix before.
    pub stage: Option<Box<GainStage>>,
    pub gains: StripGains,
    /// It isn't what it was: glide there.
    pub changed: bool,
}

/// What a mix plays, for whoever brings the sound: it's shared with them.
#[derive(Debug, Default)]
pub struct Score {
    /// Every strip with clips, and how late it reads them.
    pub(crate) strips: Vec<(Arc<StripClips>, i64)>,
    pub(crate) names: HashMap<u32, Arc<str>>,
}

/// A place in one of a part's lists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Place {
    pub part: u32,
    pub at: u32,
}

/// What goes on in this mix as it was in the one before: its place there,
/// and here.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    pub slots: Vec<(Place, Place)>,
    pub stages: Vec<(Place, Place)>,
    pub delays: Vec<(Place, Place)>,
    pub sounds: Vec<u32>,
}

/// What a part leaves for others, one sum after the other, block by block.
pub(crate) type Left = Vec<Box<[Buffer]>>;

/// Strips that are played one after the other, and all they take.
pub(crate) struct Part {
    pub steps: Vec<Step>,
    pub buffers: Box<[Buffer]>,
    pub slots: Vec<Fitted>,
    pub stages: Vec<Stage>,
    pub delays: Vec<Option<Delay>>,
    /// The strips with clips, and how late they read them.
    pub strips: Vec<(Arc<StripClips>, i64)>,
    /// Room to work in: a send's sound, and a clip's gains.
    pub scratch: Box<Buffer>,
    pub env: Box<[f32; BLOCK]>,
    /// Frames of sound that weren't there.
    pub late: u64,
}

/// See the module.
pub struct Mix {
    /// Whose it is, and how many that one made before it.
    pub(crate) maker: Arc<()>,
    pub(crate) number: u64,
    /// It goes on from the one before.
    pub(crate) goes_on: bool,
    pub(crate) parts: Vec<Part>,
    pub(crate) left: Vec<Left>,
    /// Where the master's sound is, in what's left.
    pub(crate) out: Place,
    /// How many of them can be played at the same time, round after round.
    pub(crate) rounds: Vec<usize>,
    pub(crate) shelf: Shelf,
    pub(crate) score: Arc<Score>,
    pub(crate) tempo: Arc<TempoMap>,
    pub(crate) kept: Kept,
    pub(crate) latency: usize,
    /// The sounds that aren't there, and the plugins we don't run.
    pub(crate) lacks: Vec<String>,
    pub(crate) passed: Vec<String>,
}

/// Does several things at the same time, if it can. The engine has no
/// threads of its own.
pub trait Crew {
    /// Do all of these. Comes back when they're done.
    fn all(&self, jobs: &mut [&mut (dyn FnMut() + Send)]);
}

/// Nobody but the one who asks: one thing after the other.
pub struct Alone;

impl Crew for Alone {
    fn all(&self, jobs: &mut [&mut (dyn FnMut() + Send)]) {
        jobs.iter_mut().for_each(|j| j());
    }
}

/// Where a part plays.
#[derive(Clone, Copy)]
pub(crate) struct Now {
    pub at: i64,
    pub rolls: bool,
    /// At most [`STRETCH`] blocks.
    pub frames: usize,
}

static SILENCE: [f32; BLOCK] = [0.0; BLOCK];

impl Mix {
    /// How far behind the song its sound is, in frames: what its plugins
    /// look ahead.
    pub fn latency(&self) -> usize {
        self.latency
    }

    /// What it plays, for a [`crate::Feeder`].
    pub fn score(&self) -> &Arc<Score> {
        &self.score
    }

    /// The sounds that aren't there: silent.
    pub fn lacks(&self) -> &[String] {
        &self.lacks
    }

    /// The kinds of plugins on it that this engine doesn't run: the sound
    /// goes past them.
    pub fn passed(&self) -> &[String] {
        &self.passed
    }

    /// Whether it can take the place of `old`: what it wants to go on with is
    /// where it thinks it is.
    pub(crate) fn follows(&self, old: &Mix) -> bool {
        let next = Arc::ptr_eq(&self.maker, &old.maker) && self.number == old.number + 1;
        next || !self.goes_on
    }

    /// Go on from `old`, the mix this one was made after: its plugins,
    /// faders, delays and sound. The audio path, between two blocks.
    pub(crate) fn go_on_from(&mut self, old: &mut Mix) {
        let (was, is) = (&mut old.parts, &mut self.parts);
        for &(a, b) in &self.kept.slots {
            let was = &mut was[a.part as usize].slots[a.at as usize];
            let is = &mut is[b.part as usize].slots[b.at as usize];
            is.slot = was.slot.take();
            is.fresh |= was.fresh;
            if let Some(s) = &mut is.slot {
                s.match_with(&mut is.matcher);
            }
        }
        for &(a, b) in &self.kept.stages {
            let was = &mut was[a.part as usize].stages[a.at as usize];
            let is = &mut is[b.part as usize].stages[b.at as usize];
            is.stage = was.stage.take();
            is.changed |= was.changed;
        }
        for &(a, b) in &self.kept.delays {
            let was = was[a.part as usize].delays[a.at as usize].take();
            is[b.part as usize].delays[b.at as usize] = was;
        }
        for &sound in &self.kept.sounds {
            self.shelf
                .take(sound as usize, &mut old.shelf, sound as usize);
        }
    }

    /// Play a stretch, part after part. The audio path.
    pub(crate) fn play(&mut self, now: Now) {
        for (k, part) in self.parts.iter_mut().enumerate() {
            let (done, left) = self.left.split_at_mut(k);
            part.play(done, &mut left[0], &self.shelf, &self.tempo, now);
        }
    }

    /// The same, with as many parts at once as the crew can. It may ask for
    /// memory: not for the audio path.
    pub(crate) fn play_together(&mut self, now: Now, crew: &dyn Crew) {
        let (shelf, tempo) = (&self.shelf, &self.tempo);
        let mut first = 0;
        for &many in &self.rounds {
            let (done, left) = self.left.split_at_mut(first);
            let done = &*done;
            let parts = self.parts[first..first + many].iter_mut().zip(left);
            let mut jobs: Vec<_> = parts
                .map(|(p, left)| move || p.play(done, left, shelf, tempo, now))
                .collect();
            if let [only] = &mut jobs[..] {
                only();
            } else {
                let mut jobs: Vec<&mut (dyn FnMut() + Send)> =
                    jobs.iter_mut().map(|j| j as _).collect();
                crew.all(&mut jobs);
            }
            first += many;
        }
    }

    /// What was played last: the block at `k`.
    pub(crate) fn heard(&self, k: usize) -> Option<&Buffer> {
        let left = self.left.get(self.out.part as usize)?;
        left.get(self.out.at as usize)?.get(k)
    }

    /// Frames of sound that weren't there, since it was asked last.
    pub(crate) fn take_late(&mut self) -> u64 {
        let late = self.parts.iter_mut().map(|p| std::mem::take(&mut p.late));
        late.sum()
    }
}

impl Part {
    /// Play a stretch into what it leaves. `done` is what the parts before it
    /// have left of it.
    fn play(&mut self, done: &[Left], left: &mut Left, shelf: &Shelf, tempo: &TempoMap, now: Now) {
        let blocks = now.frames.div_ceil(BLOCK).min(STRETCH);
        for k in 0..blocks {
            let from = k * BLOCK;
            let at = if now.rolls {
                now.at + from as i64
            } else {
                now.at
            };
            let n = (now.frames - from).min(BLOCK);
            self.block((done, left), shelf, tempo, (k, at, now.rolls, n));
        }
    }

    fn block(
        &mut self,
        (done, own): (&[Left], &mut Left),
        shelf: &Shelf,
        tempo: &TempoMap,
        (k, at, rolls, n): (usize, i64, bool, usize),
    ) {
        let Part {
            steps,
            buffers,
            slots,
            stages,
            delays,
            strips,
            scratch,
            env,
            late: missing,
        } = self;
        for step in steps.iter() {
            match *step {
                Step::Start(b) => buffers[b as usize].quiet = true,
                Step::Clips { strip, to } => {
                    if rolls {
                        let (clips, behind) = &strips[strip as usize];
                        let to = &mut buffers[to as usize];
                        *missing += clips.play(shelf, at - behind, n, to, env);
                    }
                }
                Step::Wait { delay, buffer } => {
                    if let Some(d) = &mut delays[delay as usize] {
                        d.hold(&mut buffers[buffer as usize], n);
                    }
                }
                Step::Slot {
                    slot,
                    buffer,
                    key,
                    late,
                } => {
                    let fitted = &mut slots[slot as usize];
                    let beats = |s| bl_play::beats_at(tempo, s);
                    let (at, buffer) = (at - late, buffer as usize);
                    match key {
                        Some(k) => {
                            let (key, buffer) = two(buffers, k as usize, buffer);
                            let key = match key.quiet {
                                true => [&SILENCE[..n]; 2],
                                false => key.sides(n),
                            };
                            fitted.play(buffer, &key, at, rolls, n, &beats);
                        }
                        None => {
                            fitted.play(&mut buffers[buffer], &[], at, rolls, n, &beats);
                        }
                    }
                }
                Step::Mono(b) => mono(&mut buffers[b as usize], n),
                Step::Gain {
                    stage,
                    buffer,
                    late,
                } => {
                    let buffer = &mut buffers[buffer as usize];
                    stages[stage as usize].play(buffer, at - late, rolls, n);
                }
                Step::Send {
                    stage,
                    from,
                    to,
                    delay,
                    late,
                } => {
                    let (from, to) = two(buffers, from as usize, to as usize);
                    scratch.quiet = true;
                    scratch.add(from, n);
                    stages[stage as usize].play(scratch, at - late, rolls, n);
                    put(scratch, to, delay.map(|d| &mut delays[d as usize]), n);
                }
                Step::Add { from, to, delay } => {
                    let (from, to) = two(buffers, from as usize, to as usize);
                    put(from, to, delay.map(|d| &mut delays[d as usize]), n);
                }
                Step::Take { part, left, to } => {
                    let from = &done[part as usize][left as usize][k];
                    buffers[to as usize].add(from, n);
                }
                Step::Leave { from, left } => {
                    let to = &mut own[left as usize][k];
                    to.quiet = true;
                    to.add(&buffers[from as usize], n);
                }
            }
        }
    }
}

fn put(from: &Buffer, to: &mut Buffer, delay: Option<&mut Option<Delay>>, n: usize) {
    match delay {
        Some(Some(d)) => d.add(from, to, n),
        _ => to.add(from, n),
    }
}

fn mono(buffer: &mut Buffer, n: usize) {
    if buffer.quiet {
        return;
    }
    let [l, r] = buffer.open(n);
    for (l, r) in l.iter_mut().zip(r) {
        let m = 0.5 * (*l + *r);
        (*l, *r) = (m, m);
    }
}

impl Stage {
    fn play(&mut self, buffer: &mut Buffer, at: i64, rolls: bool, n: usize) {
        let Some(stage) = &mut self.stage else {
            return;
        };
        let changed = std::mem::replace(&mut self.changed, false);
        if buffer.quiet {
            // Nobody hears where it is: it's right from the next sound on.
            stage.reset();
            return;
        }
        let [l, r] = buffer.open(n);
        stage.process(&self.gains, at, rolls, changed, &mut [l, r]);
    }
}

impl Fitted {
    fn play(
        &mut self,
        buffer: &mut Buffer,
        key: &[&[f32]],
        at: i64,
        rolls: bool,
        n: usize,
        beats: &dyn Fn(f64) -> bl_dsp::Beats,
    ) {
        let Some(slot) = &mut self.slot else {
            return;
        };
        let news = std::mem::replace(&mut self.news, false);
        let knobs = &self.knobs;
        let set = Set {
            knob: &|i| knobs.get(i).copied().unwrap_or(0.0),
            moved: news,
            lanes: &self.lanes,
            other_lanes: news,
            bypass: self.bypass,
            gain_match: self.gain_match,
            delta: self.delta,
            fresh: std::mem::replace(&mut self.fresh, false),
            at,
            rolls,
            beats,
        };
        let silent = buffer.quiet;
        let [l, r] = buffer.open(n);
        slot.process(&set, &mut [l, r], key);
        // Silence in and nothing out: what comes after has nothing to do.
        if silent && buffer.is_silent(n) {
            buffer.quiet = true;
        }
    }
}
