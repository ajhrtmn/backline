# bl-meters

Smart meters for every strip and the master. Safe on the audio thread: no
allocation after `new`, no locks, no panics; damaged samples (NaN, infinite)
count as silence.

| File | Holds |
|---|---|
| `src/lib.rs` | `Meter` (all of them together) and its `Reading`; `Meter::strip` leaves true peak off until asked for |
| `src/level.rs` | Sample peak with a 1.5 s hold then a 20 dB/s fall, and RMS over 300 ms (sine-referenced) |
| `src/truepeak.rs` | True peak, ITU-R BS.1770-4 Annex 2: 4× oversampled, as a block convolution |
| `src/loudness.rs` | LUFS momentary (400 ms), short-term (3 s) and integrated (gated, EBU R128), and loudness range (EBU Tech 3342) |

Tests: `tests/reference.rs` runs the EBU Tech 3341 and 3342 cases, the
K-weighting curve, true-peak overshoot, hold and fall, hostile input and other
sample rates. `tests/perf.rs` (release, `--ignored`) holds the budget: 64
stereo strips and a master under 5% of one core.
