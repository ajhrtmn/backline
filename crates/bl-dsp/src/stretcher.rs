//! The port for changing a sound's length and pitch ahead of time
//! (ADR-0012). `bl-stretch` implements it with Rubber Band; [`Light`] here
//! is our own: the web page's, the tests', and what plays while the good
//! copy is being made. A replacement has to give exactly the frames the map
//! says, all finite, and stop soon after it's told to.
//!
//! Sound goes in and out a piece at a time, so an hour-long recording
//! doesn't have to fit in memory. Not for the audio thread.

use crate::stretch::stretch_along;
use crate::time_map::TimeMap;

/// What to make.
#[derive(Debug, Clone, Copy)]
pub struct Job<'a> {
    pub rate: u32,
    pub channels: usize,
    pub map: &'a TimeMap,
    pub semitones: i32,
}

/// Why there's no result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failed {
    /// Nobody wants it any more.
    Stopped,
    /// In words, for the log and the screen.
    Because(String),
}

/// Fills each channel from this frame of the recording on; past its end
/// there is silence.
pub type Read<'a> = dyn FnMut(u64, &mut [Vec<f32>]) -> Result<(), Failed> + 'a;
/// Takes the next frames of the result, equally many for each channel.
pub type Write<'a> = dyn FnMut(&[&[f32]]) -> Result<(), Failed> + 'a;

pub trait Stretcher: Send + Sync {
    /// Its name and version. Copies it made are kept under this, so another
    /// stretcher never plays them by mistake.
    fn name(&self) -> &'static str;

    /// Make `job`, start to end. `go` is asked often; once it says no this
    /// gives up with [`Failed::Stopped`].
    fn stretch(
        &self,
        job: &Job,
        read: &mut Read,
        write: &mut Write,
        go: &dyn Fn() -> bool,
    ) -> Result<(), Failed>;
}

/// Our own light stretcher (`stretch.rs`): quick, fine for loops, rough on
/// voices.
#[derive(Debug, Clone, Copy, Default)]
pub struct Light;

/// It works through a long sound in pieces of this many seconds...
const PIECE_SECONDS: u64 = 10;
/// ...each begun this much of the recording early, and joined to the last
/// over [`JOIN_MS`].
const MARGIN_MS: u64 = 120;
const JOIN_MS: u64 = 10;

impl Light {
    /// Only frames `from..to` of the result, as [`Stretcher::stretch`]
    /// would make them give or take the joins between pieces.
    pub fn piece(
        &self,
        job: &Job,
        (from, to): (u64, u64),
        read: &mut Read,
        go: &dyn Fn() -> bool,
    ) -> Result<Vec<Vec<f32>>, Failed> {
        let margin = u64::from(job.rate) * MARGIN_MS / 1000;
        let Some(part) = job.map.part(from, to, margin) else {
            return Ok(vec![Vec::new(); job.channels]);
        };
        let mut x = vec![vec![0.0; part.map.frames_in() as usize]; job.channels];
        read(part.source, &mut x)?;
        let mut y =
            stretch_along(&x, job.rate, &part.map, job.semitones, go).ok_or(Failed::Stopped)?;
        let (a, b) = ((from - part.out) as usize, (to - part.out) as usize);
        for c in &mut y {
            c.truncate(b);
            c.drain(..a.min(c.len()));
        }
        Ok(y)
    }
}

impl Stretcher for Light {
    fn name(&self) -> &'static str {
        "light1"
    }

    fn stretch(
        &self,
        job: &Job,
        read: &mut Read,
        write: &mut Write,
        go: &dyn Fn() -> bool,
    ) -> Result<(), Failed> {
        let end = job.map.frames_out();
        let step = u64::from(job.rate).max(1) * PIECE_SECONDS;
        let join = (u64::from(job.rate) * JOIN_MS / 1000).max(1);
        // The end of each piece is kept back and faded into the next.
        let mut kept: Vec<Vec<f32>> = Vec::new();
        let mut at = 0;
        while at < end {
            if !go() {
                return Err(Failed::Stopped);
            }
            // The last piece takes what little would be left over.
            let to = if end - at < step + step / 4 {
                end
            } else {
                at + step
            };
            let last = to == end;
            let more = if last { to } else { to + join };
            let mut y = self.piece(job, (at, more), read, go)?;
            for (c, k) in y.iter_mut().zip(&kept) {
                let n = k.len() as f32;
                for (i, (v, was)) in c.iter_mut().zip(k).enumerate() {
                    let g = (i as f32 + 0.5) / n;
                    *v = *v * g + was * (1.0 - g);
                }
            }
            kept = if last {
                Vec::new()
            } else {
                y.iter_mut()
                    .map(|c| c.split_off((to - at) as usize))
                    .collect()
            };
            let out: Vec<&[f32]> = y.iter().map(Vec::as_slice).collect();
            write(&out)?;
            at = to;
        }
        Ok(())
    }
}

/// A whole sound at once through any stretcher, for short sounds and tests.
/// Samples that aren't finite count as silence.
pub fn stretch_all(
    with: &dyn Stretcher,
    channels: &[Vec<f32>],
    rate: u32,
    map: &TimeMap,
    semitones: i32,
) -> Result<Vec<Vec<f32>>, Failed> {
    let job = Job {
        rate,
        channels: channels.len(),
        map,
        semitones,
    };
    let mut out = vec![Vec::with_capacity(map.frames_out() as usize); channels.len()];
    with.stretch(
        &job,
        &mut |at, into| {
            fill_from(channels, at, into);
            Ok(())
        },
        &mut |y| {
            for (o, y) in out.iter_mut().zip(y) {
                o.extend_from_slice(y);
            }
            Ok(())
        },
        &|| true,
    )?;
    Ok(out)
}

/// [`Read`] from a sound in memory.
pub fn fill_from(channels: &[Vec<f32>], at: u64, into: &mut [Vec<f32>]) {
    for (c, y) in channels.iter().zip(into) {
        let from = usize::try_from(at).unwrap_or(usize::MAX).min(c.len());
        let mut x = c[from..].iter();
        for v in y.iter_mut() {
            *v = x.next().copied().filter(|v| v.is_finite()).unwrap_or(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    #[test]
    fn a_long_sound_made_in_pieces_has_no_seam_and_keeps_its_length() {
        // 33 seconds of a tone: three pieces.
        let n = 33 * RATE as usize;
        let x: Vec<f32> = (0..n)
            .map(|i| 0.5 * (std::f64::consts::TAU * 220.0 * i as f64 / 48_000.0).sin() as f32)
            .collect();
        let map = TimeMap::even(n as u64, (n as f64 / 1.1) as u64).unwrap();
        let y = &stretch_all(&Light, &[x], RATE, &map, 0).unwrap()[0];
        assert_eq!(y.len() as u64, map.frames_out());
        // 220 Hz at half level never steps by more than about 0.0144.
        let step = y
            .windows(2)
            .skip(100)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0f32, f32::max);
        assert!(step < 0.05, "a step of {step}");
    }

    #[test]
    fn it_stops_when_nobody_wants_it() {
        let x = vec![vec![0.1; 48_000]];
        let map = TimeMap::even(48_000, 60_000).unwrap();
        let job = Job {
            rate: RATE,
            channels: 1,
            map: &map,
            semitones: 0,
        };
        let r = Light.stretch(
            &job,
            &mut |at, into| {
                fill_from(&x, at, into);
                Ok(())
            },
            &mut |_| Ok(()),
            &|| false,
        );
        assert_eq!(r, Err(Failed::Stopped));
    }
}
