# bl-record

Our recorder (ADR-0013), without any audio engine in it. It's handed the
input a block at a time, with where the song was, and gives back files and
which part of each goes where.

- `tape.rs`: `Tape`. `rt_block` is the audio thread's half (two rings, no
  locks, nothing allocated); a thread of its own writes the files.
- `passes.rs`: pure. Turns "the song started here, went round there, was
  punched in here" into passes of pieces. The rule for what lines up lives
  only here.
- `wav.rs`: a WAV that is right at any moment it's cut off, and turns into
  RF64 past 4 GiB.
- `journal.rs`: what a crash leaves behind, and `Left`, which puts it right.
- `listener.rs`: finds what's too loud while it's written, or in a file a crash left.
- `watch.rs`: pure. What to say while somebody records (nothing coming in, the disk nearly full,
  too loud, a gap), and whether the computer slept.
- `device.rs`: pure. Which device to use when the chosen one goes, comes back, is taken or
  is set to another rate (`Keeper`).
- `held.rs`: which recordings somebody has in hand (being made, put right or taken into the song). Those are no leftovers, and nobody else may delete them.

Punches and stops are kept in *frames heard*, not song positions, so a key
means the sound of that moment, wherever the song was. `latency` is how much
later a sound is in the file than in the song.

Tests: `src/tape/tests.rs` (a disk that fills, a slow disk, random punches),
`src/passes.rs` (random songs against a slow, obvious version).
