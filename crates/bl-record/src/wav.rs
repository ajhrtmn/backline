//! A WAV file that can be opened at any moment while it's being written:
//! 24-bit, with its `bext` chunk already there, and its sizes brought up to
//! date as it grows. Past 4 GiB it turns into RF64 where it stands (EBU Tech
//! 3306: room for `ds64` is kept from the start as a `JUNK` chunk).
//!
//! When a write fails (the disk is full), the file is cut back to its last
//! whole frame, and what came before stays good.

use bl_assets::bwf::{bext_body, ds64, BextInfo};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Where the samples start.
pub const DATA_AT: u64 = 690;
const BEXT_AT: u64 = 48;
const DATA_SIZE_AT: u64 = 686;
const BYTES: u64 = 3;

/// What a WAV is written to. A file, or in tests a disk that fills up.
pub trait Store: Write + Seek + Send {
    fn cut(&mut self, len: u64) -> io::Result<()>;
    fn settle(&mut self) -> io::Result<()>;
}

impl Store for File {
    fn cut(&mut self, len: u64) -> io::Result<()> {
        self.set_len(len)
    }
    fn settle(&mut self) -> io::Result<()> {
        self.sync_all()
    }
}

pub struct GrowingWav<S: Store> {
    store: S,
    frame_bytes: u64,
    /// Bytes of whole frames written.
    data: u64,
}

/// The first 48 bytes: sizes for `data` bytes of samples.
fn top(data: u64, frame_bytes: u64) -> [u8; 48] {
    let mut b = [0u8; 48];
    let riff = DATA_AT - 8 + data + (data & 1);
    b[8..12].copy_from_slice(b"WAVE");
    if riff < u32::MAX as u64 {
        b[0..4].copy_from_slice(b"RIFF");
        b[4..8].copy_from_slice(&(riff as u32).to_le_bytes());
        b[12..16].copy_from_slice(b"JUNK");
        b[16..20].copy_from_slice(&28u32.to_le_bytes());
    } else {
        b[0..4].copy_from_slice(b"RF64");
        b[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        b[12..48].copy_from_slice(&ds64(riff, data, data / frame_bytes));
    }
    b
}

impl<S: Store> GrowingWav<S> {
    pub fn start(mut store: S, rate: u32, channels: u16, info: &BextInfo) -> io::Result<Self> {
        let frame_bytes = channels.max(1) as u64 * BYTES;
        let mut h = top(0, frame_bytes).to_vec();
        let body = bext_body(info);
        h.extend_from_slice(b"bext");
        h.extend_from_slice(&(body.len() as u32).to_le_bytes());
        h.extend_from_slice(&body);
        h.extend_from_slice(b"fmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&1u16.to_le_bytes());
        h.extend_from_slice(&channels.max(1).to_le_bytes());
        h.extend_from_slice(&rate.to_le_bytes());
        h.extend_from_slice(&(rate.saturating_mul(frame_bytes as u32)).to_le_bytes());
        h.extend_from_slice(&(frame_bytes as u16).to_le_bytes());
        h.extend_from_slice(&24u16.to_le_bytes());
        h.extend_from_slice(b"data");
        h.extend_from_slice(&0u32.to_le_bytes());
        debug_assert_eq!(h.len() as u64, DATA_AT);
        store.seek(SeekFrom::Start(0))?;
        store.write_all(&h)?;
        Ok(GrowingWav {
            store,
            frame_bytes,
            data: 0,
        })
    }

    pub fn frames(&self) -> u64 {
        self.data / self.frame_bytes
    }

    /// Add whole frames of 24-bit samples. On an error the file ends with
    /// the last frame that fitted, and says so in its sizes.
    pub fn add(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut done = 0;
        let failed = loop {
            if done == bytes.len() {
                break None;
            }
            match self.store.write(&bytes[done..]) {
                Ok(0) => break Some(io::Error::from(io::ErrorKind::WriteZero)),
                Ok(n) => done += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => break Some(e),
            }
        };
        self.data += done as u64 - done as u64 % self.frame_bytes;
        match failed {
            None => Ok(()),
            Some(e) => {
                let _ = self.store.cut(DATA_AT + self.data);
                let _ = self.sizes();
                Err(e)
            }
        }
    }

    /// Bring the sizes in the header up to date.
    pub fn sizes(&mut self) -> io::Result<()> {
        self.store.seek(SeekFrom::Start(0))?;
        let head = top(self.data, self.frame_bytes);
        self.store.write_all(&head)?;
        let size = if &head[..4] == b"RF64" {
            u32::MAX
        } else {
            self.data as u32
        };
        self.store.seek(SeekFrom::Start(DATA_SIZE_AT))?;
        self.store.write_all(&size.to_le_bytes())?;
        self.store.seek(SeekFrom::Start(DATA_AT + self.data))?;
        Ok(())
    }

    /// Keep only the first `frames`.
    pub fn shorten(&mut self, frames: u64) -> io::Result<()> {
        let data = frames.saturating_mul(self.frame_bytes);
        if data < self.data {
            self.data = data;
            self.store.cut(DATA_AT + data)?;
            self.store.seek(SeekFrom::Start(DATA_AT + data))?;
        }
        Ok(())
    }

    /// The last sizes and the stamp; everything is on the disk after this.
    pub fn finish(mut self, info: &BextInfo) -> io::Result<()> {
        self.sizes()?;
        if self.data & 1 == 1 {
            // A chunk has an even length. If there's no room for that one
            // byte, readers manage without it.
            let _ = self.store.write_all(&[0]);
        }
        self.store.seek(SeekFrom::Start(BEXT_AT + 8))?;
        self.store.write_all(&bext_body(info))?;
        self.store.settle()
    }
}

/// Put right the sizes of a file whose program was killed while it wrote:
/// its samples are all there, but its header may be a second behind. Gives
/// how many frames it has; an error if it isn't one of ours.
pub fn mend(path: &Path, rate: u32, channels: u16) -> io::Result<u64> {
    let foreign = |why| Err(io::Error::new(io::ErrorKind::InvalidData, why));
    let mut f = OpenOptions::new().read(true).write(true).open(path)?;
    let len = f.metadata()?.len();
    if len < DATA_AT {
        return foreign("it has no samples");
    }
    let mut h = vec![0u8; DATA_AT as usize];
    f.read_exact(&mut h)?;
    let frame_bytes = channels.max(1) as u64 * BYTES;
    let ours = matches!(&h[0..4], b"RIFF" | b"RF64")
        && &h[8..12] == b"WAVE"
        && &h[48..52] == b"bext"
        && &h[658..662] == b"fmt "
        && h[668..670] == channels.max(1).to_le_bytes()
        && h[670..674] == rate.to_le_bytes()
        && &h[682..686] == b"data";
    if !ours {
        return foreign("it isn't a recording of Backline's");
    }
    let data = (len - DATA_AT) / frame_bytes * frame_bytes;
    let mut wav = GrowingWav {
        store: f,
        frame_bytes,
        data,
    };
    wav.sizes()?;
    wav.store.cut(DATA_AT + data + (data & 1))?;
    wav.store.settle()?;
    Ok(data / frame_bytes)
}

/// Samples as 24-bit bytes, added to `out`. What isn't a number is silence,
/// and what's too loud for the file is as loud as it goes.
pub fn put_24(samples: &[f32], out: &mut Vec<u8>) {
    for &s in samples {
        out.extend_from_slice(&to_24(s).to_le_bytes()[..3]);
    }
}

pub(crate) fn to_24(s: f32) -> i32 {
    let s = if s.is_finite() { s } else { 0.0 };
    (f64::from(s) * 8_388_608.0)
        .round()
        .clamp(-8_388_608.0, 8_388_607.0) as i32
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    /// A disk with so many bytes left.
    pub(crate) struct Filling {
        pub file: File,
        pub room: Arc<AtomicU64>,
    }

    impl Write for Filling {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            let (at, len) = (self.file.stream_position()?, self.file.metadata()?.len());
            let over = len.saturating_sub(at);
            let room = self.room.load(Ordering::SeqCst).saturating_add(over);
            if room == 0 && !b.is_empty() {
                return Err(io::ErrorKind::StorageFull.into());
            }
            let n = self.file.write(&b[..b.len().min(room as usize)])?;
            let grew = (n as u64).saturating_sub(over);
            self.room.fetch_sub(grew, Ordering::SeqCst);
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Seek for Filling {
        fn seek(&mut self, s: SeekFrom) -> io::Result<u64> {
            self.file.seek(s)
        }
    }
    impl Store for Filling {
        fn cut(&mut self, len: u64) -> io::Result<()> {
            self.file.set_len(len)
        }
        fn settle(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn ramp(n: usize) -> Vec<f32> {
        (0..n).map(|i| (i as f32 - 100.0) / 8_388_608.0).collect()
    }

    fn read(p: &Path) -> Vec<i32> {
        let r = hound::WavReader::open(p).unwrap();
        r.into_samples::<i32>().map(|s| s.unwrap()).collect()
    }

    #[test]
    fn it_reads_back_at_any_moment_and_when_done() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.wav");
        let mut w =
            GrowingWav::start(File::create(&p).unwrap(), 48_000, 1, &BextInfo::default()).unwrap();
        assert_eq!(read(&p).len(), 0);
        let mut b = Vec::new();
        put_24(&ramp(501), &mut b);
        w.add(&b).unwrap();
        w.sizes().unwrap();
        assert_eq!(read(&p).len(), 501);
        w.add(&b[..300]).unwrap();
        let info = BextInfo {
            description: "Gtr take 01".into(),
            time_reference: 96_000,
            ..Default::default()
        };
        w.finish(&info).unwrap();
        let got = read(&p);
        assert_eq!(got.len(), 601);
        assert!(got[..501]
            .iter()
            .enumerate()
            .all(|(i, &v)| v == i as i32 - 100));
        assert_eq!(bl_assets::bwf::read_bext(&p).unwrap().unwrap(), info);
        assert_eq!(std::fs::metadata(&p).unwrap().len() % 2, 0);
    }

    #[test]
    fn it_turns_into_rf64_past_four_gib() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("long.wav");
        let mut w =
            GrowingWav::start(File::create(&p).unwrap(), 48_000, 2, &BextInfo::default()).unwrap();
        // As if five and a half hours had been written (sparse: no disk used).
        let data = (5u64 << 30) / 6 * 6;
        w.store.set_len(DATA_AT + data).unwrap();
        w.data = data;
        w.store.seek(SeekFrom::End(0)).unwrap();
        let mut b = Vec::new();
        put_24(&[0.5, -0.5], &mut b);
        w.add(&b).unwrap();
        w.finish(&BextInfo::default()).unwrap();
        let mut head = [0u8; 48];
        File::open(&p).unwrap().read_exact(&mut head).unwrap();
        assert_eq!((&head[..4], &head[12..16]), (&b"RF64"[..], &b"ds64"[..]));
        assert_eq!(head[28..36], (data + 6).to_le_bytes());
        // Killed instead of finished, it mends the same way.
        assert_eq!(mend(&p, 48_000, 2).unwrap(), data / 6 + 1);
        bl_assets::bwf::stamp_time_reference(&p, 7).unwrap();
        assert_eq!(bl_assets::bwf::read_time_reference(&p).unwrap(), Some(7));
    }

    #[test]
    fn a_full_disk_keeps_every_whole_frame_that_fitted() {
        let d = tempfile::tempdir().unwrap();
        for room in 0..40u64 {
            let p = d.path().join(format!("{room}.wav"));
            let store = Filling {
                file: File::create(&p).unwrap(),
                room: Arc::new(AtomicU64::new(DATA_AT + 600 + room)),
            };
            let mut w = GrowingWav::start(store, 44_100, 2, &BextInfo::default()).unwrap();
            let mut b = Vec::new();
            put_24(&ramp(200), &mut b);
            w.add(&b).unwrap();
            let e = w.add(&b).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::StorageFull);
            assert_eq!(w.frames(), 100 + room / 6);
            assert_eq!(read(&p).len() as u64, 2 * (100 + room / 6));
            w.finish(&BextInfo::default()).unwrap();
            assert_eq!(read(&p).len() as u64, 2 * (100 + room / 6));
        }
    }

    #[test]
    fn a_killed_file_is_mended_and_a_foreign_one_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.wav");
        let mut w =
            GrowingWav::start(File::create(&p).unwrap(), 48_000, 1, &BextInfo::default()).unwrap();
        let mut b = Vec::new();
        put_24(&ramp(400), &mut b);
        w.add(&b[..1_199]).unwrap(); // the last sample is half written
        drop(w);
        assert_eq!(mend(&p, 48_000, 1).unwrap(), 399);
        assert_eq!(read(&p).len(), 399);
        assert!(mend(&p, 44_100, 1).is_err(), "another rate isn't this one");
        for junk in [&b""[..], b"RIFF", &[7u8; 4_000]] {
            std::fs::write(&p, junk).unwrap();
            assert!(mend(&p, 48_000, 1).is_err());
            assert_eq!(std::fs::read(&p).unwrap(), junk);
        }
    }

    #[test]
    fn samples_a_file_cant_hold_are_made_ones_it_can() {
        let mut b = Vec::new();
        put_24(&[f32::NAN, f32::INFINITY, 3.0, -3.0, 0.0], &mut b);
        let v: Vec<i32> = b
            .chunks(3)
            .map(|c| i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8)
            .collect();
        assert_eq!(v, [0, 0, 8_388_607, -8_388_608, 0]);
    }
}
