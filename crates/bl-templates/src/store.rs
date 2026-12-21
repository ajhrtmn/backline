//! Where templates are kept: a port, and a store in memory.

use crate::format::{Kind, Template};
use std::collections::BTreeMap;

/// One saved template, as a list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub summary: String,
    /// Tracks and stacks in it.
    pub tracks: usize,
    /// When it was saved, ms since 1970 (0 when unknown).
    pub saved_ms: i64,
    /// Why it can't be used, if it can't.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    /// One with that name is there, and nobody said to replace it.
    Exists,
    Failed(String),
}

/// Names match whatever their case. Errors are sentences.
pub trait TemplateStore {
    /// Every one of a kind, by name.
    fn list(&self, kind: Kind) -> Result<Vec<Entry>, String>;
    /// `None` when there is none with that name.
    fn load(&self, kind: Kind, name: &str) -> Result<Option<Template>, String>;
    /// Keep one. With `replace`, the one it replaces is kept as an old copy.
    /// Gives whether there was one.
    fn save(&mut self, t: &Template, replace: bool) -> Result<bool, SaveError>;
    /// Take one off the list. It is kept as an old copy.
    fn remove(&mut self, kind: Kind, name: &str) -> Result<(), String>;
    /// An installed plugin's kept settings, by hash.
    fn state(&self, hash: &str) -> Result<Vec<u8>, String>;
    /// Keep an installed plugin's settings; gives their hash.
    fn keep_state(&mut self, bytes: &[u8]) -> Result<String, String>;
}

/// Kept until the program ends. Plugin states aren't kept: nothing that
/// uses this store runs installed plugins.
#[derive(Debug, Default)]
pub struct MemoryStore {
    all: BTreeMap<(Kind, String), Template>,
}

impl TemplateStore for MemoryStore {
    fn list(&self, kind: Kind) -> Result<Vec<Entry>, String> {
        Ok(self
            .all
            .iter()
            .filter(|((k, _), _)| *k == kind)
            .map(|(_, t)| Entry {
                name: t.name.clone(),
                summary: t.summary.clone(),
                tracks: t.count(),
                ..Default::default()
            })
            .collect())
    }

    fn load(&self, kind: Kind, name: &str) -> Result<Option<Template>, String> {
        Ok(self.all.get(&(kind, name.trim().to_lowercase())).cloned())
    }

    fn save(&mut self, t: &Template, replace: bool) -> Result<bool, SaveError> {
        let key = (t.kind, t.name.to_lowercase());
        if !replace && self.all.contains_key(&key) {
            return Err(SaveError::Exists);
        }
        Ok(self.all.insert(key, t.clone()).is_some())
    }

    fn remove(&mut self, kind: Kind, name: &str) -> Result<(), String> {
        self.all
            .remove(&(kind, name.trim().to_lowercase()))
            .map(|_| ())
            .ok_or_else(|| format!("there's no {} \"{}\"", kind.word(), name.trim()))
    }

    fn state(&self, _: &str) -> Result<Vec<u8>, String> {
        Err("plugin settings aren't kept here".into())
    }

    fn keep_state(&mut self, _: &[u8]) -> Result<String, String> {
        Err("plugin settings aren't kept here".into())
    }
}
