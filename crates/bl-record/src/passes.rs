//! Which part of a recording is which take: arithmetic only.
//!
//! A recording is one file from start to stop, whatever the playhead did
//! meanwhile. The audio thread leaves a [`Mark`] wherever the song's position
//! didn't simply go on: it started, went round a cycle, jumped or stopped.
//! From those, the latency and what was punched in, [`passes`] works out
//! where each part of the file belongs in the song.
//!
//! Positions are song samples at the recording's own rate; frames count from
//! the start of the file.

use serde::{Deserialize, Serialize};

/// What the playhead did at a mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Did {
    /// It started, or jumped somewhere else.
    Go,
    /// It went round the cycle, back to its start.
    Wrap,
    /// It stands still.
    Stop,
}

/// From `frame` on, the song plays from `pos` (or stands there).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub frame: i64,
    pub pos: i64,
    pub did: Did,
}

/// The stretch of the song that may be recorded: from where Record was
/// pressed (a count-in is before it), or the punch range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub from: i64,
    pub to: i64,
}

impl Window {
    pub const ALL: Window = Window {
        from: 0,
        to: i64::MAX,
    };
}

/// A stretch of the file that was punched in, by hand or by pressing Record.
/// `to` is `None` while it's open: it goes on to the end of the recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Punch {
    pub from: i64,
    pub to: Option<i64>,
    pub window: Window,
}

/// A part of the file and where it goes in the song.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub pos: i64,
    /// Its first frame in the file.
    pub offset: i64,
    pub length: i64,
    /// How many frames before it in the file were played straight into it:
    /// back to where the song started, went round or jumped.
    pub since: i64,
}

/// Once through: what becomes one take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pass {
    /// 1 is the first with anything in it.
    pub number: u32,
    /// In the order they were played.
    pub pieces: Vec<Piece>,
    /// Stop came in the middle of it.
    pub cut: bool,
}

/// The passes of a recording of `end` frames.
///
/// `latency` is how much later a sound is in the file than in the song: what
/// was played along to the song's frame `n` is at `n + latency`.
pub fn passes(marks: &[Mark], latency: i64, end: i64, punches: &[Punch]) -> Vec<Pass> {
    let mut out: Vec<Pass> = Vec::new();
    let mut fresh = true;
    for (i, m) in marks.iter().enumerate() {
        fresh |= m.did != Did::Stop;
        if m.did == Did::Stop {
            continue;
        }
        // This run of the file, and the song's position minus its frame.
        let from = m.frame.saturating_add(latency);
        let shift = m.pos.saturating_sub(from);
        let next = marks
            .get(i + 1)
            .map_or(i64::MAX, |n| n.frame.saturating_add(latency));
        for p in punches {
            let opens = p.window.from.max(0).saturating_sub(shift);
            let closes = p.window.to.saturating_sub(shift);
            let a = from.max(0).max(opens).max(p.from);
            let b = next.min(end).min(closes).min(p.to.unwrap_or(i64::MAX));
            let pos = a.saturating_add(shift);
            if b <= a || pos < 0 {
                continue;
            }
            let piece = Piece {
                pos,
                offset: a,
                length: b - a,
                since: a - from.max(0),
            };
            // Ended by Stop, not by a punch, the cycle or the punch range.
            let stopped = marks.get(i + 1).is_some_and(|n| n.did == Did::Stop);
            let cut =
                p.to.is_none_or(|t| t > b) && closes > b && (b == end || (b == next && stopped));
            if std::mem::take(&mut fresh) {
                out.push(Pass {
                    number: out.len() as u32 + 1,
                    pieces: Vec::new(),
                    cut: false,
                });
            }
            if let Some(pass) = out.last_mut() {
                pass.pieces.push(piece);
                pass.cut |= cut;
            }
        }
    }
    out
}

/// The pass that goes on the playlist: the newest that wasn't cut short by
/// Stop, or if there's no such pass, the newest.
pub fn to_play(passes: &[Pass]) -> Option<usize> {
    let whole = passes.iter().rposition(|p| !p.cut);
    whole.or_else(|| passes.len().checked_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn go(frame: i64, pos: i64) -> Mark {
        Mark {
            frame,
            pos,
            did: Did::Go,
        }
    }
    fn wrap(frame: i64, pos: i64) -> Mark {
        Mark {
            did: Did::Wrap,
            ..go(frame, pos)
        }
    }
    /// Record pressed at a stop.
    fn pressed(from: i64, to: i64) -> Punch {
        Punch {
            from: 0,
            to: None,
            window: Window { from, to },
        }
    }

    #[test]
    fn a_plain_take_starts_where_record_was_pressed_not_at_the_count_in() {
        // Counted in from 200 before; 30 frames of latency.
        let got = passes(&[go(0, 800)], 30, 5_000, &[pressed(1_000, i64::MAX)]);
        assert_eq!(got.len(), 1);
        let piece = Piece {
            pos: 1_000,
            offset: 230,
            length: 4_770,
            since: 200,
        };
        assert_eq!(got[0].pieces, [piece]);
        assert!(got[0].cut);
    }

    #[test]
    fn each_time_round_is_a_pass_and_the_last_whole_one_plays() {
        let marks = [go(0, 500), wrap(1_000, 500), wrap(2_000, 500)];
        let got = passes(&marks, 10, 2_300, &[pressed(500, 1_500)]);
        let at: Vec<_> = got.iter().map(|p| p.pieces[0]).collect();
        let piece = |offset, length| Piece {
            pos: 500,
            offset,
            length,
            since: 0,
        };
        assert_eq!(
            at,
            [piece(10, 1_000), piece(1_010, 1_000), piece(2_010, 290)]
        );
        let cut: Vec<_> = got.iter().map(|p| p.cut).collect();
        assert_eq!(cut, [false, false, true]);
        assert_eq!(to_play(&got), Some(1));
        assert_eq!(to_play(&got[2..]), Some(0));
        assert_eq!(to_play(&[]), None);
    }

    #[test]
    fn a_punch_on_the_fly_keeps_only_its_part() {
        let punch = Punch {
            from: 400,
            to: Some(700),
            window: Window::ALL,
        };
        let got = passes(&[go(0, 0)], 20, 9_000, &[punch]);
        let piece = Piece {
            pos: 380,
            offset: 400,
            length: 300,
            since: 380,
        };
        assert_eq!((got.len(), got[0].cut), (1, false));
        assert_eq!(got[0].pieces, [piece]);
    }

    /// The same thing, one sample at a time: the plain, slow way.
    fn slowly(marks: &[Mark], latency: i64, end: i64, punches: &[Punch]) -> Vec<Vec<(i64, i64)>> {
        let mut out: Vec<Vec<(i64, i64)>> = Vec::new();
        let mut last = None;
        for f in 0..end {
            let at = f - latency;
            let Some(i) = marks.iter().rposition(|m| m.frame <= at) else {
                continue;
            };
            let m = marks[i];
            let pos = m.pos + at - m.frame;
            let inside = punches.iter().any(|p| {
                let w = p.window;
                f >= p.from && p.to.is_none_or(|t| f < t) && pos >= w.from && pos < w.to
            });
            if m.did == Did::Stop || !inside || pos < 0 {
                continue;
            }
            if last != Some(i) {
                out.push(Vec::new());
                last = Some(i);
            }
            if let Some(o) = out.last_mut() {
                o.push((f, pos));
            }
        }
        out
    }

    proptest! {
        #[test]
        fn every_sample_goes_where_it_was_played(
            steps in proptest::collection::vec((0i64..60, 0i64..100, 0u8..4), 1..8),
            latency in -20i64..40,
            end in 0i64..300,
            keys in proptest::collection::vec(0i64..80, 0..7),
            from in 0i64..60, long in 1i64..90, all in any::<bool>(),
        ) {
            let mut frame = 0;
            let mut marks = Vec::new();
            for (n, pos, did) in steps {
                let did = [Did::Go, Did::Wrap, Did::Wrap, Did::Stop][did as usize];
                marks.push(Mark { frame, pos, did });
                frame += n + 1;
            }
            // Punched in and out with keys pressed at any time.
            let window = if all { Window::ALL } else { Window { from, to: from + long } };
            let mut at = 0;
            let mut punches: Vec<Punch> = Vec::new();
            for (i, k) in keys.iter().enumerate() {
                at += k;
                match punches.last_mut() {
                    Some(p) if i % 2 == 1 => p.to = Some(at),
                    _ => punches.push(Punch { from: at, to: None, window }),
                }
            }
            let got = passes(&marks, latency, end, &punches);
            let want = slowly(&marks, latency, end, &punches);
            let laid: Vec<Vec<(i64, i64)>> = got
                .iter()
                .map(|p| p.pieces.iter()
                    .flat_map(|q| (0..q.length).map(|i| (q.offset + i, q.pos + i)))
                    .collect())
                .collect();
            prop_assert_eq!(laid, want);
            prop_assert!(got.iter().enumerate().all(|(i, p)| p.number as usize == i + 1));
        }
    }

    #[test]
    fn nonsense_from_a_damaged_journal_gives_no_nonsense_back() {
        let far = [i64::MIN, -1, 0, 1, i64::MAX];
        for frame in far {
            for pos in far {
                for latency in far {
                    for end in far {
                        let punch = Punch {
                            to: Some(pos),
                            ..pressed(pos, frame)
                        };
                        for p in [punch, pressed(pos, frame), pressed(frame, pos)] {
                            for q in passes(&[go(frame, pos), wrap(pos, frame)], latency, end, &[p])
                            {
                                assert!(q.pieces.iter().all(|x| x.length > 0 && x.pos >= 0));
                            }
                        }
                    }
                }
            }
        }
    }
}
