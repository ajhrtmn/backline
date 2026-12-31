# ADR-0013: Takes are lanes beside the playlist; a comp is ordinary clips

- Status: accepted (AJ, Dec 22, 2026)
- Date: 2026-12-21

## Context

Plan §2o: recording over a clip or in a cycle makes takes on the track's takes
list. You comp by promoting ranges to the main playlist, comps stay editable,
and recording never deletes anything. Today a take is a clip laid on top of
the others.

Tracktion has takes and comps inside its wave clips. They live in its edit,
which is only our mirror (CLAUDE.md), and its punch uses the loop range, so
cycle and punch can't be on at once there.

## Decision

1. **A track has a playlist (its `clips`, what plays) and takes** (`takes`: id →
   name, pass number, colour, and clips of the same `Clip` type). Playlists
   you switch between are the same thing: the main one can be swapped with a
   set-aside one.
2. **A comp is ordinary clips.** Promoting a range copies that part of the
   take onto the playlist, on top, with `from_take` naming where it came
   from. Trim, slip, fade and gain work on it because it is a clip. The
   joins are the 10 ms crossfades M3 built (`bl_model::layout`).
3. **One recording is one file.** A cycle recording is a single file, and each
   pass is a take that reads its part of it. No splitting on disk.
4. **Punch keeps the whole pass on disk** and places only the punched part, so
   an early punch can be pulled open afterwards. Our recorder works out
   the ranges; Tracktion only records from start to stop.
5. **After recording,** the newest take goes on the playlist, and whatever it
   covered becomes a take if it wasn't one.
6. **Limits:** 200 takes a track, and the clip limits already in place.
7. **Takes are song data like any other:** they follow the tempo map, move
   with sections, count as used by Clean up, and are compared.

*Added when it was built (Dec 22, 2026):* the recording itself is ours too
(`bl-record`), not only the ranges. Tracktion's recorder starts and stops
with the transport, wants a cycle of two seconds or more, and allocates on
the audio thread. It still counts in and clicks. A pass that Stop cuts short
is a take, but the last whole one plays.

*Added Dec 31, 2026 (alpha 8k):* what's played into an armed track is also
kept in memory while nothing records (`bl_record::Kept`), and `capture` makes
the same kind of recording of it: one file, one take, shifted for the
device's delay in the same way. A loop or a jump in what's kept ends a
stretch; a take is never put together from two.

## Consequences

- Almost no new engine work: the engine plays the playlist and never sees
  the takes.
- Editing a comp doesn't change its take, and the other way round.
- Two people comping the same bar at once both get their pieces; the top one
  plays.
- Takes make snapshots bigger. The budget test gets a song with 20 takes on
  each of 64 tracks.
- Files hold more than what plays. Clean up can offer to trim them later.

## Alternatives

- **A comp as a list of "from here, play take 3":** neat, but every edit tool
  would have to learn a second kind of thing.
- **Tracktion's takes:** state outside the document; rejected.
