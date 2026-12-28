//! A song's mix by our own engine (bl-engine), for the C++ tests that
//! compare it with Tracktion's (ADR-0018).

use crate::ffi::BridgeMix;
use crate::song::engine_song_blank;
use crate::{BridgeResult, Project};
use bl_engine::Render;
use bl_project::cores::Cores;
use bl_project::sounds::SongSounds;
use std::time::Instant;

impl Project {
    pub(crate) fn mix_by_ours(&self, block: u32) -> BridgeResult<BridgeMix> {
        let begun = Instant::now();
        let song = self.engine_song_kept(&engine_song_blank());
        let mut sounds = SongSounds::of(self.bundle()?);
        let mut render = match block {
            0 => Render::new(&song.core, &mut sounds),
            n => Render::in_blocks(&song.core, &mut sounds, n as usize),
        };
        let readying = begun.elapsed().as_secs_f64();
        let begun = Instant::now();
        let (mut left, mut right) = (Vec::new(), Vec::new());
        let cores = Cores::half();
        while let Some([l, r]) = render.next(&mut sounds, &cores)? {
            left.extend_from_slice(l);
            right.extend_from_slice(r);
        }
        Ok(BridgeMix {
            left,
            right,
            late: render.engine().late(),
            missing: render.engine().mix().lacks().len() as u32,
            readying,
            playing: begun.elapsed().as_secs_f64(),
        })
    }
}
