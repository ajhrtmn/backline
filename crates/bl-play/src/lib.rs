//! What is played of a song (M6b piece 2): the rules between the song and
//! whatever engine plays it. Which clip is heard where, with which fades and
//! crossfades; which lanes and modulators move what; where every track, send
//! and bus leads. [`song_from`] works it out as an [`EngineSong`], sharing
//! what the song before it had, and [`plan`] lists the steps from one to the
//! next (ADR-0010).
//!
//! No engine, file, screen or clock is in here, so all of it is tested
//! without one, and it builds for the web. Stretched sounds come through a
//! port ([`copies::Copies`]). The desktop's engine hears of all this through
//! `bl-bridge`, which only puts it in C++'s words.

mod blame;
mod clips;
pub mod copies;
mod dress;
mod flat;
mod lanes;
mod loops;
mod modulation;
mod patching;
mod plugins;
pub mod silence;
mod song;
mod steps;
mod take;
mod time;
mod tree;
mod types;
mod ways;

pub use clips::engine_clips;
pub use flat::{engine_clip, flatten, settings_of, song_from, source_clips, Flat, Listening};
pub use lanes::{
    fx_and_setting, fx_setting, lines, named, place_of, played, same_lanes, Place, Played, RowLanes,
};
pub use plugins::{catalogue_settings, run_by, spec_of};
pub use song::{ClipSource, EngineSong};
pub use steps::{inserts_of, plan};
pub use take::during_take;
pub use time::{beats_at, ON_THE_LINE};
pub use types::*;
pub use ways::Way;
