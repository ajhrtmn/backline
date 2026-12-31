//! The edit window's rules, with no drawing in them, so the web page, the
//! native window, the desktop app and the commands all edit the same way.
//!
//! | Module | What it decides |
//! |---|---|
//! | [`timeline`] | Where a sample is on screen, and zoom from a whole song to single samples |
//! | [`overview`] | A whole recording's outline, small enough to keep for every file |
//! | [`peaks`] | A stretch of samples at any zoom, in the same time at every zoom |
//! | [`grid`] | Bars, beats and note divisions from the tempo and meter; snapping |
//! | [`zones`] | What the smart tool does where the pointer is (fade, trim, gain, select, move) |
//! | [`modes`] | Slip, grid, shuffle and spot: an edit as a checked plan, applied as one undo step |
//! | [`keys`] | Three keymaps (Backline, editor-first, arranger-first) and single-key mode |
//! | [`timing`] | Quantize (with swing and strength), and seeded humanize, for notes |
//! | [`musical`] | Musical typing: the computer keyboard as a small piano that never sticks a note |
//! | [`capture`] | Capture: the last minute played, kept without recording, as notes |
//! | [`roll`] | The piano roll: ticks and pitches on screen, hit-testing, and the `note.*` command each gesture writes |
//! | [`step`] | Step input: a cursor in a MIDI clip, chords written a step at a time, rests and ties |
//! | [`lanes`] | Automation lanes: which setting each moves and its law, a lane made ready to draw and play, a drawn line thinned to points |
//! | [`writer`] | Whose hands are on what, in which mode, and what's written when |
//! | [`writing`] | What a hand did to a control while the song played, as points in its lane |
//! | [`sections`] | A section moved, copied, deleted or put in, with everything on the timeline |
//! | [`bring`] | A section, range, track or stack from another Alternate or Version into this song |
//! | [`pads`] | Chord pads: the song key's chords on eight pads, voiced as triads or sevenths |

pub mod bring;
pub mod capture;
pub mod following;
pub mod grid;
pub mod keys;
pub mod lanes;
pub mod modes;
pub mod musical;
pub mod note_take;
pub mod overview;
pub mod pads;
pub mod peaks;
pub mod roll;
pub mod ruler;
pub mod sections;
pub mod step;
pub mod timeline;
pub mod timing;
pub mod writer;
pub mod writing;
pub mod zones;

pub use grid::{Division, Grid};
pub use keys::{Action, Chord, Keymap, Preset};
pub use modes::{EditMode, Plan};
pub use peaks::Peaks;
pub use timeline::Timeline;
pub use zones::{Tool, Zone};
