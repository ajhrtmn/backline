//! Times the stretchers and writes what they make, to listen to.
use bl_dsp::time_map::TimeMap;
use bl_dsp::{make_instrument, NoteEvent};
use std::path::Path;
use std::time::Instant;

const RATE: u32 = 48_000;
type Sound = Vec<Vec<f32>>;

extern "C" {
    fn sp_rubberband(
        finer: i32, rate: usize, ch: usize, x: *const *const f32, n: usize,
        pts: *const usize, npts: usize, y: *const *mut f32, m: usize,
    ) -> usize;
    fn sp_signalsmith(
        rate: usize, ch: usize, x: *const *const f32, n: usize,
        pts: *const usize, npts: usize, y: *const *mut f32, m: usize,
    );
}

/// Notes as (seconds, length, pitch, velocity), through one instrument.
fn play(kind: &str, seconds: f64, notes: &[(f64, f64, u8, u8)], set: &[(usize, f32)]) -> Sound {
    let mut i = make_instrument(kind, f64::from(RATE)).unwrap();
    for (k, v) in set {
        i.set(*k, *v);
    }
    let n = (seconds * f64::from(RATE)) as usize;
    let mut ev: Vec<(usize, u8, u8)> = Vec::new();
    for (at, len, p, v) in notes {
        ev.push(((at * f64::from(RATE)) as usize, *p, *v));
        ev.push((((at + len) * f64::from(RATE)) as usize, *p, 0));
    }
    ev.sort();
    let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
    let mut k = 0;
    for a in (0..n).step_by(256) {
        let b = (a + 256).min(n);
        let mut now = Vec::new();
        while k < ev.len() && ev[k].0 < b {
            let (at, p, v) = ev[k];
            now.push(NoteEvent { frame: (at - a) as u32, pitch: p, velocity: v });
            k += 1;
        }
        i.render(&now, &mut [&mut l[a..b], &mut r[a..b]]);
    }
    vec![l, r]
}

fn drums(seconds: f64) -> Sound {
    let s = 60.0 / 104.0 / 4.0; // a sixteenth at 104
    let mut v = Vec::new();
    for k in 0..(seconds / s) as usize {
        let (at, p) = (k as f64 * s, k % 16);
        if [0, 6, 10].contains(&p) { v.push((at, 0.1, 36, 118)); }
        if p == 4 || p == 12 { v.push((at, 0.1, 38, 112)); }
        if [7, 9, 15].contains(&p) { v.push((at, 0.1, 38, 34)); }
        if p % 2 == 0 { v.push((at, 0.05, if p == 14 { 46 } else { 42 }, 60 + (p as u8 % 4) * 14)); }
        if k % 64 >= 60 { v.push((at, 0.1, [50, 48, 45, 41][k % 4], 110)); }
        if k % 64 == 0 { v.push((at, 0.5, 49, 100)); }
    }
    play("drums", seconds, &v, &[])
}

fn add(to: &mut Sound, x: &Sound, g: f32) {
    for (a, b) in to.iter_mut().zip(x.iter().cycle()) {
        for (p, q) in a.iter_mut().zip(b) { *p += q * g; }
    }
}

fn mix(seconds: f64, voice: &Sound) -> Sound {
    let bar = 4.0 * 60.0 / 104.0;
    let chords: [[u8; 4]; 4] = [[57, 60, 64, 67], [53, 57, 60, 64], [48, 55, 60, 64], [55, 59, 62, 65]];
    let (mut keys, mut bass, mut pad) = (vec![], vec![], vec![]);
    for b in 0..(seconds / bar) as usize {
        let (at, c) = (b as f64 * bar, chords[b % 4]);
        for p in c {
            keys.push((at, bar * 0.45, p, 80));
            keys.push((at + bar * 0.625, bar * 0.3, p + 12, 64));
            pad.push((at, bar * 0.98, p, 60));
        }
        for k in 0..8 { bass.push((at + k as f64 * bar / 8.0, bar / 10.0, c[0] - 24, 100)); }
    }
    let mut m = drums(seconds);
    add(&mut m, &play("keys", seconds, &keys, &[]), 0.8);
    add(&mut m, &play("synth", seconds, &bass, &[]), 0.7);
    add(&mut m, &play("synth", seconds, &pad, &[]), 0.25);
    let n = m[0].len();
    let again: Sound = voice.iter().map(|c| c.iter().copied().cycle().take(n).collect()).collect();
    add(&mut m, &again, 0.6);
    let top = m.iter().flatten().fold(0f32, |a, v| a.max(v.abs())).max(1e-6);
    for v in m.iter_mut().flatten() { *v *= 0.9 / top; }
    m
}

/// A ramp: from 0.8 to 1.6 times as fast, a point every 60 ms or so.
fn ramp(n: usize) -> TimeMap {
    let out = n as f64 / 1.2;
    let k = (out / 3_000.0) as usize;
    let p = (0..=k).map(|i| {
        let y = i as f64 / k as f64;
        ((n as f64 * (0.8 * y + 0.4 * y * y) / 1.2).round() as u64, (y * out).round() as u64)
    });
    TimeMap::new(p.collect()).unwrap()
}

const ENGINES: [&str; 4] = ["rubberband-finer", "rubberband-faster", "signalsmith", "light"];

fn run(engine: &str, x: &Sound, map: &TimeMap) -> Sound {
    let (n, m) = (map.frames_in() as usize, map.frames_out() as usize);
    if engine == "light" {
        return bl_dsp::stretch::stretch_along(x, RATE, map, 0, &|| true).unwrap();
    }
    let pts: Vec<usize> = map.points().iter().flat_map(|p| [p.0 as usize, p.1 as usize]).collect();
    let mut y = vec![vec![0f32; m]; x.len()];
    let out: Vec<*mut f32> = y.iter_mut().map(|c| c.as_mut_ptr()).collect();
    if engine == "signalsmith" {
        let padded: Sound = x.iter().map(|c| { let mut c = c.clone(); c.resize(n + 48_000, 0.0); c }).collect();
        let i: Vec<*const f32> = padded.iter().map(|c| c.as_ptr()).collect();
        unsafe { sp_signalsmith(RATE as usize, x.len(), i.as_ptr(), n + 48_000, pts.as_ptr(), pts.len() / 2, out.as_ptr(), m) };
        return y;
    }
    let i: Vec<*const f32> = x.iter().map(|c| c.as_ptr()).collect();
    let got = unsafe {
        sp_rubberband(i32::from(engine.ends_with("finer")), RATE as usize, x.len(), i.as_ptr(), n,
            pts.as_ptr(), pts.len() / 2, out.as_ptr(), m)
    };
    if got != m { eprintln!("  {engine}: gave {got} frames for {m}"); }
    y
}

fn save(path: &Path, x: &Sound) {
    let spec = hound::WavSpec { channels: x.len() as u16, sample_rate: RATE, bits_per_sample: 24, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..x[0].len() {
        for c in x { w.write_sample((c[i].clamp(-1.0, 1.0) * 8_388_607.0) as i32).unwrap(); }
    }
    w.finalize().unwrap();
}

fn main() {
    let mut a = std::env::args().skip(1);
    let out = a.next().unwrap_or("out".into());
    std::fs::create_dir_all(&out).unwrap();
    let mut files: Vec<String> = a.collect();
    if files.is_empty() {
        files.push(concat!(env!("CARGO_MANIFEST_DIR"), "/../../third_party/tracktion_engine/modules/juce/examples/Assets/singing.ogg").into());
    }
    let read = |f: &str| -> Sound {
        let (i, v) = bl_project::media::conform(Path::new(f), RATE, Default::default()).unwrap();
        let ch = usize::from(i.channels);
        (0..2).map(|c| v.iter().skip(c % ch).step_by(ch).copied().collect()).collect()
    };
    let secs = std::env::var("SPIKE_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(20.0);
    let voice = read(&files[0]);
    let mut sounds = vec![("drums".to_string(), drums(secs)), ("voice".into(), voice.clone()), ("mix".into(), mix(secs, &voice))];
    for f in &files[1..] {
        sounds.push((Path::new(f).file_stem().unwrap().to_string_lossy().into(), read(f)));
    }
    println!("times real time (a minute of what is heard / time taken), one core, stereo, best of 3");
    println!("{:<10}{:<8}{}", "sound", "speed", ENGINES.map(|e| format!("{e:>19}")).concat());
    let mut worst = [f64::INFINITY; 4];
    for (name, x) in &sounds {
        save(&Path::new(&out).join(format!("{name}-0-original.wav")), x);
        let n = x[0].len();
        let maps = [
            ("0.80x", TimeMap::even(n as u64, (n as f64 / 0.8).round() as u64).unwrap()),
            ("1.25x", TimeMap::even(n as u64, (n as f64 / 1.25).round() as u64).unwrap()),
            ("2.00x", TimeMap::even(n as u64, (n as f64 / 2.0).round() as u64).unwrap()),
            ("ramp", ramp(n)),
        ];
        for (speed, map) in &maps {
            print!("{name:<10}{speed:<8}");
            for (k, e) in ENGINES.iter().enumerate() {
                let mut best = f64::INFINITY;
                let mut y = Vec::new();
                for _ in 0..3 {
                    let t = Instant::now();
                    y = run(e, x, map);
                    best = best.min(t.elapsed().as_secs_f64());
                }
                assert!(y.iter().flatten().all(|v| v.is_finite()) && y[0].len() as u64 == map.frames_out());
                let rt = map.frames_out() as f64 / f64::from(RATE) / best;
                worst[k] = worst[k].min(rt);
                print!("{rt:>19.1}");
                save(&Path::new(&out).join(format!("{name}-{speed}-{e}.wav")), &y);
            }
            println!();
        }
    }
    println!("{:<18}{}", "slowest", worst.map(|w| format!("{w:>19.1}")).concat());
}
