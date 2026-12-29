//! Looks on disk (the file itself is `bl_webui::look`): read no more of a
//! file than a look can be, and write one whole or not at all.

use bl_canvas::look::{is_look, ENDING, MOST_BYTES};
use std::io::Read;
use std::path::{Path, PathBuf};

/// A file's bytes, one more than the most at the most, so that a bigger one
/// is seen to be too big without being read.
pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let cannot = |why: &dyn std::fmt::Display| format!("couldn't read {name}: {why}");
    // Only a file: reading a pipe or a device could wait for ever.
    let about = std::fs::metadata(path).map_err(|e| cannot(&e))?;
    if !about.is_file() {
        return Err(cannot(&"it isn't a file"));
    }
    let file = std::fs::File::open(path).map_err(|e| cannot(&e))?;
    let mut bytes = Vec::new();
    let mut some = file.take(MOST_BYTES as u64 + 1);
    some.read_to_end(&mut bytes).map_err(|e| cannot(&e))?;
    Ok(bytes)
}

/// Write one, with the ending it needs. Only over another file when that was
/// asked (`replace`). Says what it's called.
pub fn write(path: &Path, text: &str, replace: bool) -> Result<String, String> {
    let mut path = PathBuf::from(path);
    if !is_look(&path.to_string_lossy()) {
        let mut name = path.file_name().ok_or("name a file, too")?.to_owned();
        name.push(ENDING);
        path.set_file_name(name);
        // Whoever said yes to writing over a file said it of another name.
        if path.exists() {
            return Err(taken(&path));
        }
    }
    if !replace && path.exists() {
        return Err(taken(&path));
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    bl_assets::write_atomic(&path, text.as_bytes())
        .map_err(|e| format!("couldn't write {name}: {e}"))?;
    Ok(name.into_owned())
}

fn taken(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    format!("there's a {name} there already; choose another name")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_is_written_whole_with_its_ending_and_never_over_another_unasked() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("Late 'nights' & $co.v2");
        let name = write(&at, "one", false).unwrap();
        assert_eq!(name, "Late 'nights' & $co.v2.backline-look");
        let whole = dir.path().join(&name);
        assert_eq!(read(&whole).unwrap(), b"one");
        assert!(write(&at, "two", true).unwrap_err().contains("already"));
        assert!(write(&whole, "two", false).is_err());
        assert_eq!(read(&whole).unwrap(), b"one");
        write(&whole, "two", true).unwrap();
        assert_eq!(read(&whole).unwrap(), b"two");
        assert!(write(Path::new("/"), "x", true).is_err());
        assert!(write(&dir.path().join("no/such/x"), "x", true).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_huge_file_a_folder_or_none_is_never_read_whole() {
        let dir = tempfile::tempdir().unwrap();
        let huge = dir.path().join("x.backline-look");
        let f = std::fs::File::create(&huge).unwrap();
        // Windows takes the room at once, so not more than any disk has.
        f.set_len(MOST_BYTES as u64 * 64).unwrap();
        assert_eq!(read(&huge).unwrap().len(), MOST_BYTES + 1);
        assert!(read(dir.path()).unwrap_err().contains("isn't a file"));
        assert!(read(&dir.path().join("gone")).is_err());
        #[cfg(unix)]
        assert!(read(Path::new("/dev/zero")).is_err());
    }
}
