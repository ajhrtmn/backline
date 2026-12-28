//! `backline render`: a song's mix by our own engine (ADR-0018), beside the
//! app's export, which Tracktion plays. It says what the new engine leaves
//! out.

use bl_engine::Render;
use bl_model::NodeKind;
use bl_project::{cores::Cores, sounds::SongSounds, ProjectBundle};
use bl_record::Mixdown;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

pub fn to_file(
    b: &ProjectBundle,
    to: &Path,
    replace: bool,
    out: &mut dyn Write,
) -> Result<(), String> {
    let begun = Instant::now();
    let song = b.engine_song();
    if (0..song.rows().len()).any(|row| song.is_rough(row)) {
        return Err(
            "some of its clips are stretched, and that sound isn't ready: \
                    open the song in Backline first"
                .into(),
        );
    }
    let mut sounds = SongSounds::of(b);
    let mut render = Render::new(&song, &mut sounds);
    let mut file = Mixdown::start(to, replace, song.rate(), Default::default())?;
    let cores = Cores::half();
    while let Some([l, r]) = render.next(&mut sounds, &cores)? {
        file.add(l, r)?;
    }
    let ends = (0..song.rows().len()).flat_map(|r| song.clips_of(r));
    let end = ends.map(|c| c.start + c.length).max().unwrap_or(0);
    let made = file.finish(end.max(0) as u64)?;
    let seconds = made.frames as f64 / f64::from(made.rate.max(1));
    let name = made.path.file_name().unwrap_or_default().to_string_lossy();
    let _ = writeln!(
        out,
        "rendered \"{name}\": {seconds:.1} s in {:.2} s",
        begun.elapsed().as_secs_f64()
    );

    let plays = |n: &&bl_play::EngineNode| n.active && n.kind == NodeKind::InstrumentTrack;
    let silent = song.rows().iter().filter(plays).count();
    let mix = render.engine().mix();
    let mut passed = mix.passed().to_vec();
    passed.sort_unstable();
    passed.dedup();
    let left_out = [
        (silent > 0).then(|| format!("instrument tracks ({silent})")),
        (!passed.is_empty()).then(|| format!("plugins it doesn't run ({})", passed.join(", "))),
        (!mix.lacks().is_empty()).then(|| format!("missing sounds ({})", mix.lacks().len())),
    ];
    let left_out: Vec<String> = left_out.into_iter().flatten().collect();
    if !left_out.is_empty() {
        let _ = writeln!(out, "left out: {}", left_out.join("; "));
    }
    Ok(())
}
