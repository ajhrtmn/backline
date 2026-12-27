//! Spike (M6b piece 1): can a browser play a song? Thrown away after ADR-0019.
//!
//! `engine` mixes 16 streamed tracks and two instruments, `clock` finds time
//! the device lost, `loopback` times a click through a microphone, `song` makes
//! something to play. `ffi` is the only file that knows it runs in a page.

pub mod clock;
pub mod engine;
pub mod ffi;
pub mod loopback;
pub mod song;
