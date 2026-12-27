//! A bounce or a freeze across the bridge: the songs to render, as the
//! engine plays them, and the files it makes of them
//! (`bl_project::print`). engine/src/SongPrint.h renders one after the
//! other while you go on working.

use super::ffi::BridgePrintJob;
use super::{engine_song_blank, song_from, BridgeResult, EngineSong, Listening, Project, Session};
use bl_model::{Bounced, ClipId, NodeId, PrintJob};
use bl_project::alternates::MAIN;
use bl_project::copies::Want;
use bl_project::ProjectError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The stretched copies a print plays: kept while it's under way, whatever
/// the song itself still needs.
pub(super) type Kept = Vec<Arc<[Want]>>;

pub struct Printing {
    files: bl_project::print::Printing,
    songs: Vec<EngineSong>,
    kept: Arc<Kept>,
    /// The version of the copies they were last given.
    seen: Option<u64>,
    of: NodeId,
    /// The Alternate it was begun in, and goes into.
    alternate: String,
}

/// `alternate` is the one it was asked for in ("" for the song itself).
pub(super) fn job_out(job: &PrintJob, alternate: &str) -> BridgePrintJob {
    let mut out = BridgePrintJob {
        alternate: alternate.into(),
        ..Default::default()
    };
    match job {
        PrintJob::Freeze(id) => (out.freeze, out.node) = (true, id.to_string()),
        PrintJob::Bounce(Bounced::Whole(id)) => out.node = id.to_string(),
        PrintJob::Bounce(Bounced::Clips(ids)) => {
            out.clips = ids.iter().map(|c| c.0.clone()).collect();
        }
        PrintJob::Bounce(Bounced::Range(id, from, to)) => {
            (out.node, out.range, out.from, out.to) = (id.to_string(), true, *from, *to);
        }
    }
    out
}

fn job_in(job: &BridgePrintJob) -> Result<PrintJob, String> {
    if !job.clips.is_empty() {
        let ids = job.clips.iter().cloned().map(ClipId).collect();
        return Ok(PrintJob::Bounce(Bounced::Clips(ids)));
    }
    let id = job.node.parse().map_err(|_| "there's no such track")?;
    Ok(match (job.freeze, job.range) {
        (true, _) => PrintJob::Freeze(id),
        (false, true) => PrintJob::Bounce(Bounced::Range(id, job.from, job.to)),
        (false, false) => PrintJob::Bounce(Bounced::Whole(id)),
    })
}

/// What went wrong, in words.
fn why(e: &ProjectError) -> String {
    use std::io::ErrorKind::{PermissionDenied, ReadOnlyFilesystem, StorageFull};
    match e {
        ProjectError::Io(e) if e.kind() == StorageFull => "The disk is full".into(),
        ProjectError::Io(e) if matches!(e.kind(), PermissionDenied | ReadOnlyFilesystem) => {
            "The song's folder can't be written to".into()
        }
        ProjectError::Model(e) => sentence(&e.to_string()),
        e => sentence(&e.to_string()),
    }
}

fn sentence(s: &str) -> String {
    let mut c = s.chars();
    let first: String = c.next().into_iter().flat_map(char::to_uppercase).collect();
    first + c.as_str()
}

pub struct PrintStop(Arc<AtomicBool>);

impl PrintStop {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Printing {
    pub fn stopper(&self) -> Box<PrintStop> {
        Box::new(PrintStop(self.files.stopped()))
    }

    pub fn songs(&self) -> usize {
        self.songs.len()
    }

    /// One of the songs to render. Only once they're all ready.
    pub fn song(&self, i: usize) -> Result<Box<EngineSong>, String> {
        let song = self.songs.get(i).ok_or("there's no such print")?;
        Ok(Box::new(song.clone()))
    }

    pub fn add(&mut self, left: &[f32], right: &[f32]) -> Result<(), String> {
        self.files.add(left, right).map_err(|e| why(&e))
    }

    pub fn quiet_for(&self) -> u64 {
        self.files.quiet_for()
    }

    pub fn end_song(&mut self) -> Result<(), String> {
        self.files.end_song().map_err(|e| why(&e))
    }

    pub fn is_freeze(&self) -> bool {
        self.files.is_freeze()
    }
}

impl Project {
    pub(super) fn start_printing(&mut self, job: &BridgePrintJob) -> Result<Box<Printing>, String> {
        let Session::Disk(b) = &mut self.session else {
            let what = if job.freeze { "freezing" } else { "bouncing" };
            return Err(format!("Save the song to a folder before {what}"));
        };
        let alternate = match &*job.alternate {
            "" => MAIN.to_owned(),
            id => id.to_owned(),
        };
        let job = job_in(job)?;
        // Another one may have been opened while it waited for its turn.
        let files = b.in_alternate(&alternate, |b| b.start_printing(&job));
        let files = files.map_err(|e| why(&e))?;
        let of = match &job {
            PrintJob::Freeze(id) => *id,
            PrintJob::Bounce(Bounced::Whole(id) | Bounced::Range(id, ..)) => *id,
            PrintJob::Bounce(Bounced::Clips(_)) => files.songs()[0].roots[0].id,
        };
        let (blank, none) = (engine_song_blank(), Listening::new());
        let engine = |s: &&bl_model::ProjectSnapshot| song_from(s, &[], &none, &blank);
        let songs: Vec<EngineSong> = files.songs().iter().map(engine).collect();
        let kept: Arc<Kept> = Arc::new(songs.iter().flat_map(EngineSong::wants).collect());
        *self.printing.borrow_mut() = Arc::downgrade(&kept);
        // Asked for from now on, until it's dropped.
        let now = self.wanted.borrow().clone();
        if let Session::Disk(b) = &self.session {
            self.want(b, now.into_iter());
        }
        Ok(Box::new(Printing {
            files,
            songs,
            kept,
            seen: None,
            of,
            alternate,
        }))
    }

    /// Whether every sound it plays is there: nothing rendered may hold a
    /// quick copy. The good ones are made first.
    pub(super) fn print_ready(&self, p: &mut Printing) -> Result<bool, String> {
        if p.kept.is_empty() {
            return Ok(true);
        }
        let copies = self.bundle().map_err(|e| e.to_string())?.copies();
        if p.seen.replace(copies.version()) == Some(copies.version()) {
            return Ok(false);
        }
        let blank = engine_song_blank();
        let mut ready = true;
        for s in &mut p.songs {
            s.dress(copies, &blank, false);
            for row in 0..s.rows().len() {
                ready &= s.hurry_copies(row)? == 0 && !s.is_rough(row);
            }
        }
        if ready {
            p.seen = None;
        }
        Ok(ready)
    }

    /// Put it in the song: one undo step. Gives what to say.
    pub(super) fn finish_printing(
        &mut self,
        p: Box<Printing>,
        now_ms: i64,
    ) -> BridgeResult<String> {
        let Session::Disk(b) = &mut self.session else {
            return Err("the song isn't in a folder any more".into());
        };
        let (of, freeze, files) = (p.of, p.files.is_freeze(), p.files);
        let elsewhere = (b.alternates().iter())
            .find(|a| a.id == p.alternate && a.id != b.open_alternate().id)
            .map(|a| format!(", in \"{}\"", a.name));
        let done = b.in_alternate(&p.alternate, |b| {
            let song = b.project().snapshot();
            let name = song.find(of).map_or("it".into(), |n| n.name.clone());
            Ok((name, b.finish_printing(files, now_ms)?))
        });
        let (name, made) = done.map_err(|e| why(&e))?;
        let said = match (freeze, &made[..]) {
            (true, [one]) if *one == of => format!("Froze \"{name}\""),
            (true, all) => format!(
                "Froze what's in \"{name}\" track by track ({}): it isn't one sound of its own",
                all.len()
            ),
            (false, _) if elsewhere.is_some() => format!("Bounced \"{name}\""),
            (false, _) => format!("Bounced \"{name}\". Undo brings it back"),
        };
        Ok(said + elsewhere.as_deref().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_crosses_the_bridge_as_it_is() {
        let id = NodeId {
            peer: u64::MAX - 1,
            counter: 3,
        };
        let clips = vec![ClipId("a".into()), ClipId("b".into())];
        for job in [
            PrintJob::Freeze(id),
            PrintJob::Bounce(Bounced::Whole(id)),
            PrintJob::Bounce(Bounced::Clips(clips)),
            PrintJob::Bounce(Bounced::Range(id, -5, i64::MAX)),
        ] {
            assert_eq!(job_in(&job_out(&job, "")).unwrap(), job);
        }
        assert!(job_in(&BridgePrintJob::default()).is_err());
    }

    #[test]
    fn what_went_wrong_is_said_in_words() {
        let io = |k: std::io::ErrorKind| why(&ProjectError::Io(k.into()));
        assert_eq!(io(std::io::ErrorKind::StorageFull), "The disk is full");
        assert!(io(std::io::ErrorKind::PermissionDenied).contains("can't be written"));
        let mut p = super::super::project_new().unwrap();
        let job = BridgePrintJob::default();
        let said = p.start_printing(&job).err().unwrap();
        assert!(said.contains("Save the song"), "{said}");
    }
}
