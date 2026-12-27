//! Songs opened lately, for the start page: `recent.json` in the library's
//! folder. It holds what the page shows (title, tempo, key, length,
//! Versions), so opening the page never opens a song. Losing the file only
//! empties the list.

use bl_commands::start::{RecentSong, RecentVersion};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const FILE: &str = "recent.json";
/// Songs remembered, newest first.
pub const KEEP: usize = 50;
/// Versions remembered for each, newest first.
const KEEP_VERSIONS: usize = 20;
const MAX_BYTES: u64 = 8 << 20;
const MAX_TEXT: usize = 4_096;

#[derive(Debug, Clone)]
pub struct Recents {
    path: PathBuf,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    songs: Vec<Song>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Song {
    folder: String,
    title: String,
    opened_ms: i64,
    tempo: f64,
    key: Option<String>,
    seconds: f64,
    tracks: usize,
    versions: Vec<Version>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Version {
    id: String,
    name: String,
    saved_ms: i64,
}

impl Recents {
    pub fn at(dir: &Path) -> Recents {
        Recents {
            path: dir.join(FILE),
        }
    }

    fn read(&self) -> File {
        let small = std::fs::metadata(&self.path).is_ok_and(|m| m.len() <= MAX_BYTES);
        let mut f: File = small
            .then(|| std::fs::read(&self.path).ok())
            .flatten()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        f.songs.truncate(KEEP);
        for s in &mut f.songs {
            s.versions.truncate(KEEP_VERSIONS);
            let texts = [&mut s.folder, &mut s.title];
            for t in texts
                .into_iter()
                .chain(s.versions.iter_mut().flat_map(|v| [&mut v.id, &mut v.name]))
            {
                if t.len() > MAX_TEXT {
                    t.clear();
                }
            }
            s.tempo = if s.tempo.is_finite() { s.tempo } else { 0.0 };
            s.seconds = if s.seconds.is_finite() {
                s.seconds.max(0.0)
            } else {
                0.0
            };
        }
        f.songs.retain(|s| !s.folder.is_empty());
        f
    }

    fn write(&self, f: &File) -> Result<(), String> {
        let say = |e: String| format!("couldn't save the recent songs: {e}");
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d).map_err(|e| say(e.to_string()))?;
        }
        let text = serde_json::to_string_pretty(f).map_err(|e| say(e.to_string()))?;
        bl_assets::write_atomic(&self.path, text.as_bytes()).map_err(|e| say(e.to_string()))
    }

    /// Newest first. A song whose folder is gone (or on a drive that's
    /// away) stays listed and says so.
    pub fn list(&self) -> Vec<RecentSong> {
        self.read()
            .songs
            .into_iter()
            .map(|s| RecentSong {
                missing: !Path::new(&s.folder).is_dir(),
                place: Path::new(&s.folder)
                    .parent()
                    .map(bl_privacy::display_path)
                    .unwrap_or_default(),
                folder: s.folder,
                title: s.title,
                opened_ms: s.opened_ms,
                tempo: s.tempo,
                key: s.key,
                seconds: s.seconds,
                tracks: s.tracks,
                versions: s
                    .versions
                    .into_iter()
                    .map(|v| RecentVersion {
                        id: v.id,
                        name: v.name,
                        saved_ms: v.saved_ms,
                    })
                    .collect(),
            })
            .collect()
    }

    /// Put a song at the top, as it is now.
    pub fn note(&self, folder: &Path, p: &bl_model::Project, now_ms: i64) -> Result<(), String> {
        let folder = folder
            .to_str()
            .ok_or("its folder's name isn't Unicode")?
            .to_owned();
        let s = p.snapshot();
        let end = s
            .walk()
            .iter()
            .flat_map(|(_, n)| n.clips.iter())
            .map(|c| c.start.saturating_add(c.length))
            .max()
            .unwrap_or(0)
            .max(0);
        let mut versions: Vec<Version> = p
            .versions()
            .into_iter()
            .filter(|v| !v.automatic)
            .map(|v| Version {
                id: v.id,
                name: v.name,
                saved_ms: v.created_ms,
            })
            .collect();
        versions.sort_by_key(|v| std::cmp::Reverse(v.saved_ms));
        versions.truncate(KEEP_VERSIONS);
        let new = Song {
            title: s.title.clone(),
            opened_ms: now_ms,
            tempo: s.tempo.start_bpm(),
            key: s.settings.key.map(|k| k.to_string()),
            seconds: end as f64 / f64::from(s.sample_rate.max(1)),
            tracks: s.walk().len(),
            versions,
            folder,
        };
        let mut f = self.read();
        f.songs.retain(|x| x.folder != new.folder);
        f.songs.insert(0, new);
        f.songs.truncate(KEEP);
        self.write(&f)
    }

    /// Take a song off the list. Its folder isn't touched.
    pub fn forget(&self, folder: &str) -> Result<(), String> {
        let mut f = self.read();
        f.songs.retain(|s| s.folder != folder);
        self.write(&f)
    }
}
