//! Our own engine (ADR-0018): plays a song into a buffer. It's Backline's in
//! the browser, and as its pieces prove themselves the desktop's too.
//!
//! What is played of a song `bl-play` has worked out. A [`Maker`] makes that
//! ready: a [`Mix`], with every step of a block and all the memory it takes.
//! An [`Engine`] plays it, on a thread with a deadline. Sound comes in
//! pieces, through a port ([`Sounds`]); a [`Feeder`] says which are due.
//! [`Render`] does all of it for a song from start to end.
//!
//! No files, threads, clocks or browser in here.

mod buffer;
mod clips;
mod delay;
mod engine;
mod fades;
mod feed;
mod maker;
mod mix;
mod render;
mod route;
mod sound;
mod trap;

pub use buffer::BLOCK;
pub use engine::Engine;
pub use feed::{Feed, Feeder};
pub use maker::Maker;
pub use mix::{Alone, Crew, Mix, Score};
pub use render::Render;
pub use sound::{Piece, Sounds, Which, PIECE};
pub use trap::Trap;
