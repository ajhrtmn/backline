//! Sound files in folders, and those of them that are the very sounds a song
//! is looking for. A file is only read if it has the right length.

use bl_assets::{decode, hash_file, AUDIO_DIR, BOUNCES_DIR, MIDI_DIR, SAMPLES_DIR};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Folders within folders that are looked in.
const DEEPEST: usize = 8;
/// Files and folders looked at in one search.
const MOST: usize = 200_000;

/// The folders of a song that hold its sounds.
pub const SOUND_DIRS: [&str; 4] = [AUDIO_DIR, SAMPLES_DIR, BOUNCES_DIR, MIDI_DIR];

/// The files under a folder, in the order of their names. Links aren't
/// followed: they could go round, or out of what was meant.
pub fn files_in(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut out = Vec::new();
    let mut seen = 0;
    let mut dirs = vec![(dir.to_path_buf(), 0)];
    while let Some((dir, depth)) = dirs.pop() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            seen += 1;
            if seen > MOST {
                break;
            }
            match e.metadata() {
                Ok(m) if m.is_dir() && depth < DEEPEST => dirs.push((e.path(), depth + 1)),
                Ok(m) if m.is_file() => out.push((e.path(), m.len())),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

/// Whether a file is a sound, by its name or by how it begins. Not what other
/// systems keep beside one ("._Take.wav"), nor what a copy was cut off in.
pub(crate) fn is_sound(file: &Path) -> bool {
    use std::io::Read;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    if [".part", ".tmp"].iter().any(|e| name.ends_with(e)) || name.starts_with('.') {
        return false;
    }
    let mut head = [0u8; 4];
    let read = std::fs::File::open(file).and_then(|mut f| f.read_exact(&mut head));
    let begins = matches!(
        &head,
        b"RIFF" | b"RF64" | b"BW64" | b"FORM" | b"fLaC" | b"OggS"
    );
    decode::is_audio(file) || (read.is_ok() && begins)
}

/// A sound that's looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Want {
    pub id: String,
    /// Its fingerprint, or as much of it as is known.
    pub hash: String,
    pub bytes: Option<u64>,
}

/// Which of the wants are among these files. `known` are fingerprints from an
/// earlier look, by file.
pub fn find(wants: &[Want], files: &[(PathBuf, u64)]) -> HashMap<String, PathBuf> {
    let mut by_size: HashMap<u64, Vec<&Want>> = HashMap::new();
    let mut any_size = Vec::new();
    for w in wants {
        match w.bytes {
            Some(b) => by_size.entry(b).or_default().push(w),
            None => any_size.push(w),
        }
    }
    let mut out = HashMap::new();
    for (file, size) in files {
        if out.len() == wants.len() {
            break;
        }
        let sized = by_size.get(size).into_iter().flatten().copied();
        let others = any_size.iter().copied().filter(|_| is_sound(file));
        let mut maybe: Vec<&Want> = sized.chain(others).collect();
        maybe.retain(|w| !out.contains_key(&w.id));
        if maybe.is_empty() {
            continue;
        }
        let Ok(hash) = hash_file(file) else { continue };
        for w in maybe {
            if hash.starts_with(&w.hash) {
                out.insert(w.id.clone(), file.clone());
            }
        }
    }
    out
}
