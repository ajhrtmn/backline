# ADR-0009: Sound library, loop facts and fitting a loop to the song

Status: accepted (AJ, Dec 22, 2026); point 5 (our own light stretcher) is replaced by ADR-0012

## Context

M5 needs a library that searches 20,000 files in under 200 ms, knows each
loop's key and tempo, and previews loops in the song's key and tempo (plan
§2g). The plan names SQLite for the index and aubio for analysis.

## Decision

1. **SQLite through `rusqlite`, bundled** (MIT; SQLite is public domain),
   only inside `bl-library`. The index is a cache: a damaged or newer file is
   set aside and rebuilt. Folders and favourites are your data, so they live
   in a plain `library.json` beside it.
2. **`bl-loops`, a pure crate,** holds the musical rules: reading loop facts
   from chunks and file names, analysis, and the one rule for fitting a loop
   to a song. It does no file I/O of its own.
3. **Our own analysis in Rust instead of aubio.** aubio detects onsets, tempo
   and pitch, but not key, so we would need our own key detection anyway, and
   it would add a C library to four targets and rule out the web build. Tempo
   comes from an onset envelope checked against the loop's own length (a loop
   is a whole number of beats, which is a stronger hint than any general beat
   tracker has); key from a chroma profile.
4. **Symphonia for decoding** (MPL-2.0, pure Rust), only inside `bl-assets`:
   AIFF, CAF with Apple Lossless, FLAC, MP3, AAC and OGG. WAV keeps
   its own readers.
5. **Our own light stretcher for now** (`bl-dsp::stretch`: overlap-add with
   the best-matching join, then resampling for pitch), run ahead of time, not
   on the audio thread. A clip keeps only `speed` and `transpose`, so M6 can
   render the same clip with a better engine without changing any song.
6. **The core defines a port** (`bl_commands::SoundLibrary`); `bl-library`
   implements it and tests use a fake.

## Consequences

- One new C source (SQLite) builds on all four targets; nothing new is
  linked into the web build.
- A command log line that uses your own preset replays only where that
  preset exists. The song itself never depends on the library.
- Apple's loops are read in place and never copied except into a song you
  drop one into, never bundled and never uploaded. Apple's published terms
  (support pages 102034, Aug 2023, and 101908, Mar 2025) allow royalty-free
  use in your own music and forbid passing loops on by themselves. They say
  nothing about using them in other makers' apps; AJ should read the licence
  that came with his copy of Logic before M5 ships.

## Replacing a part

An index needs `SoundLibrary`'s searches and folder calls. A stretcher needs
one function: samples in, `speed` and `transpose`, exact output length out.
