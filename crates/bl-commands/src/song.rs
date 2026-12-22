//! Whole-song commands: what's in it, its title and tempo, undo, save.

use crate::lookup::with_paths;
use crate::registry::CommandSpec;
use crate::{CommandError, Outcome};

/// "120 BPM", or "120 BPM and 3 changes".
fn changes(first: impl std::fmt::Display, all: usize) -> String {
    match all {
        0 | 1 => first.to_string(),
        2 => format!("{first} and 1 change"),
        n => format!("{first} and {} changes", n - 1),
    }
}

pub(crate) const SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "info",
        aliases: &["song.info"],
        usage: "info",
        summary: "Show the song's title, rate, tempo and what's in it.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let s = ws.project().snapshot();
            let all = s.walk();
            let clips: usize = all.iter().map(|(_, n)| n.clips.len()).sum();
            let versions = ws.project().versions().len();
            let place = match ws.bundle() {
                Some(b) => format!("\nfolder: {}", bl_privacy::display_path(b.root())),
                None => "\nnot saved to a folder yet".into(),
            };
            let st = s.settings;
            let key = st.key.map(|k| format!(" · {k}")).unwrap_or_default();
            let click = match st.click {
                bl_model::ClickMode::Off => "click off",
                bl_model::ClickMode::Recording => "click while recording",
                bl_model::ClickMode::Always => "click always",
            };
            Ok(Outcome::said(format!(
                "\"{}\" · {} Hz · {} · {}{key}\n{click} ({:+.1} dB), count-in {} bar(s)\n{} tracks and stacks, {clips} clips, {versions} Versions{place}",
                s.title,
                s.sample_rate,
                changes(format!("{} BPM", s.tempo.start_bpm()), s.tempo.tempos().len()),
                changes(st.meter, s.tempo.meters().len()),
                st.click_level_db,
                st.count_in_bars,
                all.len()
            )))
        },
    },
    CommandSpec {
        name: "tracks",
        aliases: &["track.list", "ls"],
        usage: "tracks",
        summary: "List every track and stack, nested as in the arrange view.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let s = ws.project().snapshot();
            let depth: std::collections::HashMap<_, _> =
                s.walk().into_iter().map(|(d, n)| (n.id, d)).collect();
            let mut out = String::new();
            for (_, n) in with_paths(&s) {
                let d = depth.get(&n.id).copied().unwrap_or(0);
                let flags: Vec<&str> = [(n.armed, "R"), (n.mute, "M"), (n.solo, "S")]
                    .into_iter()
                    .filter_map(|(on, f)| on.then_some(f))
                    .collect();
                let flags = if flags.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", flags.join(" "))
                };
                let clips = if n.kind.holds_clips() {
                    format!(", {} clips", n.clips.len())
                } else {
                    String::new()
                };
                out.push_str(&format!(
                    "{}{} ({}) {:+.1} dB pan {:+.2}{clips}{flags}  id {}\n",
                    "  ".repeat(d),
                    n.name,
                    n.kind.as_str(),
                    n.fader_db,
                    n.pan,
                    n.id
                ));
            }
            if out.is_empty() {
                out = "no tracks yet (try: track.add audio \"Vox\")".into();
            }
            Ok(Outcome::said(out.trim_end()))
        },
    },
    CommandSpec {
        name: "song.title",
        aliases: &[],
        usage: "song.title <title>",
        summary: "Rename the song.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            ws.project_mut().set_title(a.at(0))?;
            let t = ws.project().snapshot().title;
            Ok(Outcome::changed(format!("the song is now called \"{t}\"")))
        },
    },
    CommandSpec {
        name: "song.tempo",
        aliases: &["tempo"],
        usage: "song.tempo <bpm>",
        summary: "Set the tempo the song starts in (20 to 999 BPM). Clips keep their bars; tempo.add changes it further on.",
        positional: (1, 1),
        flags: &[],
        run: |ws, a, _| {
            let bpm = a.number(0, "the tempo")?;
            ws.project_mut().set_tempo(bpm)?;
            let t = ws.project().tempo_map().start_bpm();
            Ok(Outcome::changed(format!("tempo {t} BPM")))
        },
    },
    CommandSpec {
        name: "undo",
        aliases: &[],
        usage: "undo",
        summary: "Undo your last change (never a collaborator's).",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            Ok(if ws.project_mut().undo()? {
                Outcome::changed("undone")
            } else {
                Outcome::said("nothing to undo")
            })
        },
    },
    CommandSpec {
        name: "redo",
        aliases: &[],
        usage: "redo",
        summary: "Redo what you last undid.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            Ok(if ws.project_mut().redo()? {
                Outcome::changed("redone")
            } else {
                Outcome::said("nothing to redo")
            })
        },
    },
    CommandSpec {
        name: "save",
        aliases: &["song.save"],
        usage: "save",
        summary: "Save the song to its project folder.",
        positional: (0, 0),
        flags: &[],
        run: |ws, _, _| {
            let b = ws.bundle().ok_or_else(|| {
                CommandError::Failed("this song isn't in a project folder yet".into())
            })?;
            b.save()?;
            Ok(Outcome::said(format!(
                "saved to {}",
                bl_privacy::display_path(b.root())
            )))
        },
    },
];
