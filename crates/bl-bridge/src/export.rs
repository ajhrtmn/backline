//! The song's mix on its way to a WAV, across the bridge. The engine plays
//! it as fast as it can (engine/src/SongExport.h); the file is
//! [`bl_record::Mixdown`]'s.

use bl_assets::bwf::BextInfo;
use bl_record::{Mixdown, Mixed};
use std::path::{Path, PathBuf};

pub struct Export(Mixdown);

impl Export {
    pub fn add(&mut self, left: &[f32], right: &[f32]) -> Result<(), String> {
        self.0.add(left, right)
    }

    pub fn quiet_for(&self) -> u64 {
        self.0.quiet_for()
    }
}

pub(super) fn name(title: &str) -> String {
    let name = bl_assets::safe_file_name(title);
    let name = if name.is_empty() { "Song" } else { &name };
    format!("{name}.wav")
}

/// `root`: the song's folder, if it has one.
pub(super) fn start(
    path: &str,
    root: Option<&Path>,
    replace: bool,
    rate: u32,
    info: BextInfo,
) -> Result<Export, String> {
    let mut to = PathBuf::from(path);
    if to.is_relative() {
        to = match root.and_then(Path::parent) {
            Some(beside) => beside.join(to),
            None => return Err("Say which folder the file goes in.".into()),
        };
    }
    Mixdown::start(&to, replace, rate, info).map(Export)
}

pub fn finish_export(e: Box<Export>, song_end: u64, silent: u32) -> Result<String, String> {
    e.0.finish(song_end).map(|m| said(&m, silent))
}

/// "Exported "Song.wav": 3:42, 48 kHz, 24-bit", and what you'd want to know.
fn said(m: &Mixed, silent: u32) -> String {
    let name = m.path.file_name().unwrap_or_default().to_string_lossy();
    let seconds = m.frames.div_ceil(u64::from(m.rate.max(1)));
    let mut s = format!(
        "Exported \"{name}\": {}:{:02}, {} kHz, 24-bit",
        seconds / 60,
        seconds % 60,
        f64::from(m.rate) / 1_000.0
    );
    if m.peak > 1.0 {
        let over = 20.0 * f64::from(m.peak).log10();
        s += &format!(
            ". It's {:.1} dB too loud, so its peaks are cut off: turn the master down and export again",
            over.max(0.1)
        );
    }
    match silent {
        0 => {}
        1 => s += ". One sound's file is missing, so it's silent there",
        n => s += &format!(". {n} sounds' files are missing, so they're silent there"),
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_says_is_what_you_would_want_to_know() {
        let mut m = Mixed {
            path: "/a/My Mix.wav".into(),
            rate: 44_100,
            frames: 44_100 * 222 - 10,
            peak: 0.9,
        };
        assert_eq!(
            said(&m, 0),
            "Exported \"My Mix.wav\": 3:42, 44.1 kHz, 24-bit"
        );
        m.peak = 1.2;
        assert!(said(&m, 0).contains("1.6 dB too loud"));
        m.peak = 1.000_01;
        assert!(said(&m, 2).contains("0.1 dB too loud"));
        assert!(said(&m, 2).contains("2 sounds' files are missing"));
        assert!(said(&m, 1).contains("One sound's"));
    }

    #[test]
    fn a_name_alone_goes_beside_the_song_and_titles_make_good_names() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("Song.backline");
        std::fs::create_dir(&root).unwrap();
        let begin = |path: &str, root| start(path, root, false, 48_000, BextInfo::default());
        assert!(begin("mix", None).is_err());
        let e = begin("mix", Some(&root)).unwrap();
        assert!(finish_export(Box::new(e), 0, 0)
            .unwrap()
            .contains("mix.wav"));
        assert!(d.path().join("mix.wav").exists());
        for (title, named) in [("My Song", "My Song.wav"), ("a/b:c", "")] {
            let n = name(title);
            assert!(named.is_empty() || n == named);
            assert!(!n.contains(['/', ':', '\\']), "{n}");
        }
        assert!(name("").len() > 4);
    }
}
