//! Recordings and the project: what to call one, and bringing it into the
//! song once it's finished (ADR-0013).
//!
//! `bl-record` writes the files, named and stamped, into
//! `Project/Recording`. Here they move to `Audio Files`, each pass becomes a
//! take on its track, and the newest whole one goes on the playlist, all in
//! one undo step. Nothing is read or copied, so it takes no time.

use crate::{ProjectBundle, ProjectError, Result};
use bl_assets::{safe_file_name, PROJECT_DIR};
use bl_model::{Clip, NewTake, NodeId, NodeKind, Recordings, TakePart, TempoMap};
use bl_record::passes::to_play;
use bl_record::{Fault, For, Hears, Left, Pass, Plan, Recording, Taken};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

/// Where recordings are while they're made, in `Project`.
pub const RECORDING_DIR: &str = "Recording";
/// A last pass that Stop cut off this soon is the time it took to press it.
const SCRAP_SECONDS: f64 = 0.1;

/// What a finished recording brought to the song.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Brought {
    pub tracks: Vec<BroughtTrack>,
    /// Takes on each track.
    pub takes: usize,
    /// The one that plays.
    pub plays: String,
    /// Takes that found no room on some track.
    pub left_out: usize,
    /// Seconds that are silent because the disk was too slow.
    pub silent: f64,
    /// In how many places it was too loud, and where something may be
    /// missing, in what became takes.
    pub clipped: usize,
    pub dropouts: usize,
    /// What went wrong while recording, if something did.
    pub problem: Option<String>,
    /// The Alternate it went into, if that isn't the one that's open.
    pub alternate: Option<String>,
}

/// What a recording keeps along: the song's time when it began, so what's
/// played stays on its beats, and the Alternate it's for.
#[derive(Serialize, Deserialize)]
struct Note {
    tempo: TempoMap,
    alternate: String,
}

/// Also one from before Alternates, which is the song's time alone.
fn read_note(note: &str) -> (Option<TempoMap>, Option<String>) {
    match serde_json::from_str::<Note>(note) {
        Ok(n) => (Some(n.tempo), Some(n.alternate)),
        Err(_) => (serde_json::from_str(note).ok(), None),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BroughtTrack {
    pub track: NodeId,
    pub name: String,
    /// Path relative to the project folder.
    pub path: String,
    /// The track it was recorded on is gone, so it has a new one.
    pub new_track: bool,
}

impl Brought {
    /// For the status line.
    pub fn says(&self) -> String {
        let on = match &*self.tracks {
            [] => return "Nothing was recorded".into(),
            [t] => format!("\"{}\"", t.name),
            all => format!("{} tracks", all.len()),
        };
        let on = match &self.alternate {
            Some(a) => format!("{on} in \"{a}\""),
            None => on,
        };
        let mut out = match self.takes {
            0 | 1 => format!("Recorded {on}"),
            n => format!("Recorded {n} takes on {on}: \"{}\" plays", self.plays),
        };
        if self.tracks.iter().any(|t| t.new_track) {
            out.push_str(". A track it was made on is gone, so it has a new one");
        }
        if self.left_out > 0 {
            out.push_str(&format!(
                ". A track keeps {} takes, so {} of these weren't kept as takes; the recording still has them",
                bl_model::MAX_TAKES,
                self.left_out
            ));
        }
        if self.silent > 0.0 {
            out.push_str(&format!(
                ". The disk was too slow: {:.2} seconds of it are silent",
                self.silent.max(0.01)
            ));
        }
        let places = |n: usize| match n {
            1 => "one place".to_string(),
            n => format!("{n} places"),
        };
        if self.clipped > 0 {
            out.push_str(&format!(
                ". It was too loud in {}, marked on the take",
                places(self.clipped)
            ));
        }
        if self.dropouts > 0 {
            out.push_str(&format!(
                ". The sound dropped out in {}, marked on the take",
                places(self.dropouts)
            ));
        }
        if let Some(p) = &self.problem {
            out.push_str(&format!(". {p}, so it stops there"));
        }
        out
    }
}

/// How the engine hears: what a recording needs to know of it.
#[derive(Debug, Clone, Default)]
pub struct Listening {
    pub rate: u32,
    pub channels: u16,
    /// What each track hears of them.
    pub hears: Vec<Hears>,
    /// See [`Plan`].
    pub latency: i64,
    pub input_latency: i64,
    /// Now ("yyyy-mm-dd", "hh:mm:ss").
    pub date: String,
    pub time: String,
}

/// "Lead Vox take 03" as the track's name and the number.
fn take_of(name: &str) -> Option<(&str, u32)> {
    let (track, n) = name.rsplit_once(" take ")?;
    Some((track, n.parse().ok()?))
}

/// The parts of a pass as clips, counted at the song's rate.
fn parts(pass: &Pass, asset: &str, from: u32, to: u32) -> Vec<TakePart> {
    let (from, to) = (i128::from(from.max(1)), i128::from(to));
    let at = |x: i64| ((i128::from(x) * to + from / 2) / from) as i64;
    let part = |p: &bl_record::Piece| {
        let start = at(p.pos);
        let offset = at(p.offset);
        TakePart {
            clip: Clip {
                asset: asset.into(),
                start,
                length: (at(p.pos.saturating_add(p.length)) - start).max(1),
                offset,
                ..Clip::default()
            },
            lead: (offset - at(p.since)).max(0),
        }
    };
    pass.pieces.iter().map(part).collect()
}

impl ProjectBundle {
    /// Where recordings go while they're made.
    pub fn recording_folder(&self) -> PathBuf {
        self.root().join(PROJECT_DIR).join(RECORDING_DIR)
    }

    /// A recording on `tracks`. It keeps the song's time along, so what's
    /// played stays on its beats if that changes before it ends.
    pub fn plan_recording(&self, tracks: &[NodeId], how: Listening) -> Result<Plan> {
        let mut named = self.name_takes(tracks)?;
        if named.len() != how.hears.len() {
            return Err(ProjectError::Media("a track has no input".into()));
        }
        for (t, hears) in named.iter_mut().zip(&how.hears) {
            t.hears = *hears;
        }
        Ok(Plan {
            folder: self.recording_folder(),
            rate: how.rate,
            channels: how.channels,
            tracks: named,
            latency: how.latency,
            input_latency: how.input_latency,
            date: how.date,
            time: how.time,
            note: serde_json::to_string(&Note {
                tempo: (*self.project().tempo_map()).clone(),
                alternate: self.open_alternate().id.clone(),
            })
            .unwrap_or_default(),
        })
    }

    /// What a recording on each of `tracks` is called: "Lead Vox take 03",
    /// one more than the highest there is, also among those still being
    /// written.
    pub fn name_takes(&self, tracks: &[NodeId]) -> Result<Vec<For>> {
        let snap = self.project().snapshot();
        let nodes = snap.walk();
        let writing = std::fs::read_dir(self.recording_folder());
        let mut used: Vec<String> = (writing.into_iter().flatten().flatten())
            .map(|f| PathBuf::from(f.file_name()))
            .chain(
                self.folder()
                    .manifest()
                    .assets
                    .values()
                    .map(|a| a.path.clone().into()),
            )
            .filter_map(|p| Some(p.file_stem()?.to_str()?.to_lowercase()))
            .collect();
        let mut out = Vec::with_capacity(tracks.len());
        for id in tracks {
            let n = nodes.iter().find(|(_, n)| n.id == *id);
            let (_, n) = n.ok_or(bl_model::ModelError::NoSuchNode(*id))?;
            if n.kind != NodeKind::AudioTrack {
                return Err(ProjectError::Media(format!(
                    "\"{}\" isn't an audio track, so it can't be recorded onto",
                    n.name
                )));
            }
            // As its file will have it, whatever the disk makes of capitals.
            let prefix = format!("{} take ", safe_file_name(&n.name)).to_lowercase();
            let numbers = used.iter().filter_map(|u| {
                let rest = u.strip_prefix(&prefix)?;
                rest.split(|c: char| !c.is_ascii_digit())
                    .next()?
                    .parse()
                    .ok()
            });
            let next = numbers.max().unwrap_or(0u32).saturating_add(1);
            let name = format!("{} take {next:02}", n.name);
            used.push(safe_file_name(&name).to_lowercase());
            out.push(For {
                node: id.to_string(),
                name,
                hears: Hears::default(),
            });
        }
        Ok(out)
    }

    /// Recordings a crash cut short, newest last. Those nobody pressed
    /// Record for are cleared away.
    pub fn unfinished_recordings(&self) -> Vec<Left> {
        let (wanted, not) = bl_record::left_behind(&self.recording_folder())
            .into_iter()
            .partition(|l: &Left| l.wanted);
        for l in Vec::from_iter::<Vec<Left>>(not) {
            l.discard();
        }
        wanted
    }

    /// Bring a finished recording into the song, as one undo step. If this
    /// fails its files stay where they are, to be offered again. One that a
    /// crash cut short goes into the Alternate it was made in, if there
    /// still is one.
    pub fn add_recording(&mut self, rec: Recording) -> Result<Brought> {
        let (made_at, of) = read_note(&rec.note);
        let of = of.filter(|id| *id != self.open_alternate().id);
        let there = of.and_then(|id| self.alternates().iter().find(|a| a.id == id).cloned());
        let Some(a) = there else {
            return self.take_in(rec, made_at);
        };
        let mut brought = self.in_alternate(&a.id, |b| b.take_in(rec, made_at))?;
        brought.alternate = Some(a.name);
        Ok(brought)
    }

    fn take_in(&mut self, rec: Recording, made_at: Option<TempoMap>) -> Result<Brought> {
        let mut passes = rec.passes.clone();
        let scrap = (SCRAP_SECONDS * f64::from(rec.rate)) as i64;
        let long = |p: &Pass| p.pieces.iter().map(|x| x.length).sum::<i64>();
        if passes.len() > 1 && passes.last().is_some_and(|p| p.cut && long(p) < scrap) {
            passes.pop();
        }
        let mut out = Brought {
            problem: rec.problem.clone(),
            silent: rec.lost as f64 / f64::from(rec.rate.max(1)),
            ..Brought::default()
        };
        let Some(play) = to_play(&passes).filter(|_| !rec.files.is_empty()) else {
            rec.discard();
            return Ok(out);
        };

        let files: Vec<_> = (rec.files.iter())
            .map(|f| bl_assets::Recorded {
                path: &f.path,
                name: &f.name,
                hash: &f.hash,
                flaws: bl_assets::flaws::Flaws {
                    rate: rec.rate,
                    places: f.flaws.clone(),
                },
            })
            .collect();
        (out.clipped, out.dropouts) = flawed(&rec.files, &passes);
        let assets = self.folder_mut().adopt_recorded(&files)?;

        let project = self.project_mut();
        let rate = project.snapshot().sample_rate;
        let made_at = made_at.filter(|m| m.rate() == rate).map(Arc::new);
        let mut tracks = Vec::with_capacity(assets.len());
        let (mut plays, mut left_out) = (String::new(), 0);
        project.together(|p| {
            for (f, asset) in rec.files.iter().zip(&assets) {
                let (track, new_track) = match still_there(p, f) {
                    Some(t) => (t, false),
                    None => {
                        let name = take_of(&f.name).map_or(&*f.name, |t| t.0);
                        (p.add_node(None, NodeKind::AudioTrack, name)?, true)
                    }
                };
                let number = take_of(&f.name).map_or(1, |t| t.1);
                let named = |pass: &Pass| NewTake {
                    name: match passes.len() {
                        1 => format!("Take {number}"),
                        _ => format!("Take {number}, pass {}", pass.number),
                    },
                    pass: if passes.len() > 1 { pass.number } else { 0 },
                    parts: parts(pass, &asset.id, rec.rate, rate),
                };
                let new = Recordings {
                    takes: passes.iter().map(named).collect(),
                    play,
                    covered_name: format!("Before take {number}"),
                    made_at: made_at.clone(),
                };
                left_out += p.add_recordings(track, &new)?.left_out;
                plays.clone_from(&new.takes[play].name);
                tracks.push(BroughtTrack {
                    track,
                    name: f.name.clone(),
                    path: asset.path.clone(),
                    new_track,
                });
            }
            Ok(())
        })?;
        tracing::info!("recorded {} files, {} passes", tracks.len(), passes.len());
        rec.kept();
        (out.tracks, out.takes, out.plays) = (tracks, passes.len(), plays);
        out.left_out = left_out;
        Ok(out)
    }
}

/// How many places in the takes were too loud, and how many may miss
/// something. What was heard before a punch is nobody's take. A dropout is the
/// same one on every track.
fn flawed(files: &[Taken], passes: &[Pass]) -> (usize, usize) {
    let of = |f: &Taken, what: Fault| {
        let heard = |x: &&bl_record::Flaw| {
            let pieces = passes.iter().flat_map(|p| &p.pieces);
            let mut all = pieces.map(|p| (p.offset, p.offset.saturating_add(p.length)));
            x.what == what && all.any(|(a, b)| x.is_in(a, b))
        };
        f.flaws.iter().filter(heard).count()
    };
    let clipped = files.iter().map(|f| of(f, Fault::Clipped)).sum();
    let dropouts = files.iter().map(|f| of(f, Fault::Dropout)).max();
    (clipped, dropouts.unwrap_or(0))
}

/// The track a file was recorded for, if the song still has it.
fn still_there(p: &bl_model::Project, f: &Taken) -> Option<NodeId> {
    let id: NodeId = f.node.parse().ok()?;
    matches!(p.kind(id), Ok(NodeKind::AudioTrack)).then_some(id)
}

#[cfg(test)]
mod tests;
