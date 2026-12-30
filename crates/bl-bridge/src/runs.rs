//! What this run does with plugins and which are off on this computer, across
//! the bridge (alpha piece 6). The rules are `bl_library::blame`'s and the
//! files `bl_library::runs`'; the engine says who is being called.

use crate::ffi::{BridgeCall, BridgeOff, BridgeStuck};
use bl_library::blame::{self, Call, Doing, Seen};
use bl_library::runs;
use std::path::Path;
use std::sync::Arc;

pub struct Run(runs::Run);
pub struct Notes(Arc<runs::Notes>);
#[derive(Default)]
pub struct HangWatch(blame::Watch);

pub fn run_start(dir: &str, after: u32) -> Box<Run> {
    Box::new(Run(runs::Run::start(Path::new(dir), after)))
}

impl Run {
    pub fn up(&mut self) {
        self.0.up();
    }

    pub fn end(&self) {
        self.0.end();
    }

    pub fn offers_safe(&self) -> bool {
        self.0.offers_safe()
    }

    pub fn go_safe(&mut self) {
        self.0.go_safe();
    }

    pub fn safe(&self) -> bool {
        self.0.safe()
    }

    pub fn is_off(&self, host: &str) -> bool {
        self.0.is_off(host)
    }

    pub fn off(&self) -> Vec<BridgeOff> {
        let one = |o: &runs::Off| BridgeOff {
            host: o.host.clone(),
            says: o.says(),
        };
        self.0.off().map(one).collect()
    }

    pub fn blamed(&self) -> usize {
        self.0.blamed().len()
    }

    pub fn turn(&mut self, host: &str, on: bool) -> bool {
        self.0.turn(host, on)
    }

    pub fn notes(&self) -> Box<Notes> {
        Box::new(Notes(self.0.notes()))
    }
}

impl Notes {
    pub fn enter(&self, host: &str, doing: u32) {
        self.0.enter(host, Doing::numbered(doing));
    }

    pub fn out(&self) {
        self.0.out();
    }

    pub fn loaded(&self, host: &str, module: &str) {
        self.0.loaded(host, module);
    }

    pub fn crashed(&self, host: &str, doing: u32) {
        self.0.crashed(host, Doing::numbered(doing));
    }

    pub fn stack(&self, text: &str) {
        self.0.stack(text);
    }

    pub fn hung(&self, host: &str, doing: u32) {
        self.0.hung(host, Doing::numbered(doing));
    }
}

pub fn hang_watch() -> Box<HangWatch> {
    Box::default()
}

impl HangWatch {
    pub fn look(
        &mut self,
        now_ms: u64,
        still_ms: u64,
        calls: &[BridgeCall],
        windows: &[String],
    ) -> BridgeStuck {
        let one = |c: &BridgeCall| Call {
            host: c.host.clone(),
            doing: Doing::numbered(c.doing),
            ms: c.ms,
            window: c.window,
        };
        let seen = Seen {
            still_ms,
            calls: calls.iter().map(one).collect(),
            windows: windows.to_vec(),
        };
        let mut out = BridgeStuck {
            asking: blame::asks(&seen).unwrap_or("").to_owned(),
            ..BridgeStuck::default()
        };
        if let Some(s) = self.0.look(now_ms, &seen) {
            [out.title, out.says] = s.says();
            let all = Doing::ALL.iter();
            out.doing = all.take_while(|d| **d != s.blame.doing).count() as u32;
            out.host = s.blame.host;
        }
        out
    }

    pub fn wait(&mut self) {
        self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_plugin_was_doing_keeps_its_number_across_the_bridge() {
        for n in 0..8 {
            let call = |ms| BridgeCall {
                host: "VST3:A".into(),
                doing: n,
                ms,
                window: false,
            };
            let mut w = hang_watch();
            assert_eq!(w.look(1, 0, &[call(0)], &[]).host, "");
            let s = w.look(2, 0, &[call(60_000)], &[]);
            assert_eq!((s.host.as_str(), s.doing), ("VST3:A", n));
            assert_eq!(s.title, "A isn't answering");
        }
    }

    #[test]
    fn a_crash_is_known_to_the_next_run_through_the_bridge() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().to_str().unwrap();
        let a = run_start(dir, 0);
        a.notes().crashed("VST3:A", 4);
        drop(a);
        let mut b = run_start(dir, 0);
        assert_eq!((b.blamed(), b.off().len()), (1, 1));
        assert!(b.off()[0].says.contains("playing") && b.is_off("VST3:A"));
        assert!(b.turn("VST3:A", true) && b.off().is_empty() && b.blamed() == 0);
        b.end();
    }
}
