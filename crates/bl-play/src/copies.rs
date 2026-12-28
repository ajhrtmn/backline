//! The sounds a song plays that aren't simply recordings (ADR-0012): what
//! they're called, which are wanted, and the port through which they come.
//! Making and keeping them is somebody else's: `bl_project::copies` on a
//! computer.

use bl_model::{Clip, Course, Patch, Patches, Repeat, Sound};

/// Whoever makes stretched copies, as what's played sees them.
pub trait Copies: std::fmt::Debug + Send + Sync {
    /// Another number whenever there's something new to play.
    fn version(&self) -> u64;
    /// What there is of a sound.
    fn have(&self, id: &str) -> Have;
    /// Whether a patch's own file is there.
    fn has_patch(&self, p: &Patch) -> bool;
    /// The playhead, on the time of the song that's coming.
    fn playhead_at(&self) -> i64;
    /// Whether one of these is heard at the playhead and not there yet.
    fn waits(&self, ids: &mut dyn Iterator<Item = &str>) -> bool;
    /// Make these first. How many are still to come, or why one can't.
    fn hurry(&self, ids: &[&str]) -> Result<usize, String>;
}

/// Where a sound is heard: song samples `start..end`, from its own sample
/// `offset` on, or going round `repeat` of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Use {
    pub start: i64,
    pub end: i64,
    pub offset: i64,
    pub repeat: Repeat,
}

/// A sound the song plays that isn't simply a recording.
#[derive(Debug, Clone, PartialEq)]
pub struct Want {
    /// What the engine calls it: [`copy_id`].
    pub id: String,
    pub asset: String,
    pub sound: Sound,
    pub transpose: i8,
    /// Drawn over the recording before anything is done to it.
    pub patches: Patches,
    pub uses: Vec<Use>,
}

/// What there is of a sound to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Have {
    /// The good copy.
    Whole,
    /// Quick copies of these of its samples, in order.
    Pieces(Vec<(i64, i64)>),
}

/// Quick copies hold this much more at both ends, to fade one into the next.
pub fn quick_margin(rate: u32) -> i64 {
    i64::from(rate / 100).max(1)
}

/// Everything that decides how a sound turns out, but for its recording.
pub fn sound_key(
    h: &mut blake3::Hasher,
    sound: &Sound,
    transpose: i8,
    patches: &Patches,
    rate: u32,
) {
    let mut n = |v: u64| {
        h.update(&v.to_le_bytes());
    };
    n(u64::from(rate));
    n(transpose as u8 as u64);
    match sound {
        Sound::Recording => n(0),
        Sound::Even { speed, from, to } => {
            n(1);
            n(speed.to_bits());
            n(*from);
            n(*to);
        }
        // Not where in the song it starts: moved along with its tempo, it's
        // the same sound.
        Sound::Along(a) => {
            n(2);
            n(a.from as u64);
            n(a.repeat.from as u64);
            n(a.repeat.length as u64);
            for p in &a.points {
                n(p.0);
                n(p.1);
            }
        }
    }
    // Without any it's named as it was before there were patches.
    let (from, to) = sound.window();
    for (heard, p) in patches.heard_in(from, to) {
        for v in [heard.from, heard.to, p.from] {
            h.update(&v.to_le_bytes());
        }
        h.update(p.file.as_bytes());
    }
}

/// What's read for a clip, and the patches over it. Where a patched
/// recording goes round as it is, the engine can't be sent past the patches
/// piece by piece: its loop is copied with them in it, at its own speed.
pub fn heard(c: &Clip, course: &Course) -> (Course, Patches) {
    let mut course = course.clone();
    let (from, to) = match course.repeat {
        r if r.length > 0 && course.sound == Sound::Recording => (r.from, r.end()),
        _ => course.sound.window(),
    };
    let patches = c.patches.around(from, to);
    if !patches.is_empty() && course.sound == Sound::Recording && course.repeat.length > 0 {
        course.sound = Sound::Even {
            speed: 1.0,
            from: from.max(0) as u64,
            to: to.max(0) as u64,
        };
        course.offset -= from;
        course.repeat.from = 0;
    }
    (course, patches)
}

/// What the engine calls a stretch of a recording that's heard from a
/// patch's file.
pub fn patch_id(asset: &str, p: &Patch) -> String {
    format!("{asset}!{}+{}+{}", p.file, p.from, p.length)
}

/// The asset and the patch such a name is about.
pub fn patch_of(id: &str) -> Option<(&str, Patch)> {
    let (asset, rest) = id.split_once('!')?;
    let mut parts = rest.splitn(3, '+');
    let p = Patch {
        file: parts.next()?.into(),
        from: parts.next()?.parse().ok()?,
        length: parts.next()?.parse().ok()?,
        layer: 0,
    };
    Some((asset, p))
}

/// One name for "this asset, heard like this": the asset's own id when it's
/// played as recorded. The engine keys its files by it.
pub fn copy_id(asset: &str, sound: &Sound, transpose: i8, patches: &Patches, rate: u32) -> String {
    if *sound == Sound::Recording || asset.is_empty() {
        return asset.to_string();
    }
    let mut h = blake3::Hasher::new();
    sound_key(&mut h, sound, transpose, patches, rate);
    format!("{asset}@{}", &h.finalize().to_hex()[..24])
}

/// What the engine calls the quick copy starting at sample `from` of `id`.
pub fn piece_id(id: &str, from: i64) -> String {
    format!("{id}~{from}")
}

/// The asset an engine name is about.
pub fn asset_of(id: &str) -> &str {
    id.split_once(['@', '!']).map_or(id, |(asset, _)| asset)
}

/// Whether an engine name is a quick copy's.
pub fn is_quick(id: &str) -> bool {
    id.contains('~')
}
