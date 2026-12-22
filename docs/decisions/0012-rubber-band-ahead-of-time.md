# ADR-0012: Rubber Band, run ahead of time, for clips that follow the tempo

- Status: accepted (AJ, Dec 22, 2026); replaces point 5 of ADR-0009
- Date: 2026-12-21

## Context

The plan names Tracktion's auto-tempo with the Rubber Band stretcher
(§2m). M5 made stretched clips another way: `bl_project::media::conform`
writes a stretched copy to the cache, and the engine plays a plain file. It
uses our own light stretcher (`bl-dsp::stretch`), which was meant to be
replaced.

**Licence.** Rubber Band is GPL "version 2 or (at your option) any later
version" (breakfastquay.com/rubberband/license.html and its README, read Dec
21, 2026; current release 4.0.0). That fits our GPL-3.0-or-later sources and
the AGPLv3 app. Its README also says it can't go through Apple's App Stores
without a commercial licence. That matters for a later tablet app, where our
own GPL and JUCE's AGPL raise the same question.

**What it can do.** Its offline mode takes a key-frame map (which input frame
lands on which output frame), which is what a clip crossing a tempo ramp
needs. Its header says the map works only offline.

**Speed today.** The light stretcher takes 0.2 to 0.5 s for a minute of stereo
(AJ's PC, WSL, one thread). Four minutes on 48 tracks is over a minute of
work, so even now a tempo change can't be heard everywhere at once. Rubber
Band hasn't been timed here.

## Decision

1. **Stretch ahead of time, never on the audio thread.** The engine keeps
   playing plain files. Playback, freeze, bounce and export then use the same
   samples, and stretching costs nothing while playing.
2. **Rubber Band in a crate of its own, `bl-stretch`,** built from its source
   with a small C wrapper, behind one port: samples in, a map of frames, a
   transpose, exact output length out. FFT and resampler choices without
   extra licences; both go in `THIRD_PARTY.md`.
3. **The light stretcher stays** as the web build's stretcher, the test fake,
   and the stand-in while the good copy is being made.
4. **After a tempo change** the clips under the playhead come first, in
   pieces, then the rest in the background, with a count on screen. The
   stand-in plays until the good one is ready, and a bounce or export waits
   for the good ones.
5. **The cache key** holds the file, rate, map, transpose and the stretcher's
   name and version, so a new stretcher never plays an old copy by mistake.
6. **The piece starts with a spike:** both Rubber Band engines and the light
   one on drums, voice and a full mix, at 0.8, 1.25 and 2 times and along a
   ramp, timed on all four CI targets, with files for AJ to listen to. If
   Rubber Band is slower than five times real time on the Intel Mac runner,
   stop and come back to AJ.

## Consequences

- C++ enters the Rust build for the second time (after SQLite), on four
  targets.
- Songs saved with M5's stretched clips sound slightly different once the
  better stretcher makes their copies again. Positions don't change.
- The cache grows with each tempo tried. It needs a size limit and
  oldest-first clearing, which it doesn't have.

## Alternatives

- **Tracktion's real-time auto-tempo** (the plan's wording): heard at once
  after a change, but it costs CPU per clip while playing, and playback and
  render would have to be proven equal.
- **Signalsmith Stretch** (MIT): a simpler licence, and worth adding to the
  spike as the fallback. We found no fair published comparison of quality.
- **Keep ours:** fine for loops, not for voices.
- **SoundTouch** (already compiled in): the plan's light fallback; ours does
  that job.

## Replacing it

One function in `bl-stretch`; the spike's sounds and the exact-length tests
say whether a replacement is good enough.
