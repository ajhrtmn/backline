# ADR-0003: One sample rate per project, with cached conversions

- Status: accepted
- Date: 2026-12-19
- Deciders: AJ Hartman

## Context

AJ asked whether tracks could each run at their own sample rate. The mix bus, sends, sidechains and every plugin run at one rate. Per-track rates would mean resampling every mismatched track in real time:

- CPU cost on every block, which hurts the Intel Mac mini target.
- Added latency and filter phase shift, which smear anything summed or nulled against other tracks (parallel paths, multi-mic drums, bounce-in-place nulls).
- Plugin delay compensation must account for resampler latency per path.
- Plugins all expect a single host rate.

## Decision

- Each project has **one processing rate**, chosen at creation and changeable later with a background conversion pass.
- **Files keep their native rate** on disk, in the manifest and in exports. Backline never alters an original.
- When a file's rate differs from the project's, Backline writes a **high-quality converted copy in the background** into `Project/Cache/` (keyed by content hash and target rate) and plays that. Until the copy is ready, the clip shows a "converting" badge and plays silent rather than glitching.
- Recording always uses the project rate. Export can render at any rate, converting once at the end.

## Consequences

- Playback stays sample-accurate, with no live resampling on the audio thread.
- Importing a mismatched file takes a moment before it plays. Conversion runs on worker threads and is cached, so it happens once per file and rate.
- The cache can be deleted at any time; it is rebuilt on demand and never synced (each collaborator converts locally).
- This is built in M1 with import. The resampler choice (r8brain, MIT, or libsamplerate, BSD-2) is decided then.

## Follow-on: capture rate (planned, M2)

AJ asked for a "dynamic" rate: record at a high rate, work at a lower one,
convert either way later. This decision already allows it:

- **Capture rate** (project setting, off by default): recordings are kept at
  the capture rate (e.g. 96 kHz) while the project processes at its own rate
  (e.g. 48 kHz). The engine plays cached conversions, as for any imported
  file. Switching the project to 96 kHz for a final bounce then uses the
  originals with no conversion at all.
- The interface runs at one rate at a time. Either the device runs at the
  capture rate and Backline converts the input to the project rate live for
  monitoring and playback, or the device runs at the project rate and capture
  rate is just the project rate. Live conversion of a few inputs costs far
  less than running every plugin at double rate.
- **Bit depth** needs no option: recordings are 32-bit float by default (no
  clipping, negligible cost). Bounces choose their own depth, with dither,
  in the Mix Export wizard.
