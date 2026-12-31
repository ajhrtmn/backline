//! Window commands: they change how one window behaves, not the song, so
//! they never reach the command log or the undo history. A window runs a
//! line through [`window_command`] first; the CLI and scripts, which have
//! no window, get a plain refusal from the registry entry.

use crate::{args::Args, registry::CommandSpec, CommandError, Result};

/// Where in the song's life to go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryTo {
    /// The song as it is.
    Now,
    Back,
    Forward,
    /// A Version's name, or a mark's own word.
    Mark(String),
}

/// What's asked of the tracks' headers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadersAsk {
    /// These parts in this order, or a ready-made set, as typed.
    Parts(Vec<String>),
    /// In points.
    Width(u32),
    /// Tracks are as high as their headers need, or not, or the other way.
    Fit(Option<bool>),
    /// Arrange them by hand, or stop.
    Arrange(Option<bool>),
}

/// What's asked of looks: colours, headers and caps, kept and passed on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookAsk {
    /// Keep how the window looks now, under this name.
    Save(String),
    Delete(String),
    /// Write one to a file (`None`: how it looks now), there or where asked.
    Share {
        name: Option<String>,
        to: Option<String>,
    },
    /// Show the look in a file (`None`: ask which).
    Open(Option<String>),
    /// Keep the look that's being shown.
    Keep,
    /// Put back what was there before it, or before the last change.
    Back,
}

/// How loud you hear it: tenths of a dB, 0 or under; `None` is off.
pub type ListeningLevel = Option<i32>;

/// What's asked of the "No sound" window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundAsk {
    /// Open or close it.
    Show(Option<bool>),
    /// Whether the test tone was heard.
    Heard(bool),
}

/// What's asked of the listening level, which is this computer's and changes
/// nothing in the song.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListenAsk {
    /// Say where it is.
    Where,
    To(ListeningLevel),
    /// Back to the level before this one.
    Back,
    /// The level on one of the buttons, counted from 0.
    Button(usize),
    /// Put a level on a button (`None`: the one that's heard now).
    Save(usize, Option<ListeningLevel>),
    /// Whether you hear yourself through the computer's own speakers.
    OnSpeakers(Option<bool>),
}

/// How many levels have a button and a key.
pub const LISTENING_BUTTONS: usize = 4;

/// "-10", "0 dB" or "off".
fn listening_level(a: &Args, i: usize) -> Result<ListeningLevel> {
    let word = a.at(i).trim();
    if word.eq_ignore_ascii_case("off") {
        return Ok(None);
    }
    let number = word.to_ascii_lowercase();
    let db = number.trim_end_matches("db").trim().parse::<f64>().ok();
    match db.filter(|db| (-60.0..=0.0).contains(db)) {
        Some(db) => Ok(Some((db * 10.0).round() as i32)),
        None => Err(a.wrong(format!(
            "a listening level is -60 to 0 dB, or off, not \"{word}\": it only turns down"
        ))),
    }
}

/// A button, 1 to 4 as typed.
fn listening_button(a: &Args) -> Result<usize> {
    let n = a.at(0).trim().parse::<usize>().ok();
    n.filter(|n| (1..=LISTENING_BUTTONS).contains(n))
        .map(|n| n - 1)
        .ok_or_else(|| {
            a.wrong(format!(
                "the buttons are 1 to {LISTENING_BUTTONS}, not \"{}\"",
                a.at(0)
            ))
        })
}

/// A change to the window that ran the command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowChange {
    /// What's wrong with the song's files, shown, hidden or flipped.
    Mending(Option<bool>),
    /// The same for what Clean up found, and the bin.
    Cleaning(Option<bool>),
    /// The "No sound" window: what the way from the song to your ears is like.
    SoundCheck(SoundAsk),
    /// The window with the plugins that are off on this computer.
    PluginsOff(Option<bool>),
    /// Give a plugin back, or switch it off, on this computer.
    TurnPlugin {
        plugin: String,
        on: bool,
    },
    /// Put the window back as it's made (false: as it was before that).
    Standard(bool),
    /// The History lane shown, hidden or flipped.
    History(Option<bool>),
    /// See and hear the song as it was at a mark.
    HistoryAt(HistoryTo),
    /// The lane shows sections to choose from, or marks.
    HistoryComp(Option<bool>),
    /// Musical typing on (`Some(true)`), off, or toggled (`None`).
    MusicalTyping(Option<bool>),
    /// Step input on, off or toggled, and the step length in ticks if given.
    StepInput {
        on: Option<bool>,
        length: Option<i64>,
    },
    /// Turn the last minute played into a MIDI clip at the edit cursor.
    Capture,
    /// How many minutes of armed inputs are kept in memory: 0 is none,
    /// `None` asks.
    CaptureKeep(Option<u32>),
    /// The piano roll window on (for the selected MIDI clip), off or toggled.
    PianoRoll(Option<bool>),
    /// The ruler's tempo and meter row shown, hidden or flipped.
    TempoRow(Option<bool>),
    /// What every fader looks like: its cap and that one's colour, as typed.
    FaderCap {
        cap: Option<String>,
        colour: Option<String>,
    },
    /// Wear a theme, or show the pictures to choose from.
    Theme(Option<String>),
    /// Controls in their track's colour.
    TrackColours(Option<bool>),
    Look(LookAsk),
    /// What tracks' headers have on them, and how big they are.
    Headers(HeadersAsk),
    /// Show or hide the row of sections; `None` is the other way from now.
    SectionRow(Option<bool>),
    /// Write what's done in the window's corner, for whoever watches.
    ShowActions(Option<bool>),
    /// List this computer's MIDI inputs.
    MidiInputs,
    /// Switch MIDI input `device` (1-based; `None` = all) on, off or over.
    MidiInput {
        device: Option<u16>,
        on: Option<bool>,
    },
    /// Chord pads open, closed or toggled, with any voicing changes.
    ChordPads {
        on: Option<bool>,
        sevenths: Option<bool>,
        inversion: Option<u8>,
        octave: Option<i8>,
    },
    /// Open a plugin's window (ADR-0006): `track` as typed ("master" for
    /// the master), `slot` 1-based for an insert, `None` for the instrument.
    OpenPlugin {
        track: String,
        slot: Option<u16>,
    },
    /// An installed plugin whose settings didn't load (ADR-0006): look for
    /// them again, or `keep` the plugin as it is from here on.
    LostSettings {
        track: String,
        slot: Option<u16>,
        keep: bool,
    },
    /// Low latency mode on, off or flipped; `auto` turns it on by itself
    /// while a track is armed.
    LowLatency {
        on: Option<bool>,
        auto: Option<bool>,
    },
    /// Bounce or freeze something, or unfreeze it: [`crate::to_print`] says
    /// what this very line comes to in the song.
    Print,
    /// Give up the bounce or freeze being made, and those waiting.
    StopPrinting,
    /// Stop comparing.
    CompareClose,
    /// Hear one side of what's compared, the difference, or the song again;
    /// `None` flips between the two sides.
    CompareListen(Option<bl_dsp::deck::Hear>),
    /// The two sides as loud as each other, or as they are (`None`: flip).
    CompareMatch(Option<bool>),
    /// Hear the song with and without this plugin or setting: what `compare`
    /// calls the side without it.
    CompareWithout(String),
    /// Hidden tracks shown in the window, left out, or flipped.
    HiddenTracks(Option<bool>),
    /// Hear one take in place of what's on its track (`None`: stop). Names
    /// as typed.
    Listen {
        track: String,
        take: Option<String>,
    },
    /// A track's take lanes open, folded or flipped.
    TakeLanes {
        track: String,
        on: Option<bool>,
    },
    /// A track's (or "master") automation lanes open, folded or flipped.
    AutoLanes {
        track: String,
        on: Option<bool>,
    },
    /// What a strip's controls write while the song plays ("master" and
    /// "all" too); `None` asks.
    AutoMode {
        track: String,
        mode: Option<bl_edit::writing::WriteMode>,
    },
    /// Whether automation follows clips; `None` flips it.
    AutoFollow(Option<bool>),
    /// Write where controls stand into their lanes: one, a strip's, or all
    /// that were moved. `rest` goes on to `auto.fill`.
    Snapshot {
        track: Option<String>,
        setting: Option<String>,
        rest: String,
    },
    /// The start page open, closed or flipped.
    Start(Option<bool>),
    /// Begin a new song, from a template if one is named.
    NewSong(Option<String>),
    /// Open a song's folder (`None`: ask which), going back to a Version
    /// (id or name) if given.
    OpenSong {
        path: Option<String>,
        version: Option<String>,
    },
    /// Take a song off the start page's list.
    ForgetSong(String),
    /// The whole song's mix to a WAV (`None`: ask where it goes).
    ExportSong {
        path: Option<String>,
        replace: bool,
    },
    StopExport,
    /// Hear a sound in the song's key and tempo.
    PreviewPlay(String),
    PreviewStop,
    /// The preview's own level, tenths of a dB.
    PreviewLevel(i32),
    Listening(ListenAsk),
    /// What previews and dropped sounds follow (`None` leaves it be).
    PreviewFollow {
        key: Option<bool>,
        tempo: Option<bool>,
    },
    /// Set how much this computer plays live (units), or measure it again.
    Budget(Option<u32>),
    /// Open the explainer card for a topic (`compressor.ratio`), or close it.
    Explain(Option<String>),
    /// The Settings window open, closed or flipped.
    Settings(Option<bool>),
    /// Play, stop, record, or move the playhead.
    Transport(TransportAsk),
    /// Select a stretch of time; places and tracks as typed.
    SelectTime {
        from: String,
        to: String,
        tracks: Option<String>,
    },
    /// Let go of the time selection.
    SelectNone,
    /// Change the audio device setup; every part left out stays.
    Audio(AudioChange),
}

/// What the transport is asked to do. Playing changes nothing in the song,
/// so these are never logged or undone; a window without an engine (the
/// web page) says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportAsk {
    Play,
    Stop,
    Toggle,
    /// Record: the armed tracks, or a track or stack as typed. While playing
    /// it punches in, and out again.
    Record(Option<String>),
    /// Back to the start of the song.
    Start,
    /// Move the playhead to a place, as typed (see [`crate::song_place`]).
    Goto(String),
    /// Keep the playhead in sight; `None` flips it.
    Follow(Option<bool>),
}

/// What `audio` asks of the audio device (plan §2s).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AudioChange {
    /// Driver type (e.g. ALSA, CoreAudio, ASIO).
    pub driver: Option<String>,
    pub input: Option<String>,
    pub output: Option<String>,
    pub rate: Option<u32>,
    pub buffer: Option<u32>,
    /// Play the test tone on the outputs.
    pub tone: bool,
    /// Open the system's page where Backline is allowed the microphone.
    pub allow: bool,
}

impl AudioChange {
    /// Nothing asked: the command just opens the audio settings.
    pub fn is_empty(&self) -> bool {
        *self == AudioChange::default()
    }
}

/// If `line` is a window command, what it asks the window to do (or why
/// it can't); `None` for every other line.
pub fn window_command(line: &str) -> Option<Result<WindowChange>> {
    let words = match crate::syntax::words(line) {
        Ok(w) => w,
        Err(_) => return None,
    };
    let (name, rest) = words.split_first()?;
    let spec = crate::find_command(&name.text)?;
    // By name: a `const` slice has no single address to compare.
    let mut window = SPECS.iter().chain(crate::printing::SPECS);
    if !window.any(|s| s.name == spec.name) {
        return None;
    }
    Some(Args::parse(spec, rest).and_then(|a| {
        match spec.name {
            "keys.musical" => Ok(WindowChange::MusicalTyping(match a.get(0) {
                None => None,
                Some(w) => Some(on_off(spec, w)?),
            })),
            "capture" => Ok(WindowChange::Capture),
            "capture.keep" => Ok(WindowChange::CaptureKeep(match a.get(0) {
                None => None,
                Some(w) if w.eq_ignore_ascii_case("off") => Some(0),
                Some(_) => {
                    let minutes = a.number(0, "how far back")?;
                    if !(1.0..=f64::from(MOST_KEPT)).contains(&minutes) {
                        return Err(a.wrong(format!("1 to {MOST_KEPT} minutes, or off")));
                    }
                    Some(minutes.round() as u32)
                }
            })),
            "midi.inputs" => Ok(WindowChange::MidiInputs),
            "midi.input" => Ok(WindowChange::MidiInput {
                device: match a.at(0).trim() {
                    w if w.eq_ignore_ascii_case("all") => None,
                    w => Some(w.parse::<u16>().ok().filter(|n| *n >= 1).ok_or_else(|| {
                        CommandError::Usage {
                            message: format!(
                                "a MIDI input is its number from midi.inputs, or all, not \"{w}\""
                            ),
                            usage: spec.usage.into(),
                        }
                    })?),
                },
                on: a.get(1).map(|w| on_off(spec, w)).transpose()?,
            }),
            "mend.window" => Ok(WindowChange::Mending(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "clean.window" => Ok(WindowChange::Cleaning(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "plugins.check" => Ok(WindowChange::PluginsOff(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "plugin.on" | "plugin.off" => Ok(WindowChange::TurnPlugin {
                plugin: a.at(0).trim().to_owned(),
                on: spec.name == "plugin.on",
            }),
            "sound.check" => Ok(WindowChange::SoundCheck(
                match a.get(0).map(str::to_ascii_lowercase).as_deref() {
                    Some("heard") => SoundAsk::Heard(true),
                    Some("silent") => SoundAsk::Heard(false),
                    Some(w) => SoundAsk::Show(Some(on_off(spec, w)?)),
                    None => SoundAsk::Show(None),
                },
            )),
            "view.standard" => match a.get(0).map(str::to_ascii_lowercase).as_deref() {
                None => Ok(WindowChange::Standard(true)),
                Some("back") => Ok(WindowChange::Standard(false)),
                Some(w) => Err(CommandError::Usage {
                    message: format!("say back, or nothing, not \"{w}\""),
                    usage: spec.usage.into(),
                }),
            },
            "start" => Ok(WindowChange::Start(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "song.new" => Ok(WindowChange::NewSong(
                a.flag("template").map(|t| t.trim().to_owned()),
            )),
            "song.open" => Ok(WindowChange::OpenSong {
                path: a.get(0).map(str::to_owned),
                version: a.flag("version").map(str::to_owned),
            }),
            "song.export" if a.has("stop") => Ok(WindowChange::StopExport),
            "song.export" => Ok(WindowChange::ExportSong {
                path: a.get(0).map(str::to_owned),
                replace: a.has("replace"),
            }),
            "song.forget" => Ok(WindowChange::ForgetSong(a.at(0).to_owned())),
            "loop.play" => Ok(WindowChange::PreviewPlay(a.at(0).to_owned())),
            "loop.stop" => Ok(WindowChange::PreviewStop),
            "loop.level" => {
                let db = a.number(0, "the preview's level")?;
                if !(-60.0..=6.0).contains(&db) {
                    return Err(a.wrong("the preview's level is -60 (off) to 6 dB"));
                }
                Ok(WindowChange::PreviewLevel((db * 10.0).round() as i32))
            }
            "listening" => Ok(WindowChange::Listening(match a.get(0) {
                None => ListenAsk::Where,
                Some(w) if w.trim().eq_ignore_ascii_case("back") => ListenAsk::Back,
                Some(_) => ListenAsk::To(listening_level(&a, 0)?),
            })),
            "listening.button" => Ok(WindowChange::Listening(ListenAsk::Button(
                listening_button(&a)?,
            ))),
            "listening.save" => Ok(WindowChange::Listening(ListenAsk::Save(
                listening_button(&a)?,
                a.get(1).map(|_| listening_level(&a, 1)).transpose()?,
            ))),
            "listening.speakers" => Ok(WindowChange::Listening(ListenAsk::OnSpeakers(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            ))),
            "loop.follow" => {
                let on = Some(on_off(spec, a.at(1))?);
                match a.at(0).to_ascii_lowercase().as_str() {
                    "key" => Ok(WindowChange::PreviewFollow {
                        key: on,
                        tempo: None,
                    }),
                    "tempo" => Ok(WindowChange::PreviewFollow {
                        key: None,
                        tempo: on,
                    }),
                    "both" => Ok(WindowChange::PreviewFollow { key: on, tempo: on }),
                    w => Err(a.wrong(format!("follow the key, the tempo or both, not \"{w}\""))),
                }
            }
            "pads" => Ok(WindowChange::ChordPads {
                on: a.get(0).map(|w| on_off(spec, w)).transpose()?,
                sevenths: a.flag("sevenths").map(|w| on_off(spec, w)).transpose()?,
                inversion: small(spec, a.flag("inversion"), 0, 3, "an inversion")?.map(|n| n as u8),
                octave: small(spec, a.flag("octave"), 0, 8, "an octave")?.map(|n| n as i8),
            }),
            "insert.settings" => Ok(WindowChange::LostSettings {
                track: a.at(0).to_owned(),
                slot: Some(insert_slot(spec, a.at(1))?),
                keep: from_defaults(spec, a.at(2))?,
            }),
            "instrument.settings" => Ok(WindowChange::LostSettings {
                track: a.at(0).to_owned(),
                slot: None,
                keep: from_defaults(spec, a.at(1))?,
            }),
            "insert.open" => Ok(WindowChange::OpenPlugin {
                track: a.at(0).to_owned(),
                slot: Some(insert_slot(spec, a.at(1))?),
            }),
            "take.listen" => Ok(WindowChange::Listen {
                track: a.at(0).to_owned(),
                take: a
                    .get(1)
                    .filter(|t| !t.trim().eq_ignore_ascii_case("off"))
                    .map(str::to_owned),
            }),
            "take.lanes" => Ok(WindowChange::TakeLanes {
                track: a.at(0).to_owned(),
                on: a.get(1).map(|w| on_off(spec, w)).transpose()?,
            }),
            "auto.lanes" => Ok(WindowChange::AutoLanes {
                track: a.at(0).to_owned(),
                on: a.get(1).map(|w| on_off(spec, w)).transpose()?,
            }),
            "auto.follow" => Ok(WindowChange::AutoFollow(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "auto.snapshot" => {
                let word = |f: &str| match a.flag(f) {
                    Some(v) => format!(" --{f} {}", crate::quote(v)),
                    None => String::new(),
                };
                Ok(WindowChange::Snapshot {
                    track: a.get(0).map(str::to_owned),
                    setting: a.get(1).map(str::to_owned),
                    rest: word("shape") + &word("over"),
                })
            }
            "auto.mode" => Ok(WindowChange::AutoMode {
                track: a.at(0).to_owned(),
                mode: match a.get(1) {
                    None => None,
                    Some(w) => Some(bl_edit::writing::WriteMode::parse(w).ok_or_else(|| {
                        CommandError::Usage {
                            message: format!(
                                "a mode is read, touch, latch, write or trim, not \"{w}\""
                            ),
                            usage: spec.usage.into(),
                        }
                    })?),
                },
            }),
            "track.freeze" | "track.bounce" | "clip.bounce" | "range.bounce" => {
                Ok(WindowChange::Print)
            }
            "bounce.stop" => Ok(WindowChange::StopPrinting),
            "compare.close" => Ok(WindowChange::CompareClose),
            "history" => Ok(WindowChange::History(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "history.at" => Ok(WindowChange::HistoryAt(match a.at(0).trim() {
                "now" => HistoryTo::Now,
                what => HistoryTo::Mark(what.into()),
            })),
            "history.comp" => Ok(WindowChange::HistoryComp(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "history.back" => Ok(WindowChange::HistoryAt(HistoryTo::Back)),
            "history.forward" => Ok(WindowChange::HistoryAt(HistoryTo::Forward)),
            "compare.listen" => {
                use bl_dsp::deck::Hear;
                let what = a.get(0).map(|w| match w.to_ascii_lowercase().as_str() {
                    "a" => Ok(Some(Hear::A)),
                    "b" => Ok(Some(Hear::B)),
                    "difference" | "diff" | "null" => Ok(Some(Hear::Difference)),
                    "off" | "song" => Ok(Some(Hear::Song)),
                    "flip" => Ok(None),
                    _ => Err(a.wrong(format!("say a, b, difference, off or flip, not \"{w}\""))),
                });
                Ok(WindowChange::CompareListen(what.transpose()?.flatten()))
            }
            "compare.match" => Ok(WindowChange::CompareMatch(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "compare.without" => {
                let words: Vec<String> =
                    (0..3).filter_map(|i| a.get(i)).map(crate::quote).collect();
                Ok(WindowChange::CompareWithout(format!(
                    "without {}",
                    words.join(" ")
                )))
            }
            "tracks.hidden" => Ok(WindowChange::HiddenTracks(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "explain" => match a.get(0) {
                None => Ok(WindowChange::Explain(None)),
                Some(_) => Ok(WindowChange::Explain(Some(explained(&a)?.topic()))),
            },
            "settings" => Ok(WindowChange::Settings(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "audio" => {
                let name = |f: &str| -> Result<Option<String>> {
                    match a.flag(f).map(str::trim) {
                        None => Ok(None),
                        Some(v)
                            if v.is_empty()
                                || v.chars().count() > 200
                                || v.chars().any(char::is_control) =>
                        {
                            Err(CommandError::Usage {
                                message: format!(
                                    "give --{f} a name as the Settings window lists it"
                                ),
                                usage: spec.usage.into(),
                            })
                        }
                        Some(v) => Ok(Some(v.to_owned())),
                    }
                };
                let number = |f: &str, lo: u32, hi: u32| -> Result<Option<u32>> {
                    match a.flag(f) {
                        None => Ok(None),
                        Some(v) => v
                            .trim()
                            .trim_end_matches("Hz")
                            .trim_end_matches("hz")
                            .trim()
                            .parse::<u32>()
                            .ok()
                            .filter(|n| (lo..=hi).contains(n))
                            .map(Some)
                            .ok_or_else(|| CommandError::Usage {
                                message: format!("--{f} takes a whole number from {lo} to {hi}"),
                                usage: spec.usage.into(),
                            }),
                    }
                };
                Ok(WindowChange::Audio(AudioChange {
                    driver: name("driver")?,
                    input: name("input")?,
                    output: name("output")?,
                    rate: number("rate", 8_000, 768_000)?,
                    buffer: number("buffer", 16, 8_192)?,
                    tone: a.has("tone"),
                    allow: a.has("allow"),
                }))
            }
            "budget" => Ok(WindowChange::Budget(match a.get(0).map(str::trim) {
                None | Some("auto") | Some("measure") => None,
                Some(w) => Some(
                    w.parse::<u32>()
                        .ok()
                        .filter(|u| (16..=1_000_000).contains(u))
                        .ok_or_else(|| CommandError::Usage {
                            message: "give a budget from 16 to 1000000 units, or auto".into(),
                            usage: spec.usage.into(),
                        })?,
                ),
            })),
            "lowlatency" => Ok(WindowChange::LowLatency {
                on: a.get(0).map(|w| on_off(spec, w)).transpose()?,
                auto: a.flag("auto").map(|w| on_off(spec, w)).transpose()?,
            }),
            "instrument.open" => Ok(WindowChange::OpenPlugin {
                track: a.at(0).to_owned(),
                slot: None,
            }),
            "transport.play" => Ok(WindowChange::Transport(TransportAsk::Play)),
            "transport.stop" => Ok(WindowChange::Transport(TransportAsk::Stop)),
            "transport.toggle" => Ok(WindowChange::Transport(TransportAsk::Toggle)),
            "transport.record" => Ok(WindowChange::Transport(TransportAsk::Record(
                a.get(0).map(str::to_owned),
            ))),
            "transport.start" => Ok(WindowChange::Transport(TransportAsk::Start)),
            "transport.goto" => Ok(WindowChange::Transport(TransportAsk::Goto(place(&a, 0)?))),
            "transport.follow" => Ok(WindowChange::Transport(TransportAsk::Follow(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            ))),
            "select.range" => Ok(WindowChange::SelectTime {
                from: place(&a, 0)?,
                to: place(&a, 1)?,
                tracks: a.flag("tracks").map(str::to_owned),
            }),
            "select.clear" => Ok(WindowChange::SelectNone),
            "tempo.row" => Ok(WindowChange::TempoRow(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "fader.cap" => {
                let colour = a.flag("colour").or(a.flag("color")).map(str::to_owned);
                let cap = a.get(0).map(str::to_owned);
                if cap.is_none() && colour.is_none() {
                    return Err(a.wrong("name a cap, or a colour with --colour"));
                }
                Ok(WindowChange::FaderCap { cap, colour })
            }
            "theme" => Ok(WindowChange::Theme(a.get(0).map(str::to_owned))),
            "theme.tracks" => Ok(WindowChange::TrackColours(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "look.save" => Ok(WindowChange::Look(LookAsk::Save(a.at(0).to_owned()))),
            "look.delete" => Ok(WindowChange::Look(LookAsk::Delete(a.at(0).to_owned()))),
            "look.share" => Ok(WindowChange::Look(LookAsk::Share {
                name: a.get(0).map(str::to_owned),
                to: a.flag("to").map(str::to_owned),
            })),
            "look.open" => Ok(WindowChange::Look(LookAsk::Open(
                a.get(0).map(str::to_owned),
            ))),
            "look.keep" => Ok(WindowChange::Look(LookAsk::Keep)),
            "look.back" => Ok(WindowChange::Look(LookAsk::Back)),
            "header.parts" => {
                let parts = (0..a.count()).map(|i| a.at(i).to_owned()).collect();
                Ok(WindowChange::Headers(HeadersAsk::Parts(parts)))
            }
            "header.width" => {
                let w = a.number(0, "the width")?;
                Ok(WindowChange::Headers(HeadersAsk::Width(
                    w.clamp(0.0, 1e4) as u32
                )))
            }
            "header.arrange" => Ok(WindowChange::Headers(HeadersAsk::Arrange(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            ))),
            "header.fit" => Ok(WindowChange::Headers(HeadersAsk::Fit(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            ))),
            "section.row" => Ok(WindowChange::SectionRow(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "actions.show" => Ok(WindowChange::ShowActions(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "roll" => Ok(WindowChange::PianoRoll(
                a.get(0).map(|w| on_off(spec, w)).transpose()?,
            )),
            "step.input" => Ok(WindowChange::StepInput {
                on: a.get(0).map(|w| on_off(spec, w)).transpose()?,
                length: match a.flag("length") {
                    None => None,
                    Some(l) => Some(
                        crate::notes::parse_ticks(l)
                            .filter(|t| (1..=bl_model::TICKS_PER_QUARTER * 16).contains(t))
                            .ok_or_else(|| CommandError::Usage {
                                message: format!(
                                    "a step is 1 tick (1t) to 16 beats long, not \"{l}\""
                                ),
                                usage: spec.usage.into(),
                            })?,
                    ),
                },
            }),
            _ => Err(CommandError::Failed(format!(
                "{} isn't a window command",
                spec.name
            ))),
        }
    }))
}

/// A place in the song as typed, if it could be one. Where it is depends
/// on the song's tempo, meter and rate, so the window works that out.
fn place(a: &Args, i: usize) -> Result<String> {
    let any = bl_edit::Grid::steady(
        bl_edit::Division::Quarter,
        120.0,
        bl_model::Meter { beats: 32, unit: 4 },
        48_000,
    );
    let text = a.at(i).trim();
    crate::song_place(text, &any)
        .map(|_| text.to_owned())
        .ok_or_else(|| {
            a.wrong(format!(
                "a place in the song looks like 5.1 (bar and beat), 2.5s, 1:02.5 or a sample count, not \"{text}\""
            ))
        })
}

fn no_engine() -> CommandError {
    CommandError::Failed("playback and recording run in the Backline app".into())
}

fn no_selection() -> CommandError {
    CommandError::Failed(
        "a time selection is made in a Backline window; give range commands --from and --to".into(),
    )
}

fn no_window() -> CommandError {
    CommandError::Failed("this opens in a Backline window".into())
}

fn no_export() -> CommandError {
    CommandError::Failed("exporting renders in the Backline app".into())
}

fn no_listening() -> CommandError {
    CommandError::Failed("the listening level is a Backline window's".into())
}

fn no_preview() -> CommandError {
    CommandError::Failed("previews play in a Backline window".into())
}

/// The one card the words name; if several do, which they are.
fn explained(a: &Args) -> Result<bl_explain::Card<'static>> {
    let words = (0..4)
        .filter_map(|i| a.get(i))
        .collect::<Vec<_>>()
        .join(" ");
    let found = bl_explain::search(&words);
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err(CommandError::Failed(format!(
            "nothing explains \"{words}\"; explain lists what there is"
        ))),
        many => {
            let topics: Vec<String> = many.iter().map(bl_explain::Card::topic).collect();
            Err(CommandError::Failed(format!(
                "\"{words}\" is in several places; pick one: {}",
                topics.join(", ")
            )))
        }
    }
}

/// A typed insert slot, from 1.
fn insert_slot(spec: &CommandSpec, typed: &str) -> Result<u16> {
    let most = bl_model::MAX_INSERTS as i64;
    let slot = small(spec, Some(typed), 1, most, "an insert slot")?;
    Ok(slot.unwrap_or(1) as u16)
}

/// `again` (false) or `defaults` (true).
fn from_defaults(spec: &CommandSpec, typed: &str) -> Result<bool> {
    match typed {
        "again" => Ok(false),
        "defaults" => Ok(true),
        _ => Err(CommandError::Usage {
            message: format!("again or defaults, not \"{typed}\""),
            usage: spec.usage.into(),
        }),
    }
}

/// A whole number from `lo` to `hi`, if the flag was given.
fn small(spec: &CommandSpec, w: Option<&str>, lo: i64, hi: i64, what: &str) -> Result<Option<i64>> {
    let Some(w) = w else { return Ok(None) };
    w.trim()
        .parse::<i64>()
        .ok()
        .filter(|n| (lo..=hi).contains(n))
        .map(Some)
        .ok_or_else(|| CommandError::Usage {
            message: format!("{what} is a number from {lo} to {hi}, not \"{w}\""),
            usage: spec.usage.into(),
        })
}

/// The furthest back `capture.keep` goes, in minutes.
pub const MOST_KEPT: u32 = 60;

fn on_off(spec: &CommandSpec, w: &str) -> Result<bool> {
    match w.to_ascii_lowercase().as_str() {
        "on" | "yes" | "true" => Ok(true),
        "off" | "no" | "false" => Ok(false),
        _ => Err(CommandError::Usage {
            message: format!("\"{w}\" isn't on or off"),
            usage: spec.usage.into(),
        }),
    }
}

pub(crate) const SPECS: &[CommandSpec] = &[
CommandSpec {
    name: "history",
    aliases: &[],
    usage: "history [on|off]",
    summary: "Show or hide the History lane above the ruler: a row for each Alternate, a mark for each Version, bounce and export.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "history.at",
    aliases: &[],
    usage: "history.at <version|now>",
    summary: "See and hear the song as it was at a Version. Nothing is changed; now goes back to the song as it is.",
    positional: (1, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "history.comp",
    aliases: &[],
    usage: "history.comp [on|off]",
    summary: "Have the History lane show each Alternate's sections, to put a song together from: tap one or swipe along them.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "history.back",
    aliases: &[],
    usage: "history.back",
    summary: "See the song as it was one mark earlier in the History lane.",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "history.forward",
    aliases: &[],
    usage: "history.forward",
    summary: "See the song as it was one mark later in the History lane; after the last comes the song as it is.",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "compare.close",
    aliases: &[],
    usage: "compare.close",
    summary: "Stop comparing: the window shows the song by itself again.",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "compare.listen",
    aliases: &["ab"],
    usage: "compare.listen [a|b|difference|off|flip]",
    summary: "Hear one side of what's compared in place of the song, from the same spot, or only what differs. With no word it flips between A and B.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "compare.match",
    aliases: &[],
    usage: "compare.match [on|off]",
    summary: "Play the two sides of a comparison as loud as each other, or as they are.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "compare.without",
    aliases: &["hear.difference"],
    usage: "compare.without <track|master> <slot|instrument> [setting]",
    summary: "Hear the difference a plugin or one of its settings makes: its track with it and without it.",
    positional: (2, 3),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "mend.window",
    aliases: &["health"],
    usage: "mend.window [on|off]",
    summary: "Open or close the window that says what's wrong with the song's files, and mends it.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "clean.window",
    aliases: &[],
    usage: "clean.window [on|off]",
    summary: "Open or close the window with the sounds nothing uses, and the song's bin.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "plugins.check",
    aliases: &[],
    usage: "plugins.check [on|off]",
    summary: "Open or close the list of plugins that are switched off on this computer, with why, and a way to try each again.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "plugin.off",
    aliases: &[],
    usage: "plugin.off <plugin>",
    summary: "Switch an installed plugin off on this computer, in every song. The sound passes through and its settings stay in the song.",
    positional: (1, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "plugin.on",
    aliases: &[],
    usage: "plugin.on <plugin>",
    summary: "Try a plugin again that was switched off, by you or after a crash.",
    positional: (1, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "sound.check",
    aliases: &["no.sound", "nosound"],
    usage: "sound.check [on|off|heard|silent]",
    summary: "Open or close \"No sound\", which walks from the device to the song and mends what's in the way; heard and silent answer for its test tone.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "view.standard",
    aliases: &["standard.view"],
    usage: "view.standard [back]",
    summary: "Put the window back as it's made: panes, zoom, track heights, folds, rows. The song, your theme and your headers' parts stay. With back, as it was before.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "start",
    aliases: &["start.page"],
    usage: "start [on|off]",
    summary: "Open or close the start page: templates, recent songs and their Versions.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "song.new",
    aliases: &["new"],
    usage: "song.new [--template <template>]",
    summary: "Begin a new song in its own folder, empty or from a template (see templates).",
    positional: (0, 0),
    flags: &[("template", true)],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "song.open",
    aliases: &["open"],
    usage: "song.open [<folder>] [--version <name or id>]",
    summary: "Open a song's folder, or choose one. With --version it goes back to that Version, keeping the song as it was as another.",
    positional: (0, 1),
    flags: &[("version", true)],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "song.export",
    aliases: &["export"],
    usage: "song.export [<file>] [--replace] | --stop",
    summary: "Export the whole song as a 24-bit stereo WAV, as you hear it: mutes, solos and the master's plugins included, the click left out. You can go on working while it's made; --stop gives up.",
    positional: (0, 1),
    flags: &[("replace", false), ("stop", false)],
    run: |_, _, _| Err(no_export()),
},
CommandSpec {
    name: "song.forget",
    aliases: &[],
    usage: "song.forget <folder>",
    summary: "Take a song off the start page's list of recent songs. The song itself stays.",
    positional: (1, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "transport.play",
    aliases: &["play"],
    usage: "transport.play",
    summary: "Play from the playhead.",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| Err(no_engine()),
},
CommandSpec {
    name: "transport.stop",
    aliases: &["stop"],
    usage: "transport.stop",
    summary: "Stop playing or recording, and keep the takes.",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| Err(no_engine()),
},
CommandSpec {
    name: "transport.toggle",
    aliases: &[],
    usage: "transport.toggle",
    summary: "Play or stop (Space).",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| Err(no_engine()),
},
CommandSpec {
    name: "transport.record",
    aliases: &["record"],
    usage: "transport.record [track or stack]",
    summary: "Record the armed tracks from the playhead, or stop and keep the takes (R). On a stack: the armed tracks in it, or the one last selected there. While playing: punch in, and out again.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_engine()),
},
CommandSpec {
    name: "transport.start",
    aliases: &["rewind"],
    usage: "transport.start",
    summary: "Take the playhead back to the start of the song (Enter or Home).",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| Err(no_engine()),
},
CommandSpec {
    name: "transport.goto",
    aliases: &["goto"],
    usage: "transport.goto <position>",
    summary: "Move the playhead: 5.1 (bar and beat), 2.5s, 1:02.5 or a sample count.",
    positional: (1, 1),
    flags: &[],
    run: |_, _, _| Err(no_engine()),
},
CommandSpec {
    name: "transport.follow",
    aliases: &[],
    usage: "transport.follow [on|off]",
    summary: "Whether the view turns the page to keep the playhead in sight while playing.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_engine()),
},
CommandSpec {
    name: "select.range",
    aliases: &[],
    usage: "select.range <from> <to> [--tracks <track>..<track>|<track>|all]",
    summary: "Select a stretch of time across tracks (or drag with the select tool). range.split, range.delete and range.duplicate then act on it.",
    positional: (2, 2),
    flags: &[("tracks", true)],
    run: |_, _, _| Err(no_selection()),
},
CommandSpec {
    name: "select.clear",
    aliases: &[],
    usage: "select.clear",
    summary: "Let go of the time selection (Escape).",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| Err(no_selection()),
},
CommandSpec {
    name: "loop.play",
    aliases: &["preview"],
    usage: "loop.play <file>",
    summary: "Hear a sound in the song's key and tempo, starting on the next bar while the song plays. It isn't added to the song.",
    positional: (1, 1),
    flags: &[],
    run: |_, _, _| Err(no_preview()),
},
CommandSpec {
    name: "loop.stop",
    aliases: &[],
    usage: "loop.stop",
    summary: "Stop the preview.",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| Err(no_preview()),
},
CommandSpec {
    name: "loop.level",
    aliases: &[],
    usage: "loop.level <dB>",
    summary: "The preview's own level, -60 (off) to 6 dB. It never changes the mix.",
    positional: (1, 1),
    flags: &[],
    run: |_, _, _| Err(no_preview()),
},
CommandSpec {
    name: "listening",
    aliases: &["listening.level"],
    usage: "listening [<dB>|off|back]",
    summary: "How loud you hear everything, -60 to 0 dB or off: this computer's, not the song's. The mix, the meters and exports stay as they are. back goes to the level before (Alt+D).",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_listening()),
},
CommandSpec {
    name: "listening.button",
    aliases: &[],
    usage: "listening.button <1-4>",
    summary: "Listen at the level on this button of the bar (Alt+1 to Alt+4).",
    positional: (1, 1),
    flags: &[],
    run: |_, _, _| Err(no_listening()),
},
CommandSpec {
    name: "listening.save",
    aliases: &[],
    usage: "listening.save <1-4> [<dB>|off]",
    summary: "Keep a listening level on a button: the one you hear now, or this one. Holding the button does the same.",
    positional: (1, 2),
    flags: &[],
    run: |_, _, _| Err(no_listening()),
},
CommandSpec {
    name: "listening.speakers",
    aliases: &["monitor.speakers"],
    usage: "listening.speakers [on|off]",
    summary: "Whether you hear yourself through the computer's own speakers while you record. Off to begin with: the microphone hears them, and it howls.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_listening()),
},
CommandSpec {
    name: "loop.follow",
    aliases: &[],
    usage: "loop.follow <key | tempo | both> <on | off>",
    summary: "Whether previews, and sounds dragged from the browser, follow the song's key and tempo.",
    positional: (2, 2),
    flags: &[],
    run: |_, _, _| Err(no_preview()),
},
CommandSpec {
    name: "explain",
    aliases: &["what"],
    usage: "explain [topic…]",
    summary: "What is this doing? A plain-words explanation of a plugin setting, mixer control or edit tool (explain compressor ratio). In a window, ? over a control shows its card.",
    positional: (0, 4),
    flags: &[],
    run: |_, a, _| {
        if a.get(0).is_none() {
            let topics: Vec<&str> = bl_explain::pages().iter().map(|p| p.key.as_str()).collect();
            return Ok(crate::Outcome::said(format!(
                "Explained: {}. Try explain mixer, or explain compressor ratio.",
                topics.join(", ")
            )));
        }
        Ok(crate::Outcome::said(explained(a)?.plain()))
    },
},
CommandSpec {
    name: "keys.musical",
    aliases: &["musical"],
    usage: "keys.musical [on|off]",
    summary: "Play the selected instrument track from the computer keyboard (A-; white keys, W-P black, Z/X octave, C/V velocity).",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "musical typing needs a Backline window to type into".into(),
        ))
    },
},
CommandSpec {
    name: "tempo.row",
    aliases: &[],
    usage: "tempo.row [on|off]",
    summary: "Show or hide the tempo and meter row on the ruler. With one tempo and one meter it isn't there.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "fader.cap",
    aliases: &[],
    usage: "fader.cap [pointer|needle|window|grip|line|console|round] [--colour theme|silver|cream|track]",
    summary: "Choose the cap every fader has, and its colour.",
    positional: (0, 1),
    flags: &[("colour", true), ("color", true)],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "theme",
    aliases: &["themes"],
    usage: "theme [<name>]",
    summary: "Wear a theme: orchid, blackout, ember, tide, velvet, dusk, slate, paper, or a look of your own. Without a name, pictures to choose from.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "theme.tracks",
    aliases: &[],
    usage: "theme.tracks [on|off]",
    summary: "Controls in their track's colour, on headers, strips and the inspector.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "look.save",
    aliases: &[],
    usage: "look.save <name>",
    summary: "Keep how the window looks now: its colours, headers and fader caps.",
    positional: (1, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "look.delete",
    aliases: &[],
    usage: "look.delete <name>",
    summary: "Take a look of yours away. look.back undoes it.",
    positional: (1, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "look.share",
    aliases: &[],
    usage: "look.share [<name>] [--to <file>]",
    summary: "Write a look to a small file to pass on: one of yours, or how the window looks now.",
    positional: (0, 1),
    flags: &[("to", true)],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "look.open",
    aliases: &[],
    usage: "look.open [<file>]",
    summary: "Show the look in a file, to keep or put back.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "look.keep",
    aliases: &[],
    usage: "look.keep",
    summary: "Keep the look that is being shown.",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "look.back",
    aliases: &[],
    usage: "look.back",
    summary: "Put back how the window looked: before a look was shown, or a step ago.",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "header.parts",
    aliases: &["headers"],
    usage: "header.parts <clean|mix|studio> | header.parts <part> [<part> ...]",
    summary: "What tracks' headers have on them, in this order: name, switches, level, pan, inserts, sends, io; or a ready-made set.",
    positional: (1, 7),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "header.width",
    aliases: &[],
    usage: "header.width <points>",
    summary: "How wide tracks' headers are. Narrower ones stack their parts, and their tracks grow taller.",
    positional: (1, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "header.arrange",
    aliases: &[],
    usage: "header.arrange [on|off]",
    summary: "Arrange what's on tracks' headers by hand: drag their parts into place.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "header.fit",
    aliases: &[],
    usage: "header.fit [on|off]",
    summary: "Tracks are as high as their headers need, or keep the height you give them.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "section.row",
    aliases: &[],
    usage: "section.row [on|off]",
    summary: "Show or hide the row of sections above the ruler.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "actions.show",
    aliases: &[],
    usage: "actions.show [on|off]",
    summary: "Write each thing you do in the corner of the window, with its key, for a stream or a lesson.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| Err(no_window()),
},
CommandSpec {
    name: "roll",
    aliases: &["pianoroll"],
    usage: "roll [on|off]",
    summary: "Open the piano roll for the selected MIDI clip (or double-click the clip).",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "the piano roll is a Backline window; note.add, note.edit and note.list edit notes from here".into(),
        ))
    },
},
CommandSpec {
    name: "capture.keep",
    aliases: &[],
    usage: "capture.keep [off | <minutes, 1 to 60>]",
    summary: "How far back Backline remembers what you play into armed tracks without recording. It's held in memory, never on the disk, and gone when the track is disarmed.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "only a Backline window hears what's played".into(),
        ))
    },
},
CommandSpec {
    name: "capture",
    aliases: &["keep"],
    usage: "capture",
    summary: "Keep what you just played though you didn't record: notes on the selected instrument track, and sound on every armed track. What you played along with the song goes back to where you played it, the rest to the edit cursor. Again: the one before.",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "capture keeps what was played in a Backline window".into(),
        ))
    },
},
CommandSpec {
    name: "midi.inputs",
    aliases: &["midi.devices"],
    usage: "midi.inputs",
    summary: "List this computer's MIDI inputs, numbered, and which are on.",
    positional: (0, 0),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "MIDI inputs belong to the computer Backline runs on; open a Backline window".into(),
        ))
    },
},
CommandSpec {
    name: "midi.input",
    aliases: &[],
    usage: "midi.input <n|all> [on|off]",
    summary: "Switch a MIDI input on or off on this computer (a setting of the computer, not the song).",
    positional: (1, 2),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "MIDI inputs belong to the computer Backline runs on; open a Backline window".into(),
        ))
    },
},
CommandSpec {
    name: "take.listen",
    aliases: &["listen"],
    usage: "take.listen <track> [take|off]",
    summary: "Hear one take in place of what's on its track, with the rest of the song. Nothing in the song changes, and exports keep what's on the track. Off, or just the track, goes back to it.",
    positional: (1, 2),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "listening to a take is for a Backline window; comp.promote puts one on the track".into(),
        ))
    },
},
CommandSpec {
    name: "auto.mode",
    aliases: &[],
    usage: "auto.mode <track|master|all> [read|touch|latch|write|trim]",
    summary: "What a strip's controls write into its lanes while the song plays. With no mode it says which one it's in.",
    positional: (1, 2),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "automation is written in Backline's window, while the song plays".into(),
        ))
    },
},
CommandSpec {
    name: "auto.follow",
    aliases: &[],
    usage: "auto.follow [on|off]",
    summary: "Automation follows clips: moving, copying or cutting a clip, or a time selection, takes the lanes under it along in the same undo step. Off, lanes stay where they are.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "that's a switch in Backline's window; here, add --lanes to the clip command".into(),
        ))
    },
},
CommandSpec {
    name: "auto.snapshot",
    aliases: &["snapshot"],
    usage: "auto.snapshot [<track|master> [<setting>]] [--shape <shape>] [--over <beats>]",
    summary: "Write where controls stand into their lanes: into the time selection, or from the playhead up to each lane's next point. With no control named, all you moved since the last one. It gets there and back over a tenth of a second or as many beats as you say, by a shape.",
    positional: (0, 2),
    flags: &[("shape", true), ("over", true)],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "a snapshot is of the controls in Backline's window; auto.fill writes values here".into(),
        ))
    },
},
CommandSpec {
    name: "auto.lanes",
    aliases: &[],
    usage: "auto.lanes <track|master> [on|off]",
    summary: "Open or fold a track's automation lanes. With none yet, it opens one to draw in, for what you moved last.",
    positional: (1, 2),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "automation lanes open in Backline's window; auto.list lists them here".into(),
        ))
    },
},
CommandSpec {
    name: "take.lanes",
    aliases: &["lanes"],
    usage: "take.lanes <track> [on|off]",
    summary: "Open or fold the lanes under a track that has takes.",
    positional: (1, 2),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "take lanes are a Backline window; takes lists them here".into(),
        ))
    },
},
CommandSpec {
    name: "settings",
    aliases: &["preferences", "prefs"],
    usage: "settings [on|off]",
    summary: "The Settings window (Ctrl/Cmd+,): the audio interface, its channels, sample rate and buffer.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "the Settings window opens in a Backline window".into(),
        ))
    },
},
CommandSpec {
    name: "audio",
    aliases: &["audio.setup", "device"],
    usage: "audio [--driver <type>] [--output <device>] [--input <device>] [--rate <Hz>] [--buffer <samples>] [--tone] [--allow]",
    summary: "Choose the audio interface, sample rate and buffer size, play the test tone, or open the system's page that allows the microphone; with nothing, open the audio settings.",
    positional: (0, 0),
    flags: &[("driver", true), ("output", true), ("input", true), ("rate", true), ("buffer", true), ("tone", false), ("allow", false)],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "the audio device is set up in a Backline window".into(),
        ))
    },
},
CommandSpec {
    name: "budget",
    aliases: &["machine.budget"],
    usage: "budget [<units>|auto]",
    summary: "How much this computer plays live, in units (one of Backline's plugins on a track): set it, or auto to measure the machine again. A song near it gets a calm notice, never a refusal.",
    positional: (0, 1),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "the machine budget is kept by a Backline window".into(),
        ))
    },
},
CommandSpec {
    name: "lowlatency",
    aliases: &["low.latency", "ll"],
    usage: "lowlatency [on|off] [--auto on|off]",
    summary: "Low latency mode (Alt+L): plugins that add delay are bypassed on armed tracks, their stacks and the master, so monitoring is tight; --auto turns it on while a track is armed.",
    positional: (0, 1),
    flags: &[("auto", true)],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "low latency mode is switched in a Backline window".into(),
        ))
    },
},
CommandSpec {
    name: "pads",
    aliases: &["chordpads", "chords"],
    usage: "pads [on|off] [--sevenths on|off] [--inversion 0-3] [--octave 0-8]",
    summary: "Chord pads: eight pads (keys 1-8) that play the song key's chords on the selected instrument track.",
    positional: (0, 1),
    flags: &[("sevenths", true), ("inversion", true), ("octave", true)],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "chord pads are played in a Backline window".into(),
        ))
    },
},
CommandSpec {
    name: "insert.open",
    aliases: &[],
    usage: "insert.open <track|master> <slot>",
    summary: "Open an insert: an installed plugin's own window, or the settings of one of Backline's.",
    positional: (2, 2),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "a plugin's window opens in a Backline window".into(),
        ))
    },
},
CommandSpec {
    name: "insert.settings",
    aliases: &[],
    usage: "insert.settings <track|master> <slot> <again|defaults>",
    summary: "When an installed plugin's settings couldn't be loaded: try again, or start from its defaults.",
    positional: (3, 3),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "a plugin's settings are loaded in a Backline window".into(),
        ))
    },
},
CommandSpec {
    name: "instrument.settings",
    aliases: &[],
    usage: "instrument.settings <track> <again|defaults>",
    summary: "When an installed instrument's settings couldn't be loaded: try again, or start from its defaults.",
    positional: (2, 2),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "a plugin's settings are loaded in a Backline window".into(),
        ))
    },
},
CommandSpec {
    name: "instrument.open",
    aliases: &[],
    usage: "instrument.open <track>",
    summary: "Open a track's instrument: an installed plugin's own window, or the inspector for Backline's.",
    positional: (1, 1),
    flags: &[],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "a plugin's window opens in a Backline window".into(),
        ))
    },
},
CommandSpec {
    name: "step.input",
    aliases: &["stepinput"],
    usage: "step.input [on|off] [--length <beats>]",
    summary: "Write notes a step at a time into the selected MIDI clip: hold keys for a chord, 1-6 choose the length, Right rests, Q ties, Left steps back.",
    positional: (0, 1),
    flags: &[("length", true)],
    run: |_, _, _| {
        Err(CommandError::Failed(
            "step input needs a Backline window to type into".into(),
        ))
    },
},
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explain_opens_a_card_by_topic_or_by_plain_words() {
        let topic = |l: &str| match window_command(l).unwrap() {
            Ok(WindowChange::Explain(t)) => t,
            other => panic!("{l}: {other:?}"),
        };
        assert_eq!(
            topic("explain compressor.ratio").unwrap(),
            "compressor.ratio"
        );
        assert_eq!(
            topic("explain Compressor Ratio").unwrap(),
            "compressor.ratio"
        );
        assert_eq!(topic("what fader").unwrap(), "mixer.fader");
        assert_eq!(topic("explain"), None);
        let refused = |l: &str| window_command(l).unwrap().unwrap_err().to_string();
        assert!(refused("explain attack").contains("compressor.attack"));
        assert!(refused("explain wobblefish").contains("nothing explains"));
        assert!(refused("explain \"\"").contains("nothing explains"));
        assert!(refused("explain a b c d e").contains("more than it expected"));
    }

    #[test]
    fn lost_settings_are_looked_for_again_or_given_up() {
        let ask = |line: &str| window_command(line).unwrap();
        for (line, slot, keep) in [
            ("insert.settings \"Lead Vox\" 2 again", Some(2), false),
            ("insert.settings \"Lead Vox\" 2 defaults", Some(2), true),
            ("instrument.settings \"Lead Vox\" again", None, false),
        ] {
            let track = "Lead Vox".to_owned();
            let want = WindowChange::LostSettings { track, slot, keep };
            assert_eq!(ask(line).unwrap(), want, "{line}");
        }
        for bad in [
            "insert.settings Keys 0 again",
            "insert.settings Keys 13 again",
            "insert.settings Keys 1",
            "insert.settings Keys 1 maybe",
            "instrument.settings Keys",
            "instrument.settings Keys 1 again",
        ] {
            assert!(ask(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn plugin_windows_open_by_track_and_slot() {
        use WindowChange::OpenPlugin;
        assert_eq!(
            window_command("insert.open \"Lead Vox\" 2")
                .unwrap()
                .unwrap(),
            OpenPlugin {
                track: "Lead Vox".into(),
                slot: Some(2)
            }
        );
        assert_eq!(
            window_command("instrument.open Keys").unwrap().unwrap(),
            OpenPlugin {
                track: "Keys".into(),
                slot: None
            }
        );
        for bad in [
            "insert.open Keys 0",
            "insert.open Keys 13",
            "insert.open Keys x",
            "insert.open Keys",
            "instrument.open",
        ] {
            assert!(window_command(bad).unwrap().is_err(), "{bad}");
        }
    }

    #[test]
    fn previews_take_a_file_a_level_and_what_to_follow() {
        let ok = |l: &str| window_command(l).unwrap().unwrap();
        assert_eq!(
            ok("loop.play \"/a b/c.wav\""),
            WindowChange::PreviewPlay("/a b/c.wav".into())
        );
        assert_eq!(ok("loop.stop"), WindowChange::PreviewStop);
        let listen = |line: &str| match ok(line) {
            WindowChange::Listening(ask) => ask,
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(listen("listening"), ListenAsk::Where);
        assert_eq!(listen("listening -14.5"), ListenAsk::To(Some(-145)));
        assert_eq!(listen("listening \"-10 dB\""), ListenAsk::To(Some(-100)));
        assert_eq!(listen("listening 0"), ListenAsk::To(Some(0)));
        assert_eq!(listen("listening OFF"), ListenAsk::To(None));
        assert_eq!(listen("listening back"), ListenAsk::Back);
        assert_eq!(listen("listening.button 4"), ListenAsk::Button(3));
        assert_eq!(listen("listening.save 1"), ListenAsk::Save(0, None));
        assert_eq!(
            listen("listening.save 2 off"),
            ListenAsk::Save(1, Some(None))
        );
        assert_eq!(
            listen("listening.speakers on"),
            ListenAsk::OnSpeakers(Some(true))
        );
        for bad in [
            "listening 1",
            "listening -61",
            "listening nan",
            "listening inf",
            "listening loud",
            "listening \"\"",
            "listening.button",
            "listening.button 0",
            "listening.button 5",
            "listening.button -1",
            "listening.save 9",
            "listening.save 1 3",
            "listening.speakers maybe",
        ] {
            assert!(window_command(bad).unwrap().is_err(), "{bad}");
        }
        assert_eq!(ok("loop.level -12.5"), WindowChange::PreviewLevel(-125));
        let follow = |key, tempo| WindowChange::PreviewFollow { key, tempo };
        assert_eq!(ok("loop.follow KEY off"), follow(Some(false), None));
        assert_eq!(ok("loop.follow both on"), follow(Some(true), Some(true)));
        for bad in [
            "loop.play",
            "loop.level loud",
            "loop.level nan",
            "loop.level 7",
            "loop.level -61",
            "loop.follow key",
            "loop.follow mood on",
            "loop.follow key maybe",
        ] {
            assert!(window_command(bad).unwrap().is_err(), "{bad}");
        }
    }

    #[test]
    fn musical_typing_turns_on_off_and_toggles() {
        use WindowChange::MusicalTyping;
        assert_eq!(
            window_command("keys.musical on").unwrap().unwrap(),
            MusicalTyping(Some(true))
        );
        assert_eq!(
            window_command("musical OFF").unwrap().unwrap(),
            MusicalTyping(Some(false))
        );
        assert_eq!(
            window_command("keys.musical").unwrap().unwrap(),
            MusicalTyping(None)
        );
        assert!(window_command("keys.musical maybe").unwrap().is_err());
        assert!(window_command("keys.musical on off").unwrap().is_err());
    }

    #[test]
    fn step_input_takes_a_length() {
        assert_eq!(
            window_command("step.input on --length 1/2")
                .unwrap()
                .unwrap(),
            WindowChange::StepInput {
                on: Some(true),
                length: Some(480)
            }
        );
        assert_eq!(
            window_command("step.input --length 240t").unwrap().unwrap(),
            WindowChange::StepInput {
                on: None,
                length: Some(240)
            }
        );
        for bad in ["0", "0t", "17", "-1", "nan", "1/0", "1e300"] {
            assert!(
                window_command(&format!("step.input --length {bad}"))
                    .unwrap()
                    .is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn looks_are_asked_for_by_name() {
        let of = |l: &str| window_command(l).unwrap();
        let named = |s: &str| Some(s.to_owned());
        assert_eq!(
            of("theme Tide").unwrap(),
            WindowChange::Theme(named("Tide"))
        );
        assert_eq!(of("themes").unwrap(), WindowChange::Theme(None));
        let share = LookAsk::Share {
            name: named("Late nights"),
            to: named("/a b/c"),
        };
        let line = "look.share \"Late nights\" --to \"/a b/c\"";
        assert_eq!(of(line).unwrap(), WindowChange::Look(share));
        for bad in [
            "theme.tracks maybe",
            "look.save",
            "look.keep it",
            "theme a b",
        ] {
            assert!(of(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn other_lines_are_not_window_commands() {
        for l in [
            "",
            "track.add audio x",
            "keys",
            "\"unterminated",
            "help keys.musical",
        ] {
            assert!(window_command(l).is_none(), "{l}");
        }
    }

    #[test]
    fn without_a_window_it_says_so() {
        let mut p = bl_model::Project::new(Some(1)).unwrap();
        let e = crate::run(&mut p, "keys.musical on", &crate::Context { now_ms: 0 }).unwrap_err();
        assert!(e.to_string().contains("window"), "{e}");
    }
}
