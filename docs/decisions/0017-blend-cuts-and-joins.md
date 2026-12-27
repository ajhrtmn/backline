# ADR-0017: Blend beside every plugin; cuts that aren't heard; joins from the song

- Status: accepted (built in M6 piece 8b)
- Date: 2026-12-26

## Context

AJ asked for a blend on every plugin slot, cuts anywhere and joined clips
(plan §2v). Measured before building: a clip cut in two differed from the
whole by up to -20 dB for a moment. Tracktion played files two samples late
and caught up in a clip's first block, half a fade began again as a whole
one, and a cut inside a crossfade moved the crossfade.

## Decision

1. **Blend is a setting like any other,** `insert:mix`, numbered after the
   plugin's own. Lanes, hands, modulators, strips and undo then need nothing
   special. A plugin's own settings can't have that id.
2. **The dry side is ours, not Tracktion's.** Tracktion's wet and dry gains on
   installed plugins aren't lined up with the plugin's delay, and its own
   effects have none. A ring in `bl-dsp` keeps the input as long as the plugin
   says it's late. Backline's plugins use it inside; the others get the tap
   and trim that gain-match already had.
3. **At 100 % nothing runs.** Not a sum with zero: the code isn't entered, and
   around an installed plugin the pair isn't there. The pair goes in when a
   blend, a lane for it, gain-match or delta asks for it.
4. **At most ten seconds of delay are believed.** While a new delay fills, the
   plugin is heard alone rather than a wrong dry side.
5. **Cuts are mended where they broke:** the file reader
   (`cmake/TracktionFixes.cmake`), fades that know which part of themselves
   they are, and pieces of one clip laid out as one run.
6. **A join is worked out from the song,** not rendered by the engine: the
   clips' files, gain and fades, before the track's plugins. It doesn't
   depend on buffer sizes, runs without a device and can be tested without
   the engine. The bridge and the join read the same list of parts
   (`bl-model/src/parts.rs`), so they can't drift apart.

## Consequences

- A plugin that reports its delay wrongly sounds hollow when blended. The
  explainer says so.
- Blending an EQ or filter changes its curve as well as its amount, because
  the paths differ in phase. Also said there.
- The first blend on an installed plugin changes the chain, so during a take
  it waits for the end.
- A join leaves out the track's plugins. Printing those is what bounce is for
  (piece 9).
- Stretched clips have to be stretched before they're joined; a join does
  that first and takes that long.

## Alternatives

- **Tracktion's `dryGain` and `wetGain`:** see 2.
- **Rendering a join with the engine:** piece 9 needs that for a bounce, but
  here it would print rounding, and need the chain taken out around it.
- **A tiny crossfade at every cut:** hides a fault instead of mending it, and
  is still a change you didn't ask for.
