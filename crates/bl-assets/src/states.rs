//! Installed plugins' state files (ADR-0006): `Plugin States/<hash>.state`
//! in the project folder, named by the BLAKE3 hash of their bytes, written
//! atomically and only once. The song keeps the hash.
//!
//! Reading checks everything a damaged or hostile folder could get wrong:
//! the hash's form (so it can't name a path), the size cap, and that the
//! bytes still hash to their name.

use crate::{write_atomic, AssetError, Result};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const STATES_DIR: &str = "Plugin States";
/// The largest state kept; bigger ones aren't saved (ADR-0006).
pub const MAX_STATE_BYTES: usize = 64 << 20;

fn is_hash(h: &str) -> bool {
    h.len() == 64
        && h.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn path_of(root: &Path, hash: &str) -> PathBuf {
    root.join(STATES_DIR).join(format!("{hash}.state"))
}

/// Keep `bytes` as a plugin state; returns its hash. Writes nothing when
/// the same state is already there.
pub fn write_state(root: impl AsRef<Path>, bytes: &[u8]) -> Result<String> {
    if bytes.is_empty() {
        return Err(AssetError::BadManifest("an empty plugin state".into()));
    }
    if bytes.len() > MAX_STATE_BYTES {
        return Err(AssetError::BadManifest(format!(
            "a plugin state of {} MiB is over the {} MiB kept",
            bytes.len() >> 20,
            MAX_STATE_BYTES >> 20
        )));
    }
    let hash = blake3::hash(bytes).to_hex().to_string();
    let dir = root.as_ref().join(STATES_DIR);
    fs::create_dir_all(&dir)?;
    let path = path_of(root.as_ref(), &hash);
    let same = fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64)
        && read_state(root.as_ref(), &hash).is_ok();
    if !same {
        write_atomic(&path, bytes)?;
    }
    Ok(hash)
}

/// The state kept under `hash`, checked.
pub fn read_state(root: impl AsRef<Path>, hash: &str) -> Result<Vec<u8>> {
    if !is_hash(hash) {
        return Err(AssetError::BadManifest(format!(
            "\"{}\" isn't a state hash",
            hash.chars().take(80).collect::<String>()
        )));
    }
    let path = path_of(root.as_ref(), hash);
    let f = fs::File::open(&path)?;
    let mut bytes = Vec::new();
    f.take(MAX_STATE_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > MAX_STATE_BYTES {
        return Err(AssetError::BadManifest(format!(
            "plugin state {hash} is the wrong size"
        )));
    }
    if blake3::hash(&bytes).to_hex().as_str() != hash {
        return Err(AssetError::BadManifest(format!(
            "plugin state {hash} is damaged"
        )));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_round_trips_once_per_content() {
        let d = tempfile::tempdir().unwrap();
        let h = write_state(d.path(), b"chunk").unwrap();
        assert_eq!(h, blake3::hash(b"chunk").to_hex().as_str());
        assert_eq!(read_state(d.path(), &h).unwrap(), b"chunk");
        assert_eq!(write_state(d.path(), b"chunk").unwrap(), h);
        assert_eq!(fs::read_dir(d.path().join(STATES_DIR)).unwrap().count(), 1);
    }

    #[test]
    fn damaged_missing_oversized_and_hostile_states_are_refused() {
        let d = tempfile::tempdir().unwrap();
        assert!(write_state(d.path(), b"").is_err());
        assert!(write_state(d.path(), &vec![0u8; MAX_STATE_BYTES + 1]).is_err());
        let h = write_state(d.path(), b"good").unwrap();
        fs::write(path_of(d.path(), &h), b"evil").unwrap();
        assert!(
            read_state(d.path(), &h).is_err(),
            "bytes no longer match the hash"
        );
        // Writing the real state again repairs it.
        write_state(d.path(), b"good").unwrap();
        assert_eq!(read_state(d.path(), &h).unwrap(), b"good");
        for bad in ["../../etc/passwd", "", &"A".repeat(64), &"0".repeat(63)] {
            assert!(read_state(d.path(), bad).is_err(), "{bad}");
        }
        assert!(read_state(d.path(), &"0".repeat(64)).is_err(), "missing");
        let big = "1".repeat(64);
        fs::write(path_of(d.path(), &big), vec![1u8; 10]).unwrap();
        assert!(read_state(d.path(), &big).is_err());
    }
}
