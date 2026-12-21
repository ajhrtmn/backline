//! A pretend sound library for the page: names, tempos and keys with no
//! files behind them, so the browser can be seen and tried where there is no
//! disk to look through. The desktop app uses `bl-library`.

use bl_commands::library::{
    LibraryFolder, LibraryState, Sound, SoundLibrary, SoundPage, SoundQuery, MAX_PAGE,
};
use bl_loops::{fits_well, names};

const FOLDER: &str = "Demo sounds (names only)";

/// Folder, then names with their tempo and key as sample packs write them.
const PACKS: &[(&str, &[&str])] = &[
    (
        "Bass",
        &[
            "Round Bass_96_Em",
            "Picked Bass_120_Am",
            "Sub Pulse_140_Fm",
            "Slow Upright_72_C",
            "Octave Bass_124_Gm",
            "Fuzz Bass_132_D",
        ],
    ),
    (
        "Chords",
        &[
            "Warm Keys_90_Am",
            "Soft Organ_76_F",
            "Wide Pad_100_Dm",
            "Tape Piano_84_Bb",
            "Glass Bells_128_F#m",
            "Slow Strings_70_G",
            "Muted Guitar_118_E",
            "Open Strum_104_A",
        ],
    ),
    (
        "Drums/Loops",
        &[
            "Dusty Drum Loop_92",
            "Room Drum Loop_110",
            "Brush Drum Loop_78",
            "Tight Drum Loop_120",
            "Half Time Drum Loop_70",
            "Fast Drum Loop_174",
            "Shaker Loop_100",
            "Tambourine Loop_116",
        ],
    ),
    (
        "Drums/Hits",
        &[
            "Kick Deep",
            "Kick Short",
            "Snare Crack",
            "Snare Brush",
            "Hat Closed",
            "Hat Open",
            "Clap Room",
            "Rim Dry",
            "Tom Low",
            "Crash Dark",
        ],
    ),
    (
        "Voices",
        &[
            "Ooh Stack_96_C",
            "Whisper Loop_110_Am",
            "Choir Swell_80_Eb",
            "Vocal Chop_126_Bm",
        ],
    ),
];

pub struct DemoSounds(Vec<Sound>);

impl Default for DemoSounds {
    fn default() -> Self {
        let mut all: Vec<Sound> = PACKS
            .iter()
            .flat_map(|(place, names)| {
                names.iter().map(move |file| {
                    let mut facts = names::facts(file);
                    facts.one_shot = Some(facts.tempo.is_none());
                    facts.drums |= place.starts_with("Drums");
                    // Two bars of four, at its own tempo.
                    let seconds = facts.tempo.map_or(0.6, |t| 8.0 * 60.0 / t);
                    Sound {
                        path: format!("{FOLDER}/{place}/{file}.wav"),
                        name: (*file).to_owned(),
                        place: (*place).to_owned(),
                        seconds: Some(seconds),
                        facts,
                        favourite: false,
                    }
                })
            })
            .collect();
        all.sort_by_key(|s| s.name.to_lowercase());
        DemoSounds(all)
    }
}

const NO_FILES: &str = "the page has no files to look through: folders are for the desktop app";

impl SoundLibrary for DemoSounds {
    fn state(&self) -> LibraryState {
        LibraryState {
            folders: vec![LibraryFolder {
                path: FOLDER.into(),
                sounds: self.0.len(),
                missing: false,
                found: true,
            }],
            sounds: self.0.len(),
            revision: self.0.iter().filter(|s| s.favourite).count() as u64,
            ..Default::default()
        }
    }

    fn add_folder(&mut self, _: &str) -> Result<String, String> {
        Err(NO_FILES.into())
    }
    fn remove_folder(&mut self, _: &str) -> Result<String, String> {
        Err(NO_FILES.into())
    }
    fn rescan(&mut self) -> Result<(), String> {
        Err(NO_FILES.into())
    }

    fn search(&self, q: &SoundQuery) -> Result<SoundPage, String> {
        let words: Vec<String> = q.text.split_whitespace().map(str::to_lowercase).collect();
        let found: Vec<&Sound> = self
            .0
            .iter()
            .filter(|s| {
                let text = format!("{} {}", s.name, s.place).to_lowercase();
                words.iter().all(|w| text.contains(w))
                    && q.loops.is_none_or(|l| s.facts.is_loop() == l)
                    && q.fits.as_ref().is_none_or(|song| fits_well(&s.facts, song))
                    && (!q.favourites || s.favourite)
                    && q.folder.as_deref().is_none_or(|f| s.path.starts_with(f))
                    && q.tempo.is_none_or(|(lo, hi)| {
                        s.facts.tempo.is_some_and(|t| (lo..=hi).contains(&t))
                    })
                    && q.key.is_none_or(|k| s.facts.key == Some(k))
            })
            .collect();
        Ok(SoundPage {
            total: found.len(),
            sounds: found
                .into_iter()
                .skip(q.offset)
                .take(q.limit.min(MAX_PAGE))
                .cloned()
                .collect(),
        })
    }

    fn sound(&self, path: &str) -> Result<Option<Sound>, String> {
        Ok(self.0.iter().find(|s| s.path == path).cloned())
    }

    fn favourite(&mut self, path: &str, on: Option<bool>) -> Result<bool, String> {
        let s = self
            .0
            .iter_mut()
            .find(|s| s.path == path)
            .ok_or_else(|| format!("{path} isn't in the library"))?;
        s.favourite = on.unwrap_or(!s.favourite);
        Ok(s.favourite)
    }
}
