//! Which pieces of sound a mix needs, and which it's done with, as the song
//! goes on. Off the audio path: whoever reads files asks this.

use crate::mix::Score;
use crate::sound::Which;
use std::collections::HashSet;
use std::sync::Arc;

/// Keeps track of what an engine holds.
#[derive(Default)]
pub struct Feeder {
    score: Arc<Score>,
    held: HashSet<Which>,
}

/// What's to come and what's to go.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Feed {
    /// The soonest first, with the name of the sound.
    pub come: Vec<(Which, Arc<str>)>,
    pub go: Vec<Which>,
}

impl Feeder {
    /// For the mix with this score. The sound it has in common with the one
    /// before is still there.
    pub fn follow(&mut self, score: &Arc<Score>) {
        self.held.retain(|w| score.names.contains_key(&w.sound));
        self.score = score.clone();
    }

    /// The song is about to be played from one place to another: what for it
    /// isn't there yet, and what's there and not for it. Taken as done.
    pub fn next(&mut self, from: i64, to: i64) -> Feed {
        let mut need: HashSet<Which> = HashSet::new();
        let mut come = Vec::new();
        for (clips, late) in &self.score.strips {
            clips.needs(from - late, to - late, |w| {
                if need.insert(w) && !self.held.contains(&w) {
                    come.extend(self.score.names.get(&w.sound).map(|n| (w, n.clone())));
                }
            });
        }
        let go: Vec<Which> = self.held.difference(&need).copied().collect();
        self.held = need;
        Feed { come, go }
    }

    /// One of them didn't come: ask for it again.
    pub fn failed(&mut self, which: Which) {
        self.held.remove(&which);
    }
}
