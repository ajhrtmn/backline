//! Backline's web GUI. The whole page is one canvas drawn with egui over the
//! shared core (bl-web); every click and drag runs a command, so it is logged,
//! undoable and the same thing the CLI and desktop app would do.
//!
//! Layout: transport bar on top, the Tracks or Mixer view in the middle, the
//! command bar at the bottom. Design rules: docs/design/backline-rules.md.

pub mod app;
pub mod auto_lanes;
pub mod browser;
pub mod budget;
pub mod cap;
pub mod clicks;
pub mod compared;
pub mod edit;
mod explain;
pub mod fader;
mod fades;
mod fold;
pub mod header;
mod heights;
pub mod keys;
pub mod knob;
pub mod law;
pub mod live;
pub mod look;
pub mod meter;
pub mod midi;
mod order;
pub mod pads;
pub mod palette;
mod ranges;
pub mod roll;
mod scissors;
pub mod take_lanes;
pub mod taking;
pub use bl_dsp::taper;
mod section_row;
pub mod sight;
mod tempo_row;
pub mod theme;
mod toggle;
pub mod transport;
pub mod usage;
pub mod waves;
mod zoom;

pub use app::App;

/// Counts what each test holds, for the leak checks.
#[cfg(test)]
mod held;
#[cfg(test)]
#[global_allocator]
static MEMORY: held::Counted = held::Counted;

#[cfg(target_arch = "wasm32")]
mod web;
