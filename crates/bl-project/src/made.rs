//! What a file that Backline made was made of: a join, a bounce or a freeze.
//! One line for each in `Project/made-from.jsonl`, written when it's made and
//! read only when somebody asks. Nothing of it is kept in memory.
//!
//! It's for later: an older Version plays the sounds a join was made of. If
//! those have been thrown away, the joined file has the same music, and this
//! says where in it. The song's own history says the rest: `moment` is the
//! place in it from which the new file took over.

use crate::Result;
use bl_assets::PROJECT_DIR;
use bl_model::Clip;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};
use std::path::Path;

pub const MADE_FILE: &str = "made-from.jsonl";
/// Clips one line names; a bounce of more only says which sounds.
const MOST_PIECES: usize = 1_000;
/// A line longer than this isn't one of ours.
const MOST_LINE: u64 = 1 << 20;
/// As far as the file is read.
const MOST_READ: u64 = 256 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    Join,
    Bounce,
    Freeze,
}

/// A clip that went in, in song samples as [`Clip`] has them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub asset: String,
    pub start: i64,
    pub length: i64,
    pub offset: i64,
    /// It wasn't played at its own speed and pitch.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stretched: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MadeFrom {
    /// The new file's id in the list of sounds.
    pub made: String,
    pub how: How,
    /// Where in the song it begins, and the song's samples a second.
    pub start: i64,
    pub rate: u32,
    /// The song's history as it was just before ([`bl_model::Mark`]), in hex.
    pub moment: String,
    pub of: Vec<Piece>,
}

/// The sounds these clips play. Of a great many, only which.
pub(crate) fn pieces<'a>(clips: impl Iterator<Item = &'a Clip>) -> Vec<Piece> {
    let heard = clips.filter(|c| !c.muted && !c.asset.is_empty());
    let mut all: Vec<Piece> = heard
        .map(|c| Piece {
            asset: c.asset.clone(),
            start: c.start,
            length: c.length,
            offset: c.offset,
            stretched: c.stretch != Default::default(),
        })
        .collect();
    if all.len() > MOST_PIECES {
        let mut whole: BTreeMap<String, Piece> = BTreeMap::new();
        for p in all {
            let end = p.start.saturating_add(p.length);
            let at = whole.entry(p.asset.clone()).or_insert_with(|| p.clone());
            let last = at.start.saturating_add(at.length).max(end);
            at.start = at.start.min(p.start);
            at.length = last.saturating_sub(at.start);
        }
        all = whole.into_values().take(MOST_PIECES).collect();
    }
    all
}

/// Add these at the end. The song is whole without them, so a line that
/// can't be written is no reason to stop a join.
pub(crate) fn note(root: &Path, all: &[MadeFrom]) {
    let write = || -> Result<()> {
        let file = root.join(PROJECT_DIR).join(MADE_FILE);
        // Not through a link, out of the song.
        if file.symlink_metadata().is_ok_and(|m| !m.is_file()) {
            return Ok(());
        }
        let mut text = Vec::new();
        // One that was cut off keeps to its own line.
        if !ends_a_line(&file) {
            text.push(b'\n');
        }
        for m in all {
            serde_json::to_writer(&mut text, m).map_err(std::io::Error::from)?;
            text.push(b'\n');
        }
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)?;
        Ok(f.write_all(&text)?)
    };
    if let Err(e) = write() {
        tracing::warn!("what it was made of isn't written down: {e}");
    }
}

fn ends_a_line(file: &Path) -> bool {
    use std::io::{Seek, SeekFrom};
    let last = || -> std::io::Result<u8> {
        let mut f = std::fs::File::open(file)?;
        f.seek(SeekFrom::End(-1))?;
        let mut b = [0];
        f.read_exact(&mut b)?;
        Ok(b[0])
    };
    last().map_or(true, |b| b == b'\n')
}

/// Go through what's written down, a line at a time, until `each` says stop.
/// Lines that aren't ours are passed over.
pub fn read(root: &Path, mut each: impl FnMut(MadeFrom) -> bool) {
    let path = root.join(PROJECT_DIR).join(MADE_FILE);
    if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return;
    }
    let Ok(file) = std::fs::File::open(path) else {
        return;
    };
    let mut file = std::io::BufReader::new(file.take(MOST_READ));
    let mut line = Vec::new();
    loop {
        line.clear();
        match (&mut file).take(MOST_LINE).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if let Ok(m) = serde_json::from_slice::<MadeFrom>(&line) {
            if !each(m) {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn one(made: &str, n: usize) -> MadeFrom {
        let clip = |i: usize| Clip {
            asset: format!("a-{i}"),
            start: i as i64,
            length: 10,
            ..Default::default()
        };
        let clips: Vec<Clip> = (0..n).map(clip).collect();
        MadeFrom {
            made: made.into(),
            how: How::Join,
            start: 0,
            rate: 48_000,
            moment: String::new(),
            of: pieces(clips.iter()),
        }
    }

    fn all(root: &Path) -> Vec<String> {
        let mut out = Vec::new();
        read(root, |m| {
            out.push(m.made);
            true
        });
        out
    }

    #[test]
    fn what_was_written_is_read_again_past_anything_that_isnt_ours() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join(PROJECT_DIR).join(MADE_FILE);
        fs::create_dir(d.path().join(PROJECT_DIR)).unwrap();
        assert!(all(d.path()).is_empty());
        note(d.path(), &[one("a", 2), one("b", 0)]);
        // The power went in the middle of a line; then a very long one.
        let mut text = fs::read(&file).unwrap();
        text.extend(b"{\"made\":\"c\",\"how\":\"jo");
        fs::write(&file, &text).unwrap();
        note(d.path(), &[one("d", 5_000)]);
        let mut text = fs::read(&file).unwrap();
        text.extend(vec![b'x'; 3 << 20]);
        text.extend(b"\n\xff\xfe\n[]\n{}\n");
        fs::write(&file, &text).unwrap();
        note(d.path(), &[one("e", 1)]);
        assert_eq!(all(d.path()), ["a", "b", "d", "e"]);
    }

    #[test]
    fn a_bounce_of_everything_is_still_a_short_line() {
        let mut clips = Vec::new();
        for i in 0..100_000i64 {
            clips.push(Clip {
                asset: format!("a-{:016x}", i % 3_000),
                start: i * 10,
                length: 10,
                ..Default::default()
            });
        }
        let of = pieces(clips.iter());
        assert_eq!(of.len(), MOST_PIECES);
        assert_eq!((of[0].start, of[0].length), (0, 990_010));
    }
}
