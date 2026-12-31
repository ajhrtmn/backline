//! The transport as the page sees it: where the playhead is and what the
//! engine is doing, told by the shell before each frame, and what the page
//! asks of it, taken by the shell after. A page with no engine (the web
//! page, the plain window) is never told anything, and says so when asked.

use bl_commands::{format_position, song_place, TransportAsk};
use bl_edit::Grid;

/// What the engine is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct State {
    /// The playhead, in song samples.
    pub position: i64,
    pub playing: bool,
    pub recording: bool,
    /// Recording was punched in by hand while playing: Record ends it, and
    /// the song plays on.
    pub by_hand: bool,
}

/// What a recording goes onto: worked out when it starts
/// (`bl_commands::record_onto`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Aim {
    /// A track or stack asked for, by id.
    pub on: Option<String>,
    /// The tracks selected lately, newest first.
    pub recent: Vec<String>,
}

/// What the page asks of the engine, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Play, listening for a punch by hand.
    Play(Aim),
    /// Stop playing, or stop recording and keep the take.
    Stop,
    /// Record; while playing, punch in or out.
    Record(Aim),
    Goto(i64),
    /// Keep the sound that was just played into armed tracks; the song
    /// stood still: put it here.
    Capture(i64),
}

/// Requests kept for one frame; a flood past this is dropped.
const MOST: usize = 64;

pub struct Transport {
    state: Option<State>,
    /// Turn the page to keep the playhead in sight (kept with the preferences).
    pub follow: bool,
    requests: Vec<Request>,
    /// The playhead as last drawn, to see it cross the edge.
    drawn: i64,
    /// Bring the playhead into view, wherever it was.
    reveal: bool,
}

impl Default for Transport {
    fn default() -> Self {
        Transport {
            state: None,
            follow: true,
            requests: Vec::new(),
            drawn: 0,
            reveal: false,
        }
    }
}

impl Transport {
    pub(crate) fn set(&mut self, s: Option<State>) {
        let started = s.is_some_and(|s| s.playing) && !self.playing();
        self.reveal |= started && self.state.is_some();
        self.state = s.map(|s| State {
            // Room to add to it without overflow.
            position: s.position.clamp(0, i64::MAX / 4),
            ..s
        });
    }

    pub fn state(&self) -> Option<State> {
        self.state
    }

    pub fn position(&self) -> i64 {
        self.state.map_or(0, |s| s.position)
    }

    /// Playing or recording.
    pub fn playing(&self) -> bool {
        self.state.is_some_and(|s| s.playing || s.recording)
    }

    pub fn recording(&self) -> bool {
        self.state.is_some_and(|s| s.recording)
    }

    pub(crate) fn take(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// Do what a transport command asks. Returns what to say, and whether
    /// it was refused.
    pub(crate) fn capture(&mut self, at: i64) {
        if self.requests.len() < MOST {
            self.requests.push(Request::Capture(at));
        }
    }

    pub(crate) fn ask(&mut self, ask: TransportAsk, grid: &Grid, aim: Aim) -> (String, bool) {
        if let TransportAsk::Follow(on) = ask {
            self.follow = on.unwrap_or(!self.follow);
            let what = if self.follow {
                "follows"
            } else {
                "stays put, not following"
            };
            return (format!("the view {what} the playhead"), false);
        }
        let Some(state) = self.state.as_mut() else {
            return (
                "playback and recording run in the desktop app; this page edits the song".into(),
                true,
            );
        };
        let busy = state.playing || state.recording;
        let (request, said) = match ask {
            TransportAsk::Toggle if busy => (Request::Stop, "stopped".to_owned()),
            TransportAsk::Record(_) if state.recording && !state.by_hand => {
                (Request::Stop, "stopped".into())
            }
            TransportAsk::Record(_) if state.recording => {
                (Request::Record(aim), "punched out".into())
            }
            TransportAsk::Play | TransportAsk::Toggle => {
                let at = grid.bar_beat(state.position);
                (Request::Play(aim), format!("playing from {at}"))
            }
            TransportAsk::Stop => (Request::Stop, "stopped".into()),
            TransportAsk::Record(_) => (Request::Record(aim), "recording".into()),
            TransportAsk::Start => {
                state.position = 0;
                (Request::Goto(0), "at the start".into())
            }
            TransportAsk::Goto(place) => {
                let Some(at) = song_place(&place, grid) else {
                    return (format!("there's no {place} in this song's meter"), true);
                };
                state.position = at;
                let (bar, time) = (grid.bar_beat(at), format_position(at, grid.rate()));
                (Request::Goto(at), format!("playhead at {bar} ({time})"))
            }
            TransportAsk::Follow(_) => return Default::default(),
        };
        self.reveal |= matches!(request, Request::Goto(_));
        if self.requests.len() < MOST {
            self.requests.push(request);
        }
        (said, false)
    }

    /// Move the view with the playhead, once a frame.
    pub(crate) fn follow_in(&mut self, view: &mut bl_edit::Timeline, width: f64) {
        let Some(s) = self.state else { return };
        if std::mem::take(&mut self.reveal) {
            view.reveal(s.position, width);
        } else if self.follow && self.playing() {
            view.follow(self.drawn, s.position, width);
        }
        self.drawn = s.position;
    }
}
