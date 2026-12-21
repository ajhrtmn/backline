//! What you set up once and use again (plan §2l, M5): a strip (inserts), a
//! patch (a track or a whole stack) or a song template, all in one readable
//! JSON format.
//!
//! - [`Template`] is the format; [`Template::read`] refuses what it can't
//!   understand with a sentence, and never trusts a number or a size.
//! - [`capture`] takes one from a song, [`apply`] puts one into a song.
//! - [`TemplateStore`] is the port to wherever they are kept (`bl-library`
//!   keeps files; [`MemoryStore`] is for the web page and tests).
//!
//! No audio, no clips and no notes are ever inside: only the setup.

pub mod apply;
pub mod capture;
mod format;
mod store;

pub use format::{Kind, ModulatorT, Plugin, Ref, SendT, SongT, Template, Track, MAX_BYTES};
pub use store::{Entry, MemoryStore, SaveError, TemplateStore};
