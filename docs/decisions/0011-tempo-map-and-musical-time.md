# ADR-0011: The tempo map, and clips placed in musical time

- Status: accepted (AJ, Dec 22, 2026)
- Date: 2026-12-21

## Context

A song has one tempo and one meter. Clips are placed in samples (ADR-0003), so
a tempo change leaves them at the same second and on a different bar. M6 needs
tempo and meter changes along the song, clips that stay on their bars, and
sections that carry everything.

If a tempo change rewrote every clip's sample position, it would be one edit
touching the whole song. Rounding would add up over repeated changes, and a
clip a collaborator adds during the change would land on the wrong bar.

## Decision

1. **The map is song data:** `tempo_map` (position in quarter notes, BPM, and
   whether it holds or ramps to the next) and `meter_map` (bar, meter). At
   most 10,000 entries each. A song with neither uses today's `tempo_bpm` and
   meter, and saves exactly as before.
2. **One pure type, `TempoMap` in `bl-model`,** turns beats into samples and
   back, and bars into beats. The grid, ruler, notes, clips, modulators,
   delays, arp, previews, click and engine all ask it. Nothing else multiplies
   by a tempo.
3. **Ramps are small steps of constant tempo** (sixteen to a quarter note),
   worked out with plain arithmetic and no maths-library calls, so every
   computer gets the same sample. Tracktion is given those same steps, not a
   curve of its own, so its beats and ours can't drift apart. The first test
   of the piece checks that against the engine and measures a long ramp.
4. **A clip that follows stores its place in quarter notes** (`at`, `beats`, and
   its offset in beats), as 64-bit floats. Samples are worked out when the
   snapshot is made and rounded once, so changing the tempo and back gives
   the same samples. The snapshot's `Clip` still carries samples, so drawing,
   crossfades and the engine keep reading what they read today.
5. **A clip that keeps its own time stores samples,** as now. That is one
   switch per clip.
6. **Old songs aren't rewritten when opened.** A clip without `at` is read
   through the song's single tempo. The first tempo edit writes `at` for the
   clips that follow, in the same undo step.
7. **MIDI notes don't change:** they are in ticks from their clip's start
   already.

## Consequences

- A tempo change is one small edit, and two people's edits merge correctly.
- Every place that uses `tempo_bpm` or tempo 0 of the edit has to move to the
  map: the binder (`bpmOf`, `quartersPerBarOf`), modulators, MIDI FX, the
  delay, freeze fingerprints, the browser's previews and the grid. The piece
  removes `ticks_per_sample(bpm, rate)` so the compiler finds them.
- Freezes made before a tempo change go out of date, as they should.
- Sliding by samples (nudge, Slip mode) on a following clip stores a
  fraction of a beat. That is exact enough: a 64-bit float still separates
  samples after 10,000 bars.
- Audio that follows needs stretching along a map, not by one number: see
  ADR-0012.

## Alternatives

- **Samples, rewritten on each change:** described above; rejected.
- **Whole ticks (960 a quarter) for clips:** a tick is 25 samples at 120 BPM
  and 48 kHz, too coarse for sample editing.
- **Tracktion's own tempo curves:** the web page has no Tracktion, and its
  ramps are cut into steps its own way.
