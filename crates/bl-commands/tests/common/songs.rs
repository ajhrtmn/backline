//! Songs for tests of what's brought and chosen: clips over whole bars, each of
//! a file by itself, so that what's heard can be written as letters.
#![allow(dead_code)]

use bl_commands::{run, Context, Workspace};
use bl_model::{Clip, NodeSnapshot, ProjectSnapshot};
use bl_project::ProjectBundle;

pub const CTX: Context = Context {
    now_ms: 1_766_000_000_000,
};

pub fn ok(ws: &mut dyn Workspace, line: &str) -> String {
    match run(ws, line, &CTX) {
        Ok(o) => o.message,
        Err(e) => panic!("`{line}` failed: {e}"),
    }
}

pub fn err(ws: &mut dyn Workspace, line: &str) -> String {
    run(ws, line, &CTX).expect_err(line).to_string()
}

pub const BAR: i64 = 96_000;

/// A clip of a file by itself, over whole bars from 1.
pub fn put(ws: &mut dyn Workspace, track: &str, asset: &str, from: i64, to: i64) {
    let s = ws.project().snapshot();
    let t = named(&s, track).id;
    let c = Clip {
        asset: asset.into(),
        start: (from - 1) * BAR,
        length: (to - from) * BAR,
        offset: 48_000,
        ..Clip::default()
    };
    ws.project_mut().add_clip(t, &c).unwrap();
}

pub fn named<'a>(s: &'a ProjectSnapshot, name: &str) -> &'a NodeSnapshot {
    let all = s.walk();
    let found = all.iter().find(|(_, n)| n.name == name);
    found.unwrap_or_else(|| panic!("no {name}")).1
}

pub fn now(b: &ProjectBundle) -> ProjectSnapshot {
    b.project().snapshot()
}

/// Which file is heard in the middle of each of the first bars.
pub fn heard(s: &ProjectSnapshot, track: &str, bars: i64) -> String {
    let clips = &named(s, track).clips;
    let playing: Vec<Clip> = clips.iter().filter(|c| !c.muted).cloned().collect();
    let pieces = bl_model::layout(&playing, s.sample_rate).pieces;
    let at = |bar: i64| {
        let mid = bar * BAR + BAR / 2;
        let p = pieces.iter().find(|p| p.start <= mid && mid < p.end)?;
        playing
            .iter()
            .find(|c| c.id == p.clip)?
            .asset
            .chars()
            .next()
    };
    (0..bars).map(|b| at(b).unwrap_or('-')).collect()
}
