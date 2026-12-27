//! Small files a song points to by what's in them: an installed plugin's
//! state (ADR-0006), the samples of a drawn-out click. Each is named by the
//! BLAKE3 hash of its bytes, written atomically and only once; the song
//! keeps the hash.
//!
//! Reading checks everything a damaged or hostile folder could get wrong:
//! the hash's form (so it can't name a path), the size cap, and that the
//! bytes still hash to their name.

use crate::{write_atomic, AssetError, Result};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// One kind of them.
#[derive(Debug)]
pub struct Shelf {
    /// Their folder in the project.
    pub dir: &'static str,
    pub ending: &'static str,
    /// The largest that's kept, in bytes.
    pub most: usize,
    /// What one is, in words: "plugin state".
    pub what: &'static str,
}

/// The samples clips play in place of a click (M6 piece 16), as WAV files.
pub const PATCHES: Shelf = Shelf {
    dir: "Clip Patches",
    ending: "wav",
    most: 10 << 20,
    what: "patch",
};

fn is_hash(h: &str) -> bool {
    h.len() == 64
        && h.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Shelf {
    fn wrong(&self, why: String) -> AssetError {
        AssetError::BadManifest(why)
    }

    /// Where `hash` is, or would be.
    pub fn path(&self, root: &Path, hash: &str) -> Result<PathBuf> {
        if !is_hash(hash) {
            let said: String = hash.chars().take(80).collect();
            return Err(self.wrong(format!("\"{said}\" doesn't name a {}", self.what)));
        }
        Ok(root.join(self.dir).join(format!("{hash}.{}", self.ending)))
    }

    /// Keep `bytes`; returns their hash. Writes nothing when the same are
    /// already there.
    pub fn write(&self, root: &Path, bytes: &[u8]) -> Result<String> {
        if bytes.is_empty() {
            return Err(self.wrong(format!("an empty {}", self.what)));
        }
        if bytes.len() > self.most {
            return Err(self.wrong(format!(
                "a {} of {} MiB is over the {} MiB kept",
                self.what,
                bytes.len() >> 20,
                self.most >> 20
            )));
        }
        let hash = blake3::hash(bytes).to_hex().to_string();
        let path = self.path(root, &hash)?;
        fs::create_dir_all(root.join(self.dir))?;
        let same = fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64)
            && self.read(root, &hash).is_ok();
        if !same {
            write_atomic(&path, bytes)?;
        }
        Ok(hash)
    }

    /// What's kept under `hash`, checked.
    pub fn read(&self, root: &Path, hash: &str) -> Result<Vec<u8>> {
        let f = fs::File::open(self.path(root, hash)?)?;
        let mut bytes = Vec::new();
        f.take(self.most as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.is_empty() || bytes.len() > self.most {
            return Err(self.wrong(format!("{} {hash} is the wrong size", self.what)));
        }
        if blake3::hash(&bytes).to_hex().as_str() != hash {
            return Err(self.wrong(format!("{} {hash} is damaged", self.what)));
        }
        Ok(bytes)
    }
}
