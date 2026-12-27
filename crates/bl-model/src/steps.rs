//! The undo stack. One thing you did is one step on it, except where Loro
//! needs two to be able to take it back ([`Steps::joined`]); those are undone
//! and redone together, so nobody sees the halves.

use crate::Result;
use loro::event::DiffEvent;
use loro::{LoroDoc, LoroResult, LoroValue, OnPush, UndoItemMeta, UndoManager};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

/// Steps that can be undone; older ones are let go.
const MOST: usize = 10_000;

pub(crate) struct Steps {
    undo: UndoManager,
    /// The last number given to steps that belong together; each carries it.
    last: i64,
    /// The one steps made now get.
    joined: Option<i64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Back,
    Forward,
}

impl Steps {
    pub(crate) fn new(doc: &LoroDoc) -> Steps {
        let mut undo = UndoManager::new(doc);
        undo.set_max_undo_steps(MOST);
        // A plugin's state being saved isn't something you did (ADR-0006).
        undo.add_exclude_origin_prefix(crate::plugin_state::STATE_ORIGIN);
        Steps {
            undo,
            last: 0,
            joined: None,
        }
    }

    pub(crate) fn group_start(&mut self) -> LoroResult<()> {
        self.undo.group_start()
    }

    pub(crate) fn group_end(&mut self) {
        self.undo.group_end();
    }

    /// Every step made until [`Steps::end_joined`] is undone and redone as one.
    pub(crate) fn start_joined(&mut self) {
        self.last += 1;
        self.mark(Some(self.last));
    }

    pub(crate) fn end_joined(&mut self) {
        self.mark(None);
    }

    pub(crate) fn undo(&mut self, doc: &LoroDoc) -> Result<bool> {
        self.go(doc, Way::Back)
    }

    pub(crate) fn redo(&mut self, doc: &LoroDoc) -> Result<bool> {
        self.go(doc, Way::Forward)
    }

    /// How many steps there are to undo.
    pub(crate) fn count(&self) -> usize {
        self.undo.undo_count()
    }

    /// Take back the step that was just made and failed, and nothing before
    /// it: there were `before` then. One whose edits come to nothing Loro
    /// passes over and undoes the step under it, something else you did;
    /// that's put back.
    pub(crate) fn take_back(&mut self, before: usize) -> Result<()> {
        if self.count() <= before && before < MOST {
            return Ok(());
        }
        let done = Arc::new(AtomicI64::new(0));
        let seen = done.clone();
        self.undo.set_on_pop(Some(Box::new(move |_, _, meta| {
            seen.store(group_of(&meta.value).unwrap_or(0), Ordering::Relaxed);
        })));
        let out = self.undo.undo();
        self.undo.set_on_pop(None);
        out?;
        if self.count() < before.min(MOST - 1) {
            let (joined, group) = (self.joined, done.load(Ordering::Relaxed));
            self.mark((group != 0).then_some(group));
            let out = self.undo.redo();
            self.mark(joined);
            out?;
        }
        Ok(())
    }

    fn mark(&mut self, group: Option<i64>) {
        self.joined = group;
        let numbered = |g: i64| -> OnPush {
            Box::new(move |_, _, _: Option<DiffEvent>| {
                let mut meta = UndoItemMeta::new();
                meta.set_value(LoroValue::I64(g));
                meta
            })
        };
        self.undo.set_on_push(group.map(numbered));
    }

    fn one(&mut self, way: Way) -> LoroResult<bool> {
        match way {
            Way::Back => self.undo.undo(),
            Way::Forward => self.undo.redo(),
        }
    }

    /// The group the next step belongs to, if it's one of several.
    fn next_group(&self, way: Way) -> Option<i64> {
        let value = match way {
            Way::Back => self.undo.top_undo_value(),
            Way::Forward => self.undo.top_redo_value(),
        };
        value.as_ref().and_then(group_of)
    }

    fn go(&mut self, doc: &LoroDoc, way: Way) -> Result<bool> {
        let Some(group) = self.next_group(way) else {
            return Ok(self.one(way)?);
        };
        doc.commit();
        let before = doc.state_frontiers();
        // What goes on the other stack belongs together there too.
        self.mark(Some(group));
        let done = Arc::new(AtomicI64::new(0));
        let seen = done.clone();
        self.undo.set_on_pop(Some(Box::new(move |_, _, meta| {
            seen.store(group_of(&meta.value).unwrap_or(0), Ordering::Relaxed);
        })));
        let out = self.together(way, group, &done);
        self.undo.set_on_pop(None);
        self.mark(None);
        // All of it or nothing: Loro can refuse a part when somebody else has
        // deleted what it's in, and may not manage to put the others back.
        if out.is_err() && doc.diff(&doc.state_frontiers(), &before)?.iter().count() > 0 {
            doc.revert_to(&before)?;
            doc.commit();
        }
        out
    }

    fn together(&mut self, way: Way, group: i64, done: &AtomicI64) -> Result<bool> {
        let other = match way {
            Way::Back => Way::Forward,
            Way::Forward => Way::Back,
        };
        let mut any = self.one(way)?;
        let mut made = 1;
        while self.next_group(way) == Some(group) {
            match self.one(way) {
                // Loro passes over a step that has nothing left to change
                // (somebody else's edit undid it) and takes the one after,
                // which is another thing you did: put that back.
                Ok(true) if done.load(Ordering::Relaxed) != group => {
                    self.mark(None);
                    self.one(other)?;
                    break;
                }
                Ok(did) => {
                    any |= did;
                    made += 1;
                }
                Err(e) => {
                    for _ in 0..made {
                        self.one(other)?;
                    }
                    return Err(e.into());
                }
            }
        }
        Ok(any)
    }
}

fn group_of(value: &LoroValue) -> Option<i64> {
    match value {
        LoroValue::I64(g) => Some(*g),
        _ => None,
    }
}
