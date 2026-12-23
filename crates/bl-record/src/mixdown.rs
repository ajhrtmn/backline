//! The song's mix on its way to a WAV: 24-bit stereo, written beside where
//! it goes and moved there when it's whole, so there is never half a file
//! under the name you chose, and a file it replaces stays until then.

use crate::tape::full;
use crate::wav::{put_24, GrowingWav, Store};
use bl_assets::bwf::BextInfo;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// Quieter than this is silence at the end of the song: half a step of a
/// 16-bit file.
const SILENCE: f32 = 1.5e-5;
/// Bytes kept before they're written.
const HOLD: usize = 1 << 18;

/// The mix, being written.
pub struct Mixdown {
    wav: Option<GrowingWav<Box<dyn Store>>>,
    part: PathBuf,
    to: PathBuf,
    info: BextInfo,
    rate: u32,
    held: Vec<u8>,
    frames: u64,
    /// The end of the last frame that isn't silence.
    sounds_to: u64,
    peak: f32,
    /// It's under its own name.
    kept: bool,
}

/// What came of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Mixed {
    pub path: PathBuf,
    pub rate: u32,
    pub frames: u64,
    /// The loudest sample, 1.0 being as loud as the file goes.
    pub peak: f32,
}

/// `to` with ".wav" after it, unless it's there.
fn with_extension(to: &Path) -> PathBuf {
    let wav = |e: &std::ffi::OsStr| e.eq_ignore_ascii_case("wav") || e.eq_ignore_ascii_case("wave");
    if to.extension().is_some_and(wav) {
        return to.into();
    }
    let mut name = to.as_os_str().to_owned();
    name.push(".wav");
    name.into()
}

fn why(e: &io::Error) -> String {
    match e.kind() {
        _ if full(e) => "The disk is full, so the song wasn't exported.".into(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            "Backline may not write there. Choose another folder, or close the file if it's open in another program.".into()
        }
        _ => format!("The song couldn't be exported: {e}."),
    }
}

impl Mixdown {
    /// Begin a file for `to`. An error is in words. Without `replace`, a
    /// file that's there already is left alone, and said.
    pub fn start(to: &Path, replace: bool, rate: u32, info: BextInfo) -> Result<Mixdown, String> {
        Mixdown::start_on(to, replace, rate, info, &|p| {
            Ok(Box::new(File::create_new(p)?) as Box<dyn Store>)
        })
    }

    /// As [`Mixdown::start`], on whatever `open` gives (tests: a full disk).
    pub(crate) fn start_on(
        to: &Path,
        replace: bool,
        rate: u32,
        info: BextInfo,
        open: &dyn Fn(&Path) -> io::Result<Box<dyn Store>>,
    ) -> Result<Mixdown, String> {
        if to.as_os_str().is_empty() || to.file_name().is_none() || to.is_dir() {
            return Err("Give the file a name.".into());
        }
        let to = with_extension(to);
        let shown = to.file_name().unwrap_or_default().to_string_lossy();
        if to.is_dir() {
            return Err(format!("\"{shown}\" is a folder. Choose another name."));
        }
        if !replace && to.exists() {
            return Err(format!(
                "There's a \"{shown}\" there already. Choose another name, or add --replace."
            ));
        }
        let folder = match to.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        if !folder.is_dir() {
            return Err(format!("There's no folder \"{}\".", folder.display()));
        }
        // In the same folder, so that moving it is only a new name. Short:
        // the name asked for may be as long as names can be.
        let (part, store) = (1..=1_000)
            .find_map(|n| {
                let part = folder.join(format!(".backline-export-{n}.part"));
                match open(&part) {
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => None,
                    made => Some(made.map(|s| (part, s))),
                }
            })
            .unwrap_or_else(|| Err(io::ErrorKind::AlreadyExists.into()))
            .map_err(|e| why(&e))?;
        let mut m = Mixdown {
            wav: None,
            part,
            to,
            info,
            rate,
            held: Vec::with_capacity(HOLD + 65_536),
            frames: 0,
            sounds_to: 0,
            peak: 0.0,
            kept: false,
        };
        let wav = GrowingWav::start(store, rate.max(1), 2, &m.info).map_err(|e| why(&e))?;
        m.wav = Some(wav);
        Ok(m)
    }

    /// The next frames, left and right.
    pub fn add(&mut self, left: &[f32], right: &[f32]) -> Result<(), String> {
        for (i, (&l, &r)) in left.iter().zip(right).enumerate() {
            // As the file will have it: what isn't a number is silence.
            let loud = [l, r]
                .into_iter()
                .filter(|s| s.is_finite())
                .fold(0.0f32, |a, s| a.max(s.abs()));
            self.peak = self.peak.max(loud);
            if loud > SILENCE {
                self.sounds_to = self.frames + i as u64 + 1;
            }
            put_24(&[l, r], &mut self.held);
        }
        self.frames += left.len().min(right.len()) as u64;
        if self.held.len() >= HOLD {
            self.write()?;
        }
        Ok(())
    }

    fn write(&mut self) -> Result<(), String> {
        let Some(wav) = &mut self.wav else {
            return Err("The song wasn't exported.".into());
        };
        let done = wav.add(&self.held).map_err(|e| why(&e));
        self.held.clear();
        done
    }

    /// Frames of silence since the last sound.
    pub fn quiet_for(&self) -> u64 {
        self.frames - self.sounds_to
    }

    /// Everything is in: cut the silence after `song_end` (frames), and put
    /// the file where it goes.
    pub fn finish(mut self, song_end: u64) -> Result<Mixed, String> {
        self.write()?;
        let frames = self.frames.min(self.sounds_to.max(song_end));
        let Some(mut wav) = self.wav.take() else {
            return Err("The song wasn't exported.".into());
        };
        wav.shorten(frames)
            .and_then(|()| wav.finish(&self.info))
            .and_then(|()| std::fs::rename(&self.part, &self.to))
            .map_err(|e| why(&e))?;
        self.kept = true;
        Ok(Mixed {
            path: self.to.clone(),
            rate: self.rate,
            frames,
            peak: self.peak,
        })
    }
}

/// Given up, or it failed: nothing is left behind.
impl Drop for Mixdown {
    fn drop(&mut self) {
        self.wav = None; // closed first: Windows won't delete an open file
        if !self.kept {
            let _ = std::fs::remove_file(&self.part);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wav::tests::Filling;
    use std::sync::atomic::AtomicU64;
    use std::sync::Arc;

    fn begin(to: &Path) -> Result<Mixdown, String> {
        Mixdown::start(to, false, 48_000, BextInfo::default())
    }

    fn files(d: &Path) -> Vec<String> {
        let mut all: Vec<_> = std::fs::read_dir(d)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }

    #[test]
    fn a_mix_is_the_same_in_the_file_and_the_silence_after_it_is_cut() {
        let d = tempfile::tempdir().unwrap();
        let mut m = begin(&d.path().join("Song")).unwrap();
        let l: Vec<f32> = (0..500_000).map(|i| (i % 977) as f32 / 1_024.0).collect();
        let r: Vec<f32> = l.iter().map(|x| -x / 2.0).collect();
        for (a, b) in l.chunks(511).zip(r.chunks(511)) {
            m.add(a, b).unwrap();
        }
        let quiet = vec![SILENCE / 2.0; 4_000];
        m.add(&quiet, &quiet).unwrap();
        assert!(m.quiet_for() >= 4_000);
        assert_eq!(
            files(d.path()),
            [".backline-export-1.part"],
            "not there yet"
        );
        let done = m.finish(400_000).unwrap();
        assert_eq!(files(d.path()), ["Song.wav"]);
        assert_eq!(done.frames, 500_000);
        assert_eq!(done.peak, 976.0 / 1_024.0);
        let w = hound::WavReader::open(&done.path).unwrap();
        assert_eq!((w.spec().channels, w.spec().sample_rate), (2, 48_000));
        assert_eq!(w.spec().bits_per_sample, 24);
        let read: Vec<i32> = w.into_samples::<i32>().map(|s| s.unwrap()).collect();
        assert_eq!(read.len(), 1_000_000);
        let wrong = read.chunks(2).zip(l.iter().zip(&r)).find(|(f, (l, r))| {
            f[0] != (**l * 8_388_608.0) as i32 || f[1] != (**r * 8_388_608.0) as i32
        });
        assert_eq!(wrong, None);
    }

    #[test]
    fn silence_inside_the_song_stays_and_a_silent_song_keeps_its_length() {
        let d = tempfile::tempdir().unwrap();
        let mut m = begin(&d.path().join("a.wav")).unwrap();
        m.add(&[0.0; 3_000], &[0.0; 3_000]).unwrap();
        assert_eq!(m.finish(2_000).unwrap().frames, 2_000);
        // Asked for more than came: what there is.
        let mut m = begin(&d.path().join("b.wav")).unwrap();
        m.add(&[0.5; 10], &[0.5; 10]).unwrap();
        assert_eq!(m.finish(u64::MAX).unwrap().frames, 10);
        let m = begin(&d.path().join("c.wav")).unwrap();
        assert_eq!(m.finish(0).unwrap().frames, 0);
    }

    #[test]
    fn a_file_that_is_there_stays_until_the_new_one_is_whole() {
        let d = tempfile::tempdir().unwrap();
        let to = d.path().join("Song.wav");
        std::fs::write(&to, "mine").unwrap();
        let said = begin(&d.path().join("Song")).err().unwrap();
        assert!(said.contains("There's a \"Song.wav\""), "{said}");
        let again = || Mixdown::start(&to, true, 48_000, BextInfo::default()).unwrap();
        // Given up half way.
        let mut m = again();
        m.add(&[0.5; 9_000], &[0.5; 9_000]).unwrap();
        drop(m);
        assert_eq!(std::fs::read(&to).unwrap(), b"mine");
        assert_eq!(files(d.path()), ["Song.wav"]);
        let mut m = again();
        m.add(&[0.5; 9_000], &[0.5; 9_000]).unwrap();
        m.finish(0).unwrap();
        assert_eq!(hound::WavReader::open(&to).unwrap().duration(), 9_000);
        assert_eq!(files(d.path()), ["Song.wav"]);
    }

    #[test]
    fn places_a_file_cannot_go_are_said_in_words() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("Sub.wav")).unwrap();
        for (bad, says) in [
            (PathBuf::new(), "a name"),
            (d.path().to_path_buf(), "a name"),
            (d.path().join("Sub"), "is a folder"),
            (d.path().join("nowhere/Song.wav"), "no folder"),
            (d.path().join("x".repeat(300)).join("a.wav"), "no folder"),
        ] {
            let said = begin(&bad).err().unwrap();
            assert!(said.contains(says), "{bad:?}: {said}");
        }
        // A name too long for the disk is found out at the end, and nothing
        // is left behind.
        let mut m = begin(&d.path().join("x".repeat(300))).unwrap();
        m.add(&[0.5], &[0.5]).unwrap();
        assert!(m.finish(0).is_err());
        assert_eq!(files(d.path()), ["Sub.wav"]);
    }

    #[test]
    fn a_disk_that_fills_says_so_and_leaves_nothing() {
        for room in [0, 300, 690, 5_000, 2_000_000] {
            let d = tempfile::tempdir().unwrap();
            let left = Arc::new(AtomicU64::new(room));
            let open = |p: &Path| {
                let file = File::options()
                    .create_new(true)
                    .write(true)
                    .read(true)
                    .open(p)?;
                let room = left.clone();
                Ok(Box::new(Filling { file, room }) as Box<dyn Store>)
            };
            let to = d.path().join("Song.wav");
            let mix = || -> Result<Mixed, String> {
                let mut m = Mixdown::start_on(&to, false, 48_000, BextInfo::default(), &open)?;
                for _ in 0..1_000 {
                    m.add(&[0.5; 512], &[0.5; 512])?;
                }
                m.finish(0)
            };
            let said = mix().unwrap_err();
            assert!(said.contains("disk is full"), "{room}: {said}");
            assert!(files(d.path()).is_empty(), "{room}");
        }
    }

    #[test]
    fn sound_that_is_no_number_or_too_loud_does_no_harm() {
        let d = tempfile::tempdir().unwrap();
        let mut m = begin(&d.path().join("a")).unwrap();
        let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.5, -2.0];
        m.add(&bad, &[0.0; 5]).unwrap();
        m.add(&[0.1; 3], &[0.1]).unwrap(); // the shorter side counts
        let done = m.finish(0).unwrap();
        assert_eq!((done.peak, done.frames), (2.0, 6));
        let w = hound::WavReader::open(&done.path).unwrap();
        let left: Vec<i32> = w
            .into_samples::<i32>()
            .step_by(2)
            .map(|s| s.unwrap())
            .collect();
        assert_eq!(left[..5], [0, 0, 0, 8_388_607, -8_388_608]);
    }
}
