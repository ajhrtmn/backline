//! The index: one SQLite table of sounds. A cache, nothing more: a damaged
//! file, or one from another version, is thrown away and filled again from
//! the folders.

use bl_assets::loops::Look;
use bl_commands::library::{Sound, SoundPage, SoundQuery, MAX_PAGE};
use bl_loops::{fits_well, Facts, LoopKey, Song, Source};
use rusqlite::functions::FunctionFlags;
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use std::path::Path;
use std::time::Duration;

pub const FILE: &str = "index.db";
/// Goes up when the table's shape, or what is written in it, changes.
const SHAPE: i64 = 1;
/// Words one search looks at.
const MAX_SEARCH_WORDS: usize = 12;

type Sql<T> = rusqlite::Result<T>;

const TABLE: &str = "
CREATE TABLE IF NOT EXISTS sounds (
  id INTEGER PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,
  root TEXT NOT NULL,       -- the library folder it is in
  place TEXT NOT NULL,      -- the folders between that and the file
  name TEXT NOT NULL,       -- the file's name without its ending
  sorted TEXT NOT NULL,     -- the name, lower case
  words TEXT NOT NULL,      -- what a search looks through, lower case
  size INTEGER NOT NULL,
  modified INTEGER NOT NULL,
  print TEXT NOT NULL,      -- tells a moved file from a new one
  seconds REAL,
  tempo REAL, tempo_from TEXT, beats INTEGER, meter TEXT,
  tonic INTEGER, minor INTEGER, key_from TEXT,
  one_shot INTEGER, drums INTEGER NOT NULL, tags TEXT NOT NULL,
  heard INTEGER NOT NULL,   -- listened to, or no need
  favourite INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS by_name ON sounds (sorted, id);
CREATE INDEX IF NOT EXISTS by_root ON sounds (root);
CREATE INDEX IF NOT EXISTS by_print ON sounds (print);
CREATE INDEX IF NOT EXISTS to_hear ON sounds (id) WHERE heard = 0;
";

const COLUMNS: &str = "path, name, place, seconds, tempo, tempo_from, beats, meter, tonic, minor, key_from, one_shot, drums, tags, favourite";

pub struct Index {
    db: Connection,
}

/// A row to write.
pub struct Entry<'a> {
    pub path: &'a str,
    pub root: &'a str,
    pub size: u64,
    pub modified: i64,
    pub print: &'a str,
    pub look: &'a Look,
    /// For a new row; one that is there keeps its star as it is.
    pub favourite: bool,
}

/// What the index remembers of a file, to tell whether it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub size: u64,
    pub modified: i64,
    pub root: String,
}

impl Index {
    /// Open the index in `dir`, starting again if it can't be used. The
    /// flag says it is empty because of that.
    pub fn open(dir: &Path) -> Result<(Index, bool), String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = dir.join(FILE);
        let had_one = path.exists();
        match Self::try_open(&path) {
            Ok(Some(i)) => return Ok((i, false)),
            Ok(None) => tracing::info!("library: the index is another version's; filling it again"),
            Err(e) => tracing::warn!("library: {}: {e}; filling it again", path.display()),
        }
        for end in ["", "-wal", "-shm"] {
            let p = dir.join(format!("{FILE}{end}"));
            if p.exists() {
                std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            }
        }
        match Self::try_open(&path) {
            Ok(Some(i)) => Ok((i, had_one)),
            Ok(None) => Err("the library index keeps changing version".into()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// `None` when it is another version's.
    fn try_open(path: &Path) -> Sql<Option<Index>> {
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(5))?;
        // Readers don't wait for the scan's writes.
        db.pragma_update(None, "journal_mode", "wal")?;
        // It's a cache: losing the last second to a power cut is fine.
        db.pragma_update(None, "synchronous", "off")?;
        db.pragma_update(None, "trusted_schema", false)?;
        let shape: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let tables: i64 = db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
        if shape != SHAPE && (shape != 0 || tables != 0) {
            return Ok(None);
        }
        db.execute_batch(TABLE)?;
        db.pragma_update(None, "user_version", SHAPE)?;
        let ok: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if ok != "ok" {
            return Ok(None);
        }
        db.create_scalar_function(
            "fits",
            8,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |c| {
                // fits(tempo, tonic, minor, one_shot, drums, song tempo, tonic, minor)
                let facts = Facts {
                    tempo: c.get(0)?,
                    key: key(c.get(1)?, c.get(2)?),
                    one_shot: c.get(3)?,
                    drums: c.get(4)?,
                    ..Facts::default()
                };
                let song = Song {
                    tempo: c.get(5)?,
                    key: c
                        .get::<Option<u8>>(6)?
                        .map(|tonic| bl_model_key(tonic, c.get(7).unwrap_or(false))),
                };
                Ok(fits_well(&facts, &song))
            },
        )?;
        Ok(Some(Index { db }))
    }

    /// Run `f` as one change to the file: many rows for the price of one.
    pub fn together<T>(&mut self, f: impl FnOnce(&Index) -> Sql<T>) -> Sql<T> {
        self.db.execute_batch("BEGIN IMMEDIATE")?;
        let r = f(self);
        self.db
            .execute_batch(if r.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        r
    }

    pub fn known(&self, path: &str) -> Sql<Option<Known>> {
        self.db
            .prepare_cached("SELECT size, modified, root FROM sounds WHERE path = ?")?
            .query_row([path], |r| {
                Ok(Known {
                    size: r.get::<_, i64>(0)? as u64,
                    modified: r.get(1)?,
                    root: r.get(2)?,
                })
            })
            .optional()
    }

    /// Every path indexed under `root`.
    pub fn paths(&self, root: &str) -> Sql<Vec<String>> {
        self.db
            .prepare_cached("SELECT path FROM sounds WHERE root = ?")?
            .query_map([root], |r| r.get(0))?
            .collect()
    }

    /// Paths of files with the same contents, as far as a quick look tells.
    pub fn same_print(&self, print: &str) -> Sql<Vec<String>> {
        self.db
            .prepare_cached("SELECT path FROM sounds WHERE print = ? LIMIT 32")?
            .query_map([print], |r| r.get(0))?
            .collect()
    }

    pub fn put(&self, e: &Entry) -> Sql<()> {
        let path = Path::new(e.path);
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let place = path
            .parent()
            .and_then(|p| p.strip_prefix(e.root).ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let f = &e.look.facts;
        let root_name = Path::new(e.root)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut words = [&name, &place, &root_name, &f.tags.join(" ")]
            .map(|s| s.to_lowercase())
            .join("\n");
        if f.drums {
            words += "\ndrums";
        }
        self.db
            .prepare_cached(
                "INSERT INTO sounds (path, root, place, name, sorted, words, size, modified, print,
                   seconds, tempo, tempo_from, beats, meter, tonic, minor, key_from, one_shot, drums, tags, heard, favourite)
                 VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
                 ON CONFLICT (path) DO UPDATE SET root=excluded.root, place=excluded.place, name=excluded.name,
                   sorted=excluded.sorted, words=excluded.words, size=excluded.size, modified=excluded.modified,
                   print=excluded.print, seconds=excluded.seconds, tempo=excluded.tempo, tempo_from=excluded.tempo_from,
                   beats=excluded.beats, meter=excluded.meter, tonic=excluded.tonic, minor=excluded.minor,
                   key_from=excluded.key_from, one_shot=excluded.one_shot, drums=excluded.drums, tags=excluded.tags,
                   heard=excluded.heard",
            )?
            .execute(params![
                e.path,
                e.root,
                place,
                name,
                name.to_lowercase(),
                words,
                e.size as i64,
                e.modified,
                e.print,
                e.look.seconds,
                f.tempo,
                f.tempo_from.map(Source::as_str),
                f.beats,
                f.meter.map(|(a, b)| format!("{a}/{b}")),
                f.key.map(|k| k.tonic),
                f.key.and_then(|k| k.minor),
                f.key_from.map(Source::as_str),
                f.one_shot,
                f.drums,
                f.tags.join("\n"),
                e.look.listened,
                e.favourite,
            ])?;
        Ok(())
    }

    /// The same file under a new name: what is known about it stays.
    pub fn look_of(&self, path: &str) -> Sql<Option<Look>> {
        self.db
            .prepare_cached(&format!(
                "SELECT {COLUMNS}, heard FROM sounds WHERE path = ?"
            ))?
            .query_row([path], |r| {
                let s = sound(r)?;
                Ok(Look {
                    facts: s.facts,
                    seconds: s.seconds,
                    listened: r.get(15)?,
                    ..Look::default()
                })
            })
            .optional()
    }

    pub fn forget(&self, path: &str) -> Sql<()> {
        self.db
            .prepare_cached("DELETE FROM sounds WHERE path = ?")?
            .execute([path])?;
        Ok(())
    }

    pub fn forget_root(&self, root: &str) -> Sql<usize> {
        self.db.execute("DELETE FROM sounds WHERE root = ?", [root])
    }

    /// Roots that have rows.
    pub fn roots(&self) -> Sql<Vec<(String, usize)>> {
        self.db
            .prepare_cached("SELECT root, count(*) FROM sounds GROUP BY root")?
            .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?
            .collect()
    }

    pub fn to_hear(&self) -> Sql<usize> {
        self.db
            .prepare_cached("SELECT count(*) FROM sounds WHERE heard = 0")?
            .query_row([], |r| r.get::<_, i64>(0))
            .map(|n| n as usize)
    }

    /// Some files nobody has listened to yet, after row `after`.
    pub fn next_to_hear(&self, after: i64, most: usize) -> Sql<Vec<(i64, String)>> {
        self.db
            .prepare_cached(
                "SELECT id, path FROM sounds WHERE heard = 0 AND id > ? ORDER BY id LIMIT ?",
            )?
            .query_map(params![after, most as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect()
    }

    pub fn set_favourite(&self, path: &str, on: bool) -> Sql<bool> {
        Ok(self
            .db
            .prepare_cached("UPDATE sounds SET favourite = ? WHERE path = ?")?
            .execute(params![on, path])?
            > 0)
    }

    pub fn print_of(&self, path: &str) -> Sql<Option<String>> {
        self.db
            .prepare_cached("SELECT print FROM sounds WHERE path = ?")?
            .query_row([path], |r| r.get(0))
            .optional()
    }

    pub fn has(&self, path: &str) -> Sql<bool> {
        Ok(self.known(path)?.is_some())
    }

    /// Make the stars match `favourites`.
    pub fn sync_favourites<'a>(&self, favourites: impl Iterator<Item = &'a String>) -> Sql<()> {
        self.db
            .execute("UPDATE sounds SET favourite = 0 WHERE favourite <> 0", [])?;
        for f in favourites {
            self.set_favourite(f, true)?;
        }
        Ok(())
    }

    pub fn sound(&self, path: &str) -> Sql<Option<Sound>> {
        self.db
            .prepare_cached(&format!("SELECT {COLUMNS} FROM sounds WHERE path = ?1"))?
            .query_row([path], sound)
            .optional()
    }

    pub fn search(&self, q: &SoundQuery) -> Sql<SoundPage> {
        let (wh, values) = conditions(q);
        let total: i64 = self
            .db
            .prepare_cached(&format!("SELECT count(*) FROM sounds{wh}"))?
            .query_row(params_from_iter(values.iter()), |r| r.get(0))?;
        let total = total as usize;
        if total <= q.offset {
            return Ok(SoundPage {
                total,
                sounds: Vec::new(),
            });
        }
        let mut page = values;
        page.push(Value::Integer(q.limit.min(MAX_PAGE) as i64));
        page.push(Value::Integer(i64::try_from(q.offset).unwrap_or(i64::MAX)));
        // Walking the names in order stops as soon as the page is full, but
        // each sound it looks at is somewhere else in the file: five times as
        // slow as reading straight through. So few are read and then sorted
        // (the pluses keep SQLite off the index of names).
        let order = if total <= FEW {
            "+sorted, +id"
        } else {
            "sorted, id"
        };
        let sounds = self
            .db
            .prepare_cached(&format!(
                "SELECT {COLUMNS} FROM sounds{wh} ORDER BY {order} LIMIT ? OFFSET ?"
            ))?
            .query_map(params_from_iter(page.iter()), sound)?
            .collect::<Sql<Vec<Sound>>>()?;
        Ok(SoundPage { total, sounds })
    }
}

/// Up to this many found sounds are sorted instead of read in order.
const FEW: usize = 2_000;

/// The query's `WHERE`, with a `?` for every value: nothing typed ever
/// becomes part of the SQL.
fn conditions(q: &SoundQuery) -> (String, Vec<Value>) {
    let mut parts: Vec<&str> = Vec::new();
    let mut values: Vec<Value> = Vec::new();
    for w in q.text.split_whitespace().take(MAX_SEARCH_WORDS) {
        parts.push("instr(words, ?) > 0");
        values.push(Value::Text(w.to_lowercase()));
    }
    match q.loops {
        Some(true) => parts.push("tempo IS NOT NULL AND one_shot IS NOT 1"),
        Some(false) => parts.push("one_shot = 1"),
        None => {}
    }
    if q.favourites {
        parts.push("favourite = 1");
    }
    if let Some(f) = &q.folder {
        // Below it: "/Drums" must not take in "/Drums 2".
        let f = f.trim_end_matches(['/', '\\']);
        parts.push("(substr(path, 1, ?) = ? OR substr(path, 1, ?) = ?)");
        for sep in ['/', '\\'] {
            let below = format!("{f}{sep}");
            values.push(Value::Integer(below.chars().count() as i64));
            values.push(Value::Text(below));
        }
    }
    if let Some((lo, hi)) = q.tempo {
        parts.push("tempo BETWEEN ? AND ?");
        values.push(Value::Real(lo));
        values.push(Value::Real(hi));
    }
    if let Some(k) = q.key {
        parts.push("tonic = ?");
        values.push(Value::Integer(k.tonic.into()));
        if let Some(m) = k.minor {
            parts.push("(minor IS NULL OR minor = ?)");
            values.push(Value::Integer(m.into()));
        }
    }
    if let Some(s) = q.fits {
        parts.push("fits(tempo, tonic, minor, one_shot, drums, ?, ?, ?)");
        values.push(Value::Real(s.tempo));
        values.push(
            s.key
                .map_or(Value::Null, |k| Value::Integer(k.tonic.into())),
        );
        values.push(Value::Integer(s.key.is_some_and(|k| k.minor).into()));
    }
    if parts.is_empty() {
        return (String::new(), values);
    }
    (format!(" WHERE {}", parts.join(" AND ")), values)
}

fn bl_model_key(tonic: u8, minor: bool) -> bl_loops::Key {
    bl_loops::Key {
        tonic: tonic % 12,
        minor,
    }
}

fn key(tonic: Option<u8>, minor: Option<bool>) -> Option<LoopKey> {
    tonic.map(|t| LoopKey::new(t, minor))
}

fn sound(r: &Row) -> Sql<Sound> {
    let source = |i: usize| -> Sql<Option<Source>> {
        Ok(r.get::<_, Option<String>>(i)?
            .and_then(|s| Source::parse(&s)))
    };
    let tags: String = r.get(13)?;
    Ok(Sound {
        path: r.get(0)?,
        name: r.get(1)?,
        place: r.get(2)?,
        seconds: r.get(3)?,
        facts: Facts {
            tempo: r.get(4)?,
            tempo_from: source(5)?,
            beats: r.get(6)?,
            meter: r.get::<_, Option<String>>(7)?.and_then(|m| {
                let (a, b) = m.split_once('/')?;
                Some((a.parse().ok()?, b.parse().ok()?))
            }),
            key: key(r.get(8)?, r.get(9)?),
            key_from: source(10)?,
            one_shot: r.get(11)?,
            drums: r.get(12)?,
            tags: tags.lines().map(str::to_owned).collect(),
        },
        favourite: r.get(14)?,
    })
}
