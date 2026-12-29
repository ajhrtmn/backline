//! Installed plugins' state files (ADR-0006): `Plugin States/<hash>.state`
//! in the project folder, kept as every file named by its content is
//! ([`crate::kept`]).

use crate::kept::Shelf;
use crate::Result;
use std::path::Path;

pub const STATES_DIR: &str = "Plugin States";
/// The largest state kept; bigger ones aren't saved (ADR-0006).
pub const MAX_STATE_BYTES: usize = 64 << 20;

const STATES: Shelf = Shelf {
    dir: STATES_DIR,
    ending: "state",
    most: MAX_STATE_BYTES,
    what: "plugin state",
};

/// Keep `bytes` as a plugin state; returns its hash. Writes nothing when
/// the same state is already there.
pub fn write_state(root: impl AsRef<Path>, bytes: &[u8]) -> Result<String> {
    STATES.write(root.as_ref(), bytes)
}

/// Whether there's a file for this state, without reading it.
pub fn has_state(root: impl AsRef<Path>, hash: &str) -> bool {
    STATES.path(root.as_ref(), hash).is_ok_and(|p| p.is_file())
}

/// The state kept under `hash`, checked.
pub fn read_state(root: impl AsRef<Path>, hash: &str) -> Result<Vec<u8>> {
    STATES.read(root.as_ref(), hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn path_of(root: &Path, hash: &str) -> PathBuf {
        STATES.path(root, hash).unwrap()
    }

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
