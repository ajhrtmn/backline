//! What the edit window draws waveforms from, read on threads of its own:
//! each file's outline, kept in `Project/Cache/Waves` so a song opens with
//! its waveforms at once, and pieces of samples for a close look.
//!
//! [`Waves::want`] says what is on screen and missing; anything asked for
//! before and not named again is dropped if nobody has started on it.
//! [`Waves::take`] gives what has been read since.

use crate::copies::Source;
use crate::media::{at_rate, CACHE_DIR};
use crate::patched::{Over, Patched};
use crate::rf64::{for_samples, head};
use crate::shelf;
use bl_assets::ProjectFolder;
use bl_edit::overview::{pair_of, Ask, Made, Outliner, Overview, Pair, MOST_PAIRS, PAIR, PIECE};
use bl_edit::Peaks;
use bl_model::Patches;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

pub const WAVES_DIR: &str = "Waves";
const WAVE_END: &str = "wave";
/// At most so much of them: outlines of some 500 hours.
const MOST_KEPT: u64 = 256 << 20;
const THREADS: usize = 2;
/// Files looked up in one go, on the window's thread.
const AT_ONCE: usize = 32;
/// Frames read between two looks at whether to stop.
const STRETCH: u64 = 1 << 19;
const MAGIC: &[u8; 8] = b"BLWAVE01";

struct Job {
    ask: Ask,
    source: Source,
    rate: u32,
}

#[derive(Default)]
struct State {
    /// Not begun, the next one last.
    left: Vec<Job>,
    doing: Vec<Ask>,
    done: Vec<(Ask, Made)>,
    threads: Vec<JoinHandle<()>>,
}

struct Shared {
    cache: PathBuf,
    state: Mutex<State>,
    wake: Condvar,
    stop: AtomicBool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Waves {
    shared: Arc<Shared>,
    /// Another number for every song opened, so one's waveforms are never
    /// taken for another's.
    pub id: u64,
}

impl Drop for Waves {
    /// Nothing in the song's folder is open or written after this.
    fn drop(&mut self) {
        let threads = {
            let mut st = self.shared.lock();
            self.shared.stop.store(true, Ordering::Release);
            st.left.clear();
            std::mem::take(&mut st.threads)
        };
        self.shared.wake.notify_all();
        for t in threads {
            let _ = t.join();
        }
    }
}

impl Waves {
    pub(crate) fn of(folder: &ProjectFolder) -> Waves {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let cache = folder.root().join(crate::PROJECT_DIR).join(CACHE_DIR);
        Waves {
            shared: Arc::new(Shared {
                cache,
                state: Mutex::default(),
                wake: Condvar::new(),
                stop: AtomicBool::new(false),
            }),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
        }
    }

    pub(crate) fn want(
        &self,
        asks: Vec<Ask>,
        rate: u32,
        source: &dyn Fn(&str) -> Result<Source, String>,
    ) {
        let mut st = self.shared.lock();
        let mut before = std::mem::take(&mut st.left);
        let mut looked = 0;
        for ask in asks {
            let waiting = |a: &Ask| *a == ask;
            if st.doing.iter().any(waiting) || st.done.iter().any(|(a, _)| waiting(a)) {
                continue;
            }
            if let Some(i) = before.iter().position(|j| j.ask == ask) {
                let job = before.swap_remove(i);
                st.left.push(job);
                continue;
            }
            looked += 1;
            if looked > AT_ONCE {
                continue; // it's still on screen next time
            }
            match source(&ask.asset) {
                Ok(source) => st.left.push(Job { ask, source, rate }),
                Err(e) => st.done.push((ask, Made::Failed(e))),
            }
        }
        // The first asked for comes first.
        st.left.reverse();
        if st.left.is_empty() {
            return;
        }
        while st.threads.len() < THREADS {
            let s = self.shared.clone();
            let made = std::thread::Builder::new().name("waveforms".into());
            match made.spawn(move || work(&s)) {
                Ok(t) => st.threads.push(t),
                Err(e) => {
                    tracing::warn!("no thread to read waveforms on: {e}");
                    break;
                }
            }
        }
        drop(st);
        self.shared.wake.notify_all();
    }

    /// What has been read since this was last called.
    pub fn take(&self) -> Vec<(Ask, Made)> {
        std::mem::take(&mut self.shared.lock().done)
    }

    /// Whether anything asked for is still to come.
    pub fn busy(&self) -> bool {
        let st = self.shared.lock();
        !(st.left.is_empty() && st.doing.is_empty() && st.done.is_empty())
    }
}

fn work(s: &Shared) {
    loop {
        let job = {
            let mut st = s.lock();
            loop {
                if s.stop.load(Ordering::Acquire) {
                    return;
                }
                if let Some(job) = st.left.pop() {
                    st.doing.push(job.ask.clone());
                    break job;
                }
                st = s.wake.wait(st).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read(s, &job)))
            .unwrap_or_else(|_| Err("Backline couldn't make sense of this file".into()));
        let mut st = s.lock();
        st.doing.retain(|a| *a != job.ask);
        if s.stop.load(Ordering::Acquire) {
            return;
        }
        let made = made.unwrap_or_else(|e| {
            tracing::debug!("no waveform: {e}");
            Made::Failed(e)
        });
        st.done.push((job.ask, made));
    }
}

fn read(s: &Shared, job: &Job) -> Result<Made, String> {
    let Source { file, hash, root } = &job.source;
    let patches = &job.ask.patches;
    let short = &hash.get(..16).unwrap_or(hash);
    let kept = s
        .cache
        .join(WAVES_DIR)
        .join(format!("{short}-{}.{WAVE_END}", job.rate));
    if job.ask.piece.is_none() {
        if let Some(o) = load(&kept) {
            if patches.is_empty() {
                return Ok(Made::Outline(o));
            }
            let path = at_rate(file, hash, &s.cache, job.rate).map_err(|e| e.to_string())?;
            return patched(o, &path, root, patches).map(Made::Outline);
        }
    }
    let path = at_rate(file, hash, &s.cache, job.rate).map_err(|e| e.to_string())?;
    if let Some(k) = job.ask.piece {
        return piece(&path, root, patches, k).map(Made::Piece);
    }
    let o = outline(&path, &s.stop)?;
    if let Err(e) = keep(&kept, &o) {
        // Read again next time, then.
        tracing::warn!("a waveform wasn't kept: {e}");
    }
    match patches.is_empty() {
        true => Ok(Made::Outline(o)),
        false => patched(o, &path, root, patches).map(Made::Outline),
    }
}

/// The recording's outline as a clip with these patches plays it: only the
/// pairs a patch is in are read again.
fn patched(o: Overview, path: &Path, root: &Path, patches: &Patches) -> Result<Overview, String> {
    let mut file = Patched::open(path, root, patches, (0, i64::MAX))?;
    let channels = usize::from(file.info().channels).max(1);
    let mut lanes: Vec<Vec<Pair>> = (0..o.lanes()).map(|l| o.finest(l).to_vec()).collect();
    let long = PAIR as i64;
    let mut done = -1;
    for (h, _) in patches.heard_in(0, i64::try_from(o.frames()).unwrap_or(i64::MAX)) {
        for k in (h.from / long).max(done + 1)..=(h.to - 1) / long {
            let at = k as u64 * PAIR as u64;
            let n = (o.frames() - at).min(PAIR as u64) as usize;
            let mut x = vec![vec![0.0; n]; channels];
            file.read(
                at,
                &mut x.iter_mut().map(Vec::as_mut_slice).collect::<Vec<_>>(),
            )?;
            for (lane, x) in lanes.iter_mut().zip(&x) {
                if let Some(p) = lane.get_mut(k as usize) {
                    *p = pair_of(x);
                }
            }
            done = k;
        }
    }
    Overview::new(o.frames(), lanes).ok_or_else(|| "it doesn't fit its recording".into())
}

fn outline(path: &Path, stop: &AtomicBool) -> Result<Overview, String> {
    let h = head(path)?;
    let long = || format!("{}: too long to draw", path.display());
    if h.info.frames.div_ceil(PAIR as u64) > MOST_PAIRS as u64 {
        return Err(long());
    }
    let mut o = Outliner::new(h.info.channels.into());
    let mut at = 0;
    while at < h.info.frames {
        if stop.load(Ordering::Acquire) {
            return Err("stopped".into());
        }
        for_samples(path, &h, at, STRETCH, |v| o.add(v))?;
        at += STRETCH;
    }
    o.finish().ok_or_else(long)
}

fn piece(path: &Path, root: &Path, patches: &Patches, k: u64) -> Result<Vec<Peaks>, String> {
    let h = head(path)?;
    let channels = usize::from(h.info.channels).max(1);
    let mut lanes = vec![Vec::new(); channels.min(2)];
    let mut i = 0;
    for_samples(path, &h, k.saturating_mul(PIECE), PIECE, |v| {
        if let Some(lane) = lanes.get_mut(i) {
            lane.push(v);
        }
        i = (i + 1) % channels;
    })?;
    let at = k.saturating_mul(PIECE);
    let from = i64::try_from(at).unwrap_or(i64::MAX);
    let within = (from, from.saturating_add(PIECE as i64));
    let over = Over::read(root, patches, within, h.info.channels);
    over.lay(
        at,
        &mut lanes.iter_mut().map(Vec::as_mut_slice).collect::<Vec<_>>(),
    );
    Ok(lanes.into_iter().map(|l| Peaks::new(l.into())).collect())
}

/// Magic, frames, lanes, each lane's pairs, and a check of all of it.
fn keep(path: &Path, o: &Overview) -> std::io::Result<()> {
    static PART: AtomicU64 = AtomicU64::new(0);
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&o.frames().to_le_bytes());
    out.push(o.lanes() as u8);
    for lane in 0..o.lanes() {
        for v in o.finest(lane).iter().flatten() {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    let check = blake3::hash(&out);
    out.extend_from_slice(check.as_bytes());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let (pid, n) = (std::process::id(), PART.fetch_add(1, Ordering::Relaxed));
    let part = path.with_extension(format!("{pid}-{n}.part"));
    let written = std::fs::write(&part, &out).and_then(|()| std::fs::rename(&part, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// Clear the longest unused outlines, and what a program that ended left.
pub(crate) fn make_room(cache: &Path) {
    let kind = |p: &Path| match p.extension().and_then(|e| e.to_str()) {
        Some(WAVE_END) => shelf::Kind::Whole,
        Some("part") => shelf::Kind::Part,
        _ => shelf::Kind::Other,
    };
    shelf::make_room(&[cache.join(WAVES_DIR)], MOST_KEPT, &kind, &|_| false);
}

/// A kept outline, if it's whole. Anything else is made again.
fn load(path: &Path) -> Option<Overview> {
    const MOST: u64 = 8 + 8 + 1 + 32 + 2 * 4 * MOST_PAIRS as u64;
    if std::fs::metadata(path).ok()?.len() > MOST {
        return None;
    }
    let all = std::fs::read(path).ok()?;
    let (said, check) = all.split_at_checked(all.len().checked_sub(32)?)?;
    if blake3::hash(said).as_bytes() != check {
        return None;
    }
    shelf::used(path);
    let (frames, rest) = said.strip_prefix(MAGIC)?.split_first_chunk::<8>()?;
    let (&lanes, pairs) = rest.split_first()?;
    let pairs: Vec<Pair> = pairs
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| {
            [
                i16::from_le_bytes([b[0], b[1]]),
                i16::from_le_bytes([b[2], b[3]]),
            ]
        })
        .collect();
    let frames = u64::from_le_bytes(*frames);
    let each = usize::try_from(frames.div_ceil(PAIR as u64)).ok()?;
    if !(1..=2).contains(&lanes) || each.checked_mul(lanes.into())? != pairs.len() {
        return None;
    }
    let finest = (0..usize::from(lanes)).map(|l| pairs[l * each..(l + 1) * each].to_vec());
    Overview::new(frames, finest.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProjectBundle;
    use bl_model::NodeKind;
    use std::time::{Duration, Instant};

    /// A song with one file of `x`, and the file's id.
    fn song(dir: &Path, x: &[f32], channels: u16) -> (ProjectBundle, String) {
        let spec = hound::WavSpec {
            channels,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let wav = dir.join("a.wav");
        let mut w = hound::WavWriter::create(&wav, spec).unwrap();
        x.iter().for_each(|v| w.write_sample(*v).unwrap());
        w.finalize().unwrap();
        let mut b = ProjectBundle::create(dir.join("A.backline"), "A", None).unwrap();
        let p = b.project_mut();
        let t = p.add_node(None, NodeKind::AudioTrack, "T").unwrap();
        let made = b.import_audio(&wav, t, 0).unwrap();
        let asset = made.clip.asset.clone();
        (b, asset)
    }

    fn ask(asset: &str, piece: Option<u64>) -> Ask {
        Ask {
            asset: asset.into(),
            patches: Patches::default(),
            piece,
        }
    }

    fn answer(b: &ProjectBundle, asks: Vec<Ask>) -> Vec<(Ask, Made)> {
        let (n, mut out) = (asks.len(), Vec::new());
        let end = Instant::now() + Duration::from_secs(30);
        while out.len() < n {
            assert!(Instant::now() < end, "no answer");
            // As the window does: what's still missing, again and again.
            let left = asks.iter().filter(|a| !out.iter().any(|(b, _)| b == *a));
            b.want_waves(left.cloned().collect());
            out.extend(b.waves().take());
            std::thread::sleep(Duration::from_millis(1));
        }
        out
    }

    fn outline_of(b: &ProjectBundle, asset: &str) -> Result<Overview, String> {
        match answer(b, vec![ask(asset, None)]).remove(0).1 {
            Made::Outline(o) => Ok(o),
            Made::Failed(e) => Err(e),
            Made::Piece(_) => panic!("a piece"),
        }
    }

    fn kept(b: &ProjectBundle) -> PathBuf {
        let dir = b.root().join("Project/Cache/Waves");
        let mut files = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path());
        let one = files.next().unwrap();
        assert!(files.next().is_none(), "one file, and nothing half made");
        one
    }

    #[test]
    fn the_outline_and_the_pieces_are_of_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let n = PIECE as usize + 1_000;
        let x: Vec<f32> = (0..n)
            .flat_map(|i| [i as f32 / n as f32, if i == n - 1 { -0.5 } else { 0.0 }])
            .collect();
        let (b, id) = song(dir.path(), &x, 2);
        let o = outline_of(&b, &id).unwrap();
        assert_eq!((o.frames(), o.lanes()), (n as u64, 2));
        let (_, hi) = o.range(0, 0.0, 16_384.0).unwrap();
        assert!((hi - 16_384.0 / n as f32).abs() < 1e-3, "{hi}");
        assert!(o.range(1, 0.0, n as f64).unwrap().0 < -0.49);
        let asks = vec![ask(&id, Some(1)), ask(&id, Some(0)), ask(&id, Some(9))];
        for (a, made) in answer(&b, asks) {
            let Made::Piece(lanes) = made else {
                panic!("{made:?}")
            };
            let k = a.piece.unwrap();
            assert_eq!(
                lanes[0].len(),
                [PIECE as usize, 1_000, 0][k.min(2) as usize]
            );
            if k == 1 {
                assert_eq!(lanes[0].sample(7), x[(PIECE as usize + 7) * 2]);
                assert_eq!(lanes[1].sample(999), -0.5);
            }
        }
    }

    #[test]
    fn a_kept_outline_is_used_and_a_damaged_one_made_again() {
        let dir = tempfile::tempdir().unwrap();
        let x: Vec<f32> = (0..70_000).map(|i| (i as f32 * 0.01).sin()).collect();
        let (b, id) = song(dir.path(), &x, 1);
        let first = outline_of(&b, &id).unwrap();
        let file = kept(&b);
        let whole = std::fs::read(&file).unwrap();
        assert_eq!(load(&file).as_ref(), Some(&first));
        for damage in 0..60usize {
            let mut bytes = whole.clone();
            match damage % 3 {
                0 => bytes.truncate(whole.len() * damage / 60),
                1 => bytes[damage * 17 % whole.len()] ^= 1 << (damage % 8),
                _ => bytes.extend_from_slice(&[7; 9]),
            }
            std::fs::write(&file, &bytes).unwrap();
            assert_eq!(load(&file), None, "damage {damage}");
        }
        assert_eq!(outline_of(&b, &id).unwrap(), first);
        assert_eq!(std::fs::read(&file).unwrap(), whole, "kept whole again");
        b.clear_cache().unwrap();
        assert_eq!(outline_of(&b, &id).unwrap(), first);
    }

    #[test]
    fn a_header_with_a_right_check_and_wrong_sizes_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.wave");
        for (frames, lanes, pairs) in [
            (u64::MAX, 1u8, 1usize),
            (256, 0, 0),
            (256, 3, 3),
            (0, 2, 5),
            (1 << 40, 2, 0),
        ] {
            let mut f = MAGIC.to_vec();
            f.extend_from_slice(&frames.to_le_bytes());
            f.push(lanes);
            f.extend(std::iter::repeat_n(0u8, pairs * 4));
            let check = blake3::hash(&f);
            f.extend_from_slice(check.as_bytes());
            std::fs::write(&path, f).unwrap();
            assert_eq!(load(&path), None);
        }
    }

    #[test]
    fn a_missing_file_says_so_and_is_drawn_once_it_is_back() {
        let dir = tempfile::tempdir().unwrap();
        let (b, id) = song(dir.path(), &[0.5; 5_000], 1);
        assert!(outline_of(&b, "nothing").is_err());
        let file = b.playable_path(&id).unwrap();
        let away = dir.path().join("away.wav");
        std::fs::rename(&file, &away).unwrap();
        assert!(outline_of(&b, &id).is_err());
        std::fs::rename(&away, &file).unwrap();
        assert_eq!(outline_of(&b, &id).unwrap().frames(), 5_000);
    }

    #[test]
    fn a_full_or_locked_cache_still_gives_a_waveform() {
        let dir = tempfile::tempdir().unwrap();
        let (b, id) = song(dir.path(), &[0.5; 5_000], 1);
        // Something else sits where the folder would be.
        let cache = b.root().join("Project/Cache");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join(WAVES_DIR), "in the way").unwrap();
        assert_eq!(outline_of(&b, &id).unwrap().frames(), 5_000);
    }

    #[test]
    fn what_is_no_longer_on_screen_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let (b, id) = song(dir.path(), &vec![0.5; 400_000], 1);
        // Far more than can be read before the next ask replaces them.
        b.want_waves(
            (0..AT_ONCE as u64)
                .map(|k| ask(&id, Some(k + 100)))
                .collect(),
        );
        b.want_waves(vec![ask(&id, None)]);
        assert!(b.waves().shared.lock().left.len() <= 1);
        while b.waves().busy() {
            b.waves().take();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Closing in the middle of reading a long file doesn't wait for its end,
    /// and leaves nothing behind.
    #[test]
    fn closing_a_song_stops_the_reading() {
        let dir = tempfile::tempdir().unwrap();
        let (b, id) = song(dir.path(), &vec![0.25; 6_000_000], 1);
        b.want_waves(vec![ask(&id, None)]);
        std::thread::sleep(Duration::from_millis(5));
        let root = b.root().to_path_buf();
        b.close().unwrap();
        let waves = root.join("Project/Cache/Waves");
        for f in std::fs::read_dir(waves).into_iter().flatten().flatten() {
            assert!(f.path().extension().is_some_and(|e| e == "wave"), "{f:?}");
        }
        std::fs::remove_dir_all(&root).unwrap();
        assert!(!root.exists());
    }
}
