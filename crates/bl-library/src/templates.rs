//! Saved strips, patches and song templates as files you can read, copy and
//! share: `Strips/`, `Patches/` and `Templates/` in the library's folder,
//! one JSON file each. A file saved over or removed goes to `Old Copies/`
//! first. Installed plugins' own settings sit beside them in `Plugin
//! States/`, named by their hash, as in a song's folder.
//!
//! The folders are read each time they're asked for, so a file you drop in
//! is simply there. They're looked at from the GUI, never the audio thread.

use bl_assets::{safe_file_name, states, write_atomic};
use bl_templates::{Entry, Kind, SaveError, Template, TemplateStore, MAX_BYTES};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const OLD: &str = "Old Copies";
/// Old copies kept of any one name.
const KEEP_OLD: usize = 20;
/// Files looked at in one folder; far more than anyone has.
const MOST: usize = 5_000;

#[derive(Debug, Clone)]
pub struct Templates {
    dir: PathBuf,
}

fn folder(kind: Kind) -> &'static str {
    match kind {
        Kind::Strip => "Strips",
        Kind::Patch => "Patches",
        Kind::Song => "Templates",
    }
}

/// `.json` files in `dir`: (name without `.json`, path), by name.
fn files(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let list = match std::fs::read_dir(dir) {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    let mut all: Vec<(String, PathBuf)> = list
        .filter_map(Result::ok)
        .take(MOST)
        .filter_map(|e| {
            let path = e.path();
            let ext = path.extension()?.to_str()?;
            let stem = path.file_stem()?.to_str()?.to_owned();
            // Files macOS leaves on shared drives start with "._".
            (ext.eq_ignore_ascii_case("json") && !stem.starts_with('.') && path.is_file())
                .then_some((stem, path))
        })
        .collect();
    all.sort_by_key(|(n, _)| (n.to_lowercase(), n.clone()));
    Ok(all)
}

fn read(path: &Path, kind: Kind) -> Result<Template, String> {
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > MAX_BYTES {
        return Err("it's far too large to be a template".into());
    }
    let t = Template::read(&std::fs::read(path).map_err(|e| e.to_string())?)?;
    if t.kind != kind {
        return Err(format!("it's a {}, not a {}", t.kind.word(), kind.word()));
    }
    Ok(t)
}

/// The name shown: the one inside, unless the file was renamed since.
fn shown(inside: &str, stem: &str) -> String {
    if safe_file_name(inside).eq_ignore_ascii_case(stem) {
        inside.to_owned()
    } else {
        stem.to_owned()
    }
}

impl Templates {
    /// The ones kept in `dir`. Nothing is made until something is saved.
    pub fn at(dir: &Path) -> Templates {
        Templates {
            dir: dir.to_path_buf(),
        }
    }

    fn find(&self, kind: Kind, name: &str) -> Result<Option<(String, PathBuf)>, String> {
        let want = safe_file_name(name.trim()).to_lowercase();
        Ok(files(&self.dir.join(folder(kind)))?
            .into_iter()
            .find(|(stem, _)| stem.to_lowercase() == want))
    }

    /// Move a file to `Old Copies`, as "Name 7.json".
    fn put_away(&self, kind: Kind, stem: &str, path: &Path) -> std::io::Result<()> {
        let dir = self.dir.join(folder(kind)).join(OLD);
        std::fs::create_dir_all(&dir)?;
        let mut numbers: Vec<(u32, PathBuf)> = files(&dir)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(old, p)| {
                let (name, n) = old.rsplit_once(' ')?;
                (name.to_lowercase() == stem.to_lowercase()).then_some((n.parse().ok()?, p))
            })
            .collect();
        numbers.sort();
        let next = numbers.last().map_or(1, |(n, _)| n.saturating_add(1));
        std::fs::rename(path, dir.join(format!("{stem} {next}.json")))?;
        let over = (numbers.len() + 1).saturating_sub(KEEP_OLD);
        for (_, p) in numbers.into_iter().take(over) {
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }
}

impl TemplateStore for Templates {
    fn list(&self, kind: Kind) -> Result<Vec<Entry>, String> {
        Ok(files(&self.dir.join(folder(kind)))?
            .into_iter()
            .map(|(stem, path)| {
                let saved_ms = std::fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as i64);
                match read(&path, kind) {
                    Ok(t) => Entry {
                        name: shown(&t.name, &stem),
                        summary: t.summary.clone(),
                        tracks: t.count(),
                        saved_ms,
                        problem: None,
                    },
                    Err(e) => Entry {
                        name: stem,
                        saved_ms,
                        problem: Some(e),
                        ..Default::default()
                    },
                }
            })
            .collect())
    }

    fn load(&self, kind: Kind, name: &str) -> Result<Option<Template>, String> {
        let Some((stem, path)) = self.find(kind, name)? else {
            return Ok(None);
        };
        let mut t = read(&path, kind)
            .map_err(|e| format!("the {} \"{stem}\" can't be used: {e}", kind.word()))?;
        t.name = shown(&t.name, &stem);
        Ok(Some(t))
    }

    fn save(&mut self, t: &Template, replace: bool) -> Result<bool, SaveError> {
        let failed = |e: String| {
            SaveError::Failed(format!(
                "couldn't save the {} \"{}\": {e}",
                t.kind.word(),
                t.name
            ))
        };
        let dir = self.dir.join(folder(t.kind));
        let old = self.find(t.kind, &t.name).map_err(failed)?;
        if old.is_some() && !replace {
            return Err(SaveError::Exists);
        }
        let text = t.write().map_err(failed)?;
        // Room is found out before the old one moves: if the disk is full,
        // it stays where it is.
        std::fs::create_dir_all(&dir).map_err(|e| failed(e.to_string()))?;
        let path = dir.join(format!("{}.json", safe_file_name(&t.name)));
        let new = dir.join(format!("{}.new", safe_file_name(&t.name)));
        write_atomic(&new, text.as_bytes()).map_err(|e| failed(e.to_string()))?;
        if let Some((stem, was)) = &old {
            if let Err(e) = self.put_away(t.kind, stem, was) {
                let _ = std::fs::remove_file(&new);
                return Err(failed(e.to_string()));
            }
        }
        std::fs::rename(&new, &path).map_err(|e| failed(e.to_string()))?;
        Ok(old.is_some())
    }

    fn remove(&mut self, kind: Kind, name: &str) -> Result<(), String> {
        let word = kind.word();
        let (stem, path) = self
            .find(kind, name)?
            .ok_or_else(|| format!("there's no {word} \"{}\"", name.trim()))?;
        self.put_away(kind, &stem, &path)
            .map_err(|e| format!("couldn't remove the {word} \"{stem}\": {e}"))
    }

    fn state(&self, hash: &str) -> Result<Vec<u8>, String> {
        states::read_state(&self.dir, hash).map_err(|e| e.to_string())
    }

    fn keep_state(&mut self, bytes: &[u8]) -> Result<String, String> {
        states::write_state(&self.dir, bytes).map_err(|e| e.to_string())
    }
}
