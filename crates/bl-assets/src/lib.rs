//! Content-addressed assets and the readable project folder (plan §4b).
//!
//! Audio and MIDI stay ordinary files in the project folder. The manifest maps a
//! stable asset id to the file's content hash (BLAKE3) and its current path, so:
//! - the same audio imported twice is stored once (dedupe),
//! - files can be renamed on disk without breaking clips (clips hold the id),
//! - sync uploads each blob once, keyed by hash.

pub mod bwf;
pub mod decode;
pub mod flaws;
pub mod kept;
pub mod loops;
pub mod states;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub const AUDIO_DIR: &str = "Audio Files";
pub const MIDI_DIR: &str = "MIDI Files";
pub const SAMPLES_DIR: &str = "Samples";
pub const BOUNCES_DIR: &str = "Bounces";
pub const NOTES_DIR: &str = "Lyrics & Notes";
pub const PROJECT_DIR: &str = "Project";
pub const MANIFEST_FILE: &str = "assets.json";

#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("manifest: {0}")]
    Json(#[from] serde_json::Error),
    #[error("no such asset {0}")]
    NoSuchAsset(String),
    #[error("not a project folder: {0}")]
    NotAProject(PathBuf),
    #[error("the project's asset list is damaged or unsafe: {0}")]
    BadManifest(String),
}

pub type Result<T> = std::result::Result<T, AssetError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Audio,
    Midi,
    Sample,
    Bounce,
}

impl AssetKind {
    pub fn dir(self) -> &'static str {
        match self {
            AssetKind::Audio => AUDIO_DIR,
            AssetKind::Midi => MIDI_DIR,
            AssetKind::Sample => SAMPLES_DIR,
            AssetKind::Bounce => BOUNCES_DIR,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub id: String,
    /// BLAKE3 of the file's bytes, hex.
    pub hash: String,
    /// Path relative to the project folder, with `/` separators.
    pub path: String,
    pub kind: AssetKind,
    pub bytes: u64,
    /// Where a recording isn't what was played.
    #[serde(default, skip_serializing_if = "flaws::Flaws::is_empty")]
    pub flaws: flaws::Flaws,
}

/// A file that was just recorded, to be taken into the song.
#[derive(Debug, Clone)]
pub struct Recorded<'a> {
    pub path: &'a Path,
    pub name: &'a str,
    /// Its content's hash; worked out here if it isn't one.
    pub hash: &'a str,
    pub flaws: flaws::Flaws,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub assets: BTreeMap<String, Asset>,
}

/// A manifest bigger than this isn't a real project's.
const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;

/// Refuse manifest entries that could reach outside the project folder: a
/// path must be relative, inside its kind's folder, and made only of plain
/// names (no `..`, drive letters, roots or backslashes).
fn check_entry(key: &str, a: &Asset) -> Result<()> {
    let bad = |why: &str| Err(AssetError::BadManifest(format!("{}: {why}", a.path)));
    if key != a.id || a.id.is_empty() || a.id.len() > 128 {
        return bad("id doesn't match its entry");
    }
    if a.hash.len() != 64 || !a.hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return bad("not a valid hash");
    }
    if a.path.contains(['\\', ':', '\0']) || a.path.len() > 1024 {
        return bad("not a plain relative path");
    }
    let mut parts = a.path.split('/');
    if parts.next() != Some(a.kind.dir()) {
        return bad("not inside its folder");
    }
    let rest: Vec<&str> = parts.collect();
    if rest.is_empty() || rest.iter().any(|p| p.is_empty() || *p == "." || *p == "..") {
        return bad("not a plain relative path");
    }
    Ok(())
}

/// A `My Song.backline/` folder on disk.
pub struct ProjectFolder {
    root: PathBuf,
    manifest: Manifest,
}

impl ProjectFolder {
    /// Create the folder layout (or adopt an existing one) and load its manifest.
    pub fn create(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        for d in [
            AUDIO_DIR,
            MIDI_DIR,
            SAMPLES_DIR,
            BOUNCES_DIR,
            NOTES_DIR,
            PROJECT_DIR,
        ] {
            fs::create_dir_all(root.join(d))?;
        }
        Self::open(root)
    }

    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        if !root.join(PROJECT_DIR).is_dir() {
            return Err(AssetError::NotAProject(root));
        }
        let mpath = root.join(PROJECT_DIR).join(MANIFEST_FILE);
        let manifest = if mpath.exists() {
            if fs::metadata(&mpath)?.len() > MAX_MANIFEST_BYTES {
                return Err(AssetError::BadManifest("asset list is too large".into()));
            }
            let mut m: Manifest = serde_json::from_slice(&fs::read(&mpath)?)?;
            for (key, a) in &mut m.assets {
                check_entry(key, a)?;
                a.flaws.made_safe();
            }
            m
        } else {
            Manifest {
                version: 1,
                assets: BTreeMap::new(),
            }
        };
        Ok(ProjectFolder { root, manifest })
    }

    /// The list on disk with only what's sound in it, and whether that's all
    /// of it: for a song whose list is damaged.
    pub fn salvage(root: impl AsRef<Path>) -> (Manifest, bool) {
        let mut list = Manifest {
            version: 1,
            assets: BTreeMap::new(),
        };
        let file = root.as_ref().join(PROJECT_DIR).join(MANIFEST_FILE);
        let about = match fs::symlink_metadata(&file) {
            Ok(m) => m,
            Err(e) => return (list, e.kind() == io::ErrorKind::NotFound),
        };
        if !about.is_file() || about.len() > MAX_MANIFEST_BYTES {
            return (list, false);
        }
        let read = fs::read(file).ok();
        let read = read.and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
        let Some(mut read) = read else {
            return (list, false);
        };
        let versioned = read["version"]
            .as_u64()
            .is_some_and(|v| v <= u32::MAX.into());
        let Some(serde_json::Value::Object(assets)) =
            read.get_mut("assets").map(serde_json::Value::take)
        else {
            return (list, false);
        };
        let all = assets.len();
        for (key, a) in assets {
            if let Ok(mut a) = serde_json::from_value::<Asset>(a) {
                if check_entry(&key, &a).is_ok() {
                    a.flaws.made_safe();
                    list.assets.insert(key, a);
                }
            }
        }
        let whole = versioned && list.assets.len() == all;
        (list, whole)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn get(&self, id: &str) -> Option<&Asset> {
        self.manifest.assets.get(id)
    }

    pub fn find_by_hash(&self, hash: &str) -> Option<&Asset> {
        self.manifest.assets.values().find(|a| a.hash == hash)
    }

    /// Take sounds off the list, or put them on it. Their files are the
    /// caller's to move.
    pub fn list_mut(&mut self) -> &mut BTreeMap<String, Asset> {
        &mut self.manifest.assets
    }

    pub fn abs_path(&self, a: &Asset) -> PathBuf {
        self.root
            .join(a.path.replace('/', std::path::MAIN_SEPARATOR_STR))
    }

    /// [`Self::abs_path`], refusing a link: a file inside the project that
    /// points somewhere else must never be read, hashed or moved.
    pub fn resolve(&self, a: &Asset) -> Result<PathBuf> {
        let p = self.abs_path(a);
        if fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(AssetError::BadManifest(format!("{} is a link", a.path)));
        }
        Ok(p)
    }

    /// Move a file the project owns (a just-recorded take) into the project:
    /// a rename when it's on the same drive, else a copy and then removal of
    /// the original. If the same content is already there, the original is
    /// removed and the existing asset returned.
    pub fn adopt(&mut self, src: impl AsRef<Path>, kind: AssetKind, name: &str) -> Result<Asset> {
        self.bring_in(src.as_ref(), kind, name, true)
    }

    /// [`Self::adopt`] several recordings at once, whose content's hashes are
    /// known: nothing is read, and the manifest is written once. In the
    /// order given.
    pub fn adopt_recorded(&mut self, files: &[Recorded]) -> Result<Vec<Asset>> {
        let mut out = Vec::with_capacity(files.len());
        let mut moved = Ok(());
        for f in files {
            let (src, hash) = (f.path, f.hash);
            let known = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
            let hash = match known {
                true => hash.to_string(),
                false => hash_file(src)?,
            };
            match self.place(src, AssetKind::Audio, f.name, true, hash) {
                Ok(mut a) => {
                    if !f.flaws.is_empty() {
                        a.flaws = f.flaws.clone();
                        self.manifest.assets.insert(a.id.clone(), a.clone());
                    }
                    out.push(a);
                }
                Err(e) => {
                    moved = Err(e);
                    break;
                }
            }
        }
        // Those that did get here are known, whatever happened to the rest.
        self.save()?;
        moved.map(|()| out)
    }

    /// Copy a file into the project. If the same content is already there, the
    /// existing asset is returned and nothing is copied.
    pub fn import(&mut self, src: impl AsRef<Path>, kind: AssetKind, name: &str) -> Result<Asset> {
        self.bring_in(src.as_ref(), kind, name, false)
    }

    fn bring_in(
        &mut self,
        src: &Path,
        kind: AssetKind,
        name: &str,
        by_moving: bool,
    ) -> Result<Asset> {
        let asset = self.place(src, kind, name, by_moving, hash_file(src)?)?;
        self.save()?;
        Ok(asset)
    }

    /// [`Self::bring_in`] without writing the manifest.
    fn place(
        &mut self,
        src: &Path,
        kind: AssetKind,
        name: &str,
        by_moving: bool,
        hash: String,
    ) -> Result<Asset> {
        if let Some(a) = self.find_by_hash(&hash) {
            let a = a.clone();
            if by_moving {
                fs::remove_file(src)?;
            }
            return Ok(a.clone());
        }
        let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
        let rel = self.unique_rel_path(kind, name, ext);
        let dst = self.root.join(&rel);
        let tmp = dst.with_extension("part");
        if !(by_moving && fs::rename(src, &dst).is_ok()) {
            fs::copy(src, &tmp)?;
            fs::rename(&tmp, &dst)?;
            if by_moving {
                fs::remove_file(src)?;
            }
        }
        let asset = Asset {
            id: format!("a-{}", &hash[..16]),
            bytes: fs::metadata(&dst)?.len(),
            hash,
            path: rel.to_string_lossy().replace('\\', "/"),
            kind,
            flaws: Default::default(),
        };
        self.manifest.assets.insert(asset.id.clone(), asset.clone());
        Ok(asset)
    }

    /// Rename an asset's file on disk (e.g. when its track is renamed).
    /// Clips keep working because they refer to the id.
    pub fn rename(&mut self, id: &str, new_name: &str) -> Result<Asset> {
        let a = self
            .get(id)
            .cloned()
            .ok_or_else(|| AssetError::NoSuchAsset(id.into()))?;
        let ext = Path::new(&a.path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_string();
        let rel = self.unique_rel_path(a.kind, new_name, &ext);
        fs::rename(self.resolve(&a)?, self.root.join(&rel))?;
        let entry = self.manifest.assets.get_mut(id).expect("checked above");
        entry.path = rel.to_string_lossy().replace('\\', "/");
        let out = entry.clone();
        self.save()?;
        Ok(out)
    }

    /// Check every asset: returns ids whose file is missing or whose bytes changed.
    pub fn verify(&self) -> Vec<(String, AssetProblem)> {
        let mut bad = Vec::new();
        for a in self.manifest.assets.values() {
            let Ok(p) = self.resolve(a) else {
                bad.push((a.id.clone(), AssetProblem::Missing));
                continue;
            };
            match hash_file(&p) {
                Err(_) => bad.push((a.id.clone(), AssetProblem::Missing)),
                Ok(h) if h != a.hash => bad.push((a.id.clone(), AssetProblem::Changed)),
                Ok(_) => {}
            }
        }
        bad
    }

    fn unique_rel_path(&self, kind: AssetKind, name: &str, ext: &str) -> PathBuf {
        let base = safe_file_name(name);
        let dot = if ext.is_empty() {
            String::new()
        } else {
            format!(".{ext}")
        };
        let mut n = 1;
        loop {
            let file = if n == 1 {
                format!("{base}{dot}")
            } else {
                format!("{base} {n}{dot}")
            };
            let rel = Path::new(kind.dir()).join(file);
            if !self.root.join(&rel).exists() {
                return rel;
            }
            n += 1;
        }
    }

    /// Write the manifest atomically (temp file, then rename).
    pub fn save(&self) -> Result<()> {
        let p = self.root.join(PROJECT_DIR).join(MANIFEST_FILE);
        write_atomic(&p, &serde_json::to_vec_pretty(&self.manifest)?)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AssetProblem {
    Missing,
    Changed,
}

/// BLAKE3 of a file, streamed.
pub fn hash_file(p: impl AsRef<Path>) -> Result<String> {
    hash_file_while(p, &|| true)
}

/// [`hash_file`], given up with an error once `go_on` says no.
pub fn hash_file_while(p: impl AsRef<Path>, go_on: &dyn Fn() -> bool) -> Result<String> {
    let mut f = fs::File::open(p)?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if !go_on() {
            return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into());
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().to_hex().to_string())
}

/// A file name that works on macOS, Windows and Linux and in other DAWs:
/// no path separators, reserved characters, control characters, trailing dots
/// or spaces, or Windows reserved names; never empty.
/// Zero-width and text-direction characters: invisible, and the direction
/// overrides can make "evil\u{202E}vaw.exe" display as "evilexe.wav".
fn is_invisible_format(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

pub fn safe_file_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() || is_invisible_format(c) => ' ',
            c => c,
        })
        .collect();
    s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    // Cut first, then trim, so the cut can't leave a trailing dot or space
    // (Windows silently drops those, so the name on disk wouldn't match).
    let cut = s.trim_start().chars().take(120).collect::<String>();
    let mut s = cut.trim_end_matches(['.', ' ']).to_string();
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if s.is_empty() {
        s = "Untitled".into();
    }
    // Windows reserves these names with any extension too ("CON.wav").
    let stem = s.split('.').next().unwrap_or("").trim_end().to_string();
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(&stem)) {
        s.insert(stem.len(), '_');
    }
    s
}

/// Microseconds spent in [`write_atomic`] so far.
static WRITING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How long this program has waited for [`write_atomic`] in all: nearly all
/// of it is the disk's flush, which on a busy disk takes as long as it likes.
/// For speed tests.
pub fn time_writing() -> std::time::Duration {
    std::time::Duration::from_micros(WRITING.load(std::sync::atomic::Ordering::Relaxed))
}

/// Write a file so that a crash or power cut leaves either the old contents or
/// the new, never a torn file: write a sibling temp file, flush it to disk,
/// then rename it over the target.
pub fn write_atomic(path: impl AsRef<Path>, bytes: &[u8]) -> io::Result<()> {
    let from = std::time::Instant::now();
    let done = write_and_flush(path.as_ref(), bytes);
    let took = from.elapsed().as_micros() as u64;
    WRITING.fetch_add(took, std::sync::atomic::Ordering::Relaxed);
    done
}

fn write_and_flush(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    // What a crash left there goes, and a link is never written through: a
    // folder from somebody else could have one to any file.
    if let Ok(m) = tmp.symlink_metadata() {
        if !m.is_dir() {
            fs::remove_file(&tmp)?;
        }
    }
    let write = || {
        let mut f = fs::File::create_new(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    };
    let done = write();
    if done.is_err() {
        // A full disk isn't helped by half a file.
        let _ = fs::remove_file(&tmp);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: &Path, bytes: &[u8]) {
        fs::write(p, bytes).unwrap();
    }

    #[test]
    fn creates_readable_layout() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("My Song.backline");
        ProjectFolder::create(&root).unwrap();
        for sub in [
            AUDIO_DIR,
            MIDI_DIR,
            SAMPLES_DIR,
            BOUNCES_DIR,
            NOTES_DIR,
            PROJECT_DIR,
        ] {
            assert!(root.join(sub).is_dir(), "{sub}");
        }
    }

    #[test]
    fn import_dedupes_by_content() {
        let d = tempfile::tempdir().unwrap();
        let mut f = ProjectFolder::create(d.path().join("S.backline")).unwrap();
        let a = d.path().join("a.wav");
        let b = d.path().join("b.wav");
        write(&a, b"same bytes");
        write(&b, b"same bytes");
        let x = f.import(&a, AssetKind::Audio, "Guitar_Take01").unwrap();
        let y = f.import(&b, AssetKind::Audio, "Guitar_Take02").unwrap();
        assert_eq!(x, y);
        assert_eq!(f.manifest().assets.len(), 1);
        assert_eq!(x.path, "Audio Files/Guitar_Take01.wav");
    }

    #[test]
    fn adopt_moves_the_file_in_and_dedupes() {
        let d = tempfile::tempdir().unwrap();
        let mut f = ProjectFolder::create(d.path().join("S.backline")).unwrap();
        let a = d.path().join("take.wav");
        let b = d.path().join("again.wav");
        write(&a, b"take bytes");
        write(&b, b"take bytes");
        let x = f.adopt(&a, AssetKind::Audio, "Gtr take 01").unwrap();
        assert!(!a.exists(), "the original is moved, not copied");
        assert!(f.root().join(&x.path).is_file());
        assert_eq!(hash_file(f.root().join(&x.path)).unwrap(), x.hash);
        let y = f.adopt(&b, AssetKind::Audio, "Gtr take 02").unwrap();
        assert_eq!(x, y);
        assert!(!b.exists(), "a duplicate's original is removed too");
        assert!(f.adopt(&a, AssetKind::Audio, "gone").is_err());
    }

    #[test]
    fn rename_moves_file_and_keeps_id() {
        let d = tempfile::tempdir().unwrap();
        let mut f = ProjectFolder::create(d.path().join("S.backline")).unwrap();
        let a = d.path().join("a.wav");
        write(&a, b"vox");
        let x = f.import(&a, AssetKind::Audio, "Audio 1_Take07").unwrap();
        let r = f.rename(&x.id, "Vox Lead_Take07").unwrap();
        assert_eq!(r.id, x.id);
        assert_eq!(r.path, "Audio Files/Vox Lead_Take07.wav");
        assert!(f.abs_path(&r).exists());
        assert!(f.verify().is_empty());
        let reopened = ProjectFolder::open(f.root()).unwrap();
        assert_eq!(reopened.get(&x.id), Some(&r));
    }

    #[test]
    fn name_clash_gets_a_number() {
        let d = tempfile::tempdir().unwrap();
        let mut f = ProjectFolder::create(d.path().join("S.backline")).unwrap();
        let a = d.path().join("a.wav");
        let b = d.path().join("b.wav");
        write(&a, b"one");
        write(&b, b"two");
        f.import(&a, AssetKind::Audio, "Kick").unwrap();
        let y = f.import(&b, AssetKind::Audio, "Kick").unwrap();
        assert_eq!(y.path, "Audio Files/Kick 2.wav");
    }

    #[test]
    fn verify_reports_missing_and_changed() {
        let d = tempfile::tempdir().unwrap();
        let mut f = ProjectFolder::create(d.path().join("S.backline")).unwrap();
        let a = d.path().join("a.wav");
        let b = d.path().join("b.wav");
        write(&a, b"one");
        write(&b, b"two");
        let x = f.import(&a, AssetKind::Audio, "A").unwrap();
        let y = f.import(&b, AssetKind::Audio, "B").unwrap();
        fs::remove_file(f.abs_path(&x)).unwrap();
        fs::write(f.abs_path(&y), b"edited").unwrap();
        let mut v = f.verify();
        v.sort();
        let mut want = vec![(x.id, AssetProblem::Missing), (y.id, AssetProblem::Changed)];
        want.sort();
        assert_eq!(v, want);
    }

    #[test]
    fn safe_names() {
        assert_eq!(safe_file_name("01 Kick: In/Out?"), "01 Kick- In-Out-");
        assert_eq!(safe_file_name("  Vox   Lead.. "), "Vox Lead");
        assert_eq!(safe_file_name(""), "Untitled");
        assert_eq!(safe_file_name("con"), "con_");
    }

    fn hostile(path: &str, hash: &str, key: &str) -> Result<ProjectFolder> {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("H.backline");
        ProjectFolder::create(&root).unwrap();
        let m = format!(
            r#"{{"version":1,"assets":{{"{key}":{{"id":"a1","hash":"{hash}","path":{},"kind":"audio","bytes":1}}}}}}"#,
            serde_json::to_string(path).unwrap()
        );
        fs::write(root.join(PROJECT_DIR).join(MANIFEST_FILE), m).unwrap();
        ProjectFolder::open(&root)
    }

    #[test]
    fn manifests_that_reach_outside_the_project_are_refused() {
        let h = "0".repeat(64);
        assert!(hostile("Audio Files/ok.wav", &h, "a1").is_ok());
        for p in [
            "../../etc/passwd",
            "Audio Files/../../secret.wav",
            "Audio Files/./x.wav",
            "/etc/passwd",
            "C:/Windows/win.ini",
            "Audio Files\\..\\..\\x.wav",
            "Audio Files//x.wav",
            "Audio Files/",
            "MIDI Files/x.mid",
            "Audio Files/x\0.wav",
            "",
        ] {
            assert!(
                matches!(hostile(p, &h, "a1"), Err(AssetError::BadManifest(_))),
                "accepted {p:?}"
            );
        }
        assert!(hostile("Audio Files/x.wav", "zz", "a1").is_err());
        assert!(hostile("Audio Files/x.wav", &h, "other").is_err());
    }

    #[test]
    fn garbage_manifests_are_errors_not_crashes() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("G.backline");
        ProjectFolder::create(&root).unwrap();
        let mpath = root.join(PROJECT_DIR).join(MANIFEST_FILE);
        for junk in [
            &b""[..],
            b"{",
            b"null",
            b"[]",
            b"{\"version\":1}",
            b"{\"version\":-1,\"assets\":{}}",
            &[0xff, 0xfe, 0x00, 0x01],
        ] {
            fs::write(&mpath, junk).unwrap();
            let _ = ProjectFolder::open(&root); // must not panic
        }
        // Deeply nested JSON must not overflow the stack.
        fs::write(&mpath, "[".repeat(100_000)).unwrap();
        assert!(ProjectFolder::open(&root).is_err());
    }

    #[test]
    fn a_link_inside_the_project_is_never_followed() {
        let d = tempfile::tempdir().unwrap();
        let outside = d.path().join("outside.wav");
        fs::write(&outside, b"private").unwrap();
        let mut f = ProjectFolder::create(d.path().join("L.backline")).unwrap();
        let src = d.path().join("in.wav");
        fs::write(&src, b"audio").unwrap();
        let a = f.import(&src, AssetKind::Audio, "in").unwrap();
        let p = f.abs_path(&a);
        fs::remove_file(&p).unwrap();
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&outside, &p).is_ok();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(&outside, &p).is_ok();
        if !made {
            eprintln!("skipped: this machine doesn't allow creating links");
            return;
        }
        assert!(f.resolve(&a).is_err());
        assert_eq!(f.verify(), vec![(a.id.clone(), AssetProblem::Missing)]);
        assert!(f.rename(&a.id, "moved").is_err());
        assert!(outside.exists());
    }
}
