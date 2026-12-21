//! What you chose yourself: folders and favourites, in a readable
//! `library.json`. The index can be thrown away; this can't, so it is
//! written atomically, the last good copy is kept beside it, and a damaged
//! file is set aside, never overwritten.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub const FILE: &str = "library.json";
const LAST_GOOD: &str = "library.previous.json";
/// Larger than any real one.
const MAX_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choices {
    /// For a later Backline to tell this format from its own.
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub folders: Vec<String>,
    /// Folders Backline would add by itself that you took out.
    #[serde(default)]
    pub left_out: BTreeSet<String>,
    #[serde(default)]
    pub favourites: BTreeSet<String>,
    /// Anything a later version wrote, kept as it is.
    #[serde(flatten)]
    pub rest: serde_json::Map<String, serde_json::Value>,
}

impl Choices {
    /// Read the choices in `dir`, with a sentence for the user when
    /// something was wrong with them.
    pub fn load(dir: &Path) -> (Choices, Option<String>) {
        let path = dir.join(FILE);
        match read(&path) {
            Ok(c) => (c, None),
            Err(e) if !path.exists() => {
                tracing::debug!("no library choices yet: {e}");
                // Only the write-then-rename can lose the file; the copy has it.
                match read(&dir.join(LAST_GOOD)) {
                    Ok(c) => (
                        c,
                        Some("library.json was missing, so its last copy was used".into()),
                    ),
                    Err(_) => (Choices::default(), None),
                }
            }
            Err(e) => {
                let aside = set_aside(&path);
                tracing::warn!("{}: {e}; set aside as {aside:?}", path.display());
                let kept = aside
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map_or("it".into(), |n| n.to_string_lossy().into_owned());
                match read(&dir.join(LAST_GOOD)) {
                    Ok(c) => (c, Some(format!("library.json was damaged, so its last good copy was used (the damaged one is kept as {kept})"))),
                    Err(_) => (Choices::default(), Some(format!("library.json was damaged and couldn't be read: add your folders again (it is kept as {kept})"))),
                }
            }
        }
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let say = |e: std::io::Error| format!("couldn't save your library choices: {e}");
        std::fs::create_dir_all(dir).map_err(say)?;
        let path = dir.join(FILE);
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        if read(&path).is_ok() {
            std::fs::copy(&path, dir.join(LAST_GOOD)).map_err(say)?;
        }
        bl_assets::write_atomic(&path, text.as_bytes())
            .map_err(|e| format!("couldn't save your library choices: {e}"))
    }
}

fn read(path: &Path) -> Result<Choices, String> {
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > MAX_BYTES {
        return Err(format!("{len} bytes is too large"));
    }
    let text = std::fs::read(path).map_err(|e| e.to_string())?;
    serde_json::from_slice(&text).map_err(|e| e.to_string())
}

/// Rename a damaged file to a free name beside it.
pub(crate) fn set_aside(path: &Path) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned());
    (1..1_000)
        .map(|n| {
            let mut name = format!("{stem}.damaged-{n}");
            if let Some(e) = &ext {
                name += &format!(".{e}");
            }
            path.with_file_name(name)
        })
        .find(|p| !p.exists())
        .filter(|p| std::fs::rename(path, p).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_come_back_as_saved_with_what_a_later_version_added() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            d.path().join(FILE),
            r#"{"version":9,"folders":["/a"],"favourites":["/a/x.wav"],"colour":"amber"}"#,
        )
        .unwrap();
        let (mut c, notice) = Choices::load(d.path());
        assert_eq!(notice, None);
        c.folders.push("/b".into());
        c.save(d.path()).unwrap();
        let (again, _) = Choices::load(d.path());
        assert_eq!(again, c);
        assert_eq!(again.rest["colour"], "amber");
    }

    #[test]
    fn a_damaged_file_is_set_aside_and_the_last_good_copy_used() {
        let d = tempfile::tempdir().unwrap();
        let mut c = Choices::default();
        c.folders.push("/a".into());
        c.save(d.path()).unwrap();
        c.folders.push("/b".into());
        c.save(d.path()).unwrap();
        std::fs::write(d.path().join(FILE), "{\"folders\": [").unwrap();
        let (got, notice) = Choices::load(d.path());
        assert_eq!(got.folders, ["/a"], "the copy from before the last save");
        assert!(notice.unwrap().contains("library.damaged-1.json"));
        assert!(d.path().join("library.damaged-1.json").exists());
        // With no copy either, it starts empty and still keeps the file.
        std::fs::remove_file(d.path().join(LAST_GOOD)).unwrap();
        std::fs::write(d.path().join(FILE), [0xff; 40]).unwrap();
        let (got, notice) = Choices::load(d.path());
        assert_eq!(got, Choices::default());
        assert!(notice.unwrap().contains("add your folders again"));
        assert!(d.path().join("library.damaged-2.json").exists());
    }
}
