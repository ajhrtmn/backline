# ADR-0010: The binder changes only what changed

- Status: accepted (AJ, Dec 22, 2026)
- Date: 2026-12-21

## Context

`EditBinder::rebuild` deletes every track in the Tracktion edit and makes all
of them again after each song change, whether or not the song is playing.
`architecture.md` has said since M0 that this becomes incremental; it never
did. ADR-0006 works around part of it by carrying plugin state across.

M6 can't live with it. Punching on the fly, writing automation, comping while
listening, A/B and switching Alternates are all changes made while the song
plays. A rebuilt track loses its reverb tails and restarts its plugins. How
long the gap is hasn't been measured; the piece starts by measuring it.

## Decision

The binder keeps the last `BridgeNode` list and settings it applied, compares
them with the new ones, and does the smallest thing that is right:

1. **A value** (fader, pan, mute, solo, a plugin setting, clip gain): set it
   on the live object. No graph change.
2. **Clips on a track:** add, remove or change those clips. Its plugins stay.
3. **A plugin added, moved or removed, or a route:** that track is built
   again; the others stay.
4. **Anything it can't classify:** the full rebuild, as today, counted in the
   metrics so we can see which changes still do it.

The comparison is a pure Rust function (`bl-play` since M6b piece 2, first in
`bl-bridge`; old list and new list in, a list of steps out). C++ only carries the steps out.

The full rebuild stays as the reference: after any run of edits, the edit
described by `EditBinder::describe` must equal one built from scratch.

## Consequences

- Most edits stop being audible as gaps, and cost what changed instead of
  the size of the song.
- Two ways to reach the same edit is a new kind of bug. The fuzz test that
  compares them is what makes this safe, and it comes first.
- Low latency mode, freeze and the kept plugin state run at rebuilds today;
  each needs a place in the steps.
- ADR-0007 (render-ahead) assumes the graph only changes at a rebuild. With
  this, "rebuild" there means steps 3 and 4.
- Not promised: a graph change (step 3) without any gap. Tracktion swaps
  graphs its own way; the piece measures it and reports the number.

## Alternatives

- **Keep rebuilding, but only when stopped.** Then nothing you change is
  heard until you stop, which is worse.
- **Our own engine graph.** Far too much for this problem.
