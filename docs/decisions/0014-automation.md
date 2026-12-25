# ADR-0014: Automation: one curve evaluator, two ways into the sound

- Status: accepted (AJ, Dec 22, 2026)
- Date: 2026-12-21

## Context

Plan §2p puts automation in M6. ADR-0008 left one question for it: how to
change a setting safely from the audio thread on plugins Backline doesn't run
itself (Tracktion's effects, Airwindows, installed plugins). ADR-0007, ADR-0008
and the M3 report say "automation (M8)"; the plan's M6 row and §2p say M6.
This ADR follows the plan.

## Decision

1. **Lanes are song data.** A lane belongs to a track or the master, names one
   setting (fader, pan, mute, a send, or a plugin's `uid` and setting), and
   holds points: a place in quarter notes (ADR-0011), a value, and the shape to
   the next point (linear, fast, slow, S-curve, hold, with a bend). At most
   20,000 points a lane. A lane whose plugin is gone is kept and shown as
   waiting. *Added Dec 23, 2026, asked by AJ: stairs, in up to 64 even steps.*
2. **Values are stored in the setting's own units** and drawn through its
   control law, so a law can be improved later without changing a mix.
   Shapes between points are worked out along the law.
3. **One evaluator, in `bl-dsp`,** used for drawing, playing and tests, in the
   32-frame steps lined up with the song that ADR-0008 already uses.
4. **Into the sound:**
   - Backline's own plugins: the evaluator gives the base value and
     modulators add to it, in the same step.
   - Fader, pan, mute and sends: a small gain stage of our own reading the
     same evaluator, ramped across each step so nothing zips.
   - Everything else: the evaluator's result, thinned, goes into Tracktion's
     automation curve for that parameter. How finely an installed plugin
     follows is up to Tracktion and the plugin; the piece measures it, and
     the docs say so.
5. **Modulating those other plugins** becomes possible by the same path but
   isn't part of M6.
6. **Writing** (touch, latch, write, trim): the hand's moves go to a lock-free
   queue stamped with the song position. When you let go or stop they are
   thinned and become one command, `auto.write`, and one undo step.
   While a hand is on a control the lane steps aside for it.
   *Added Dec 25, 2026 (M6 piece 8):* written points are kept in chunks, many
   to an entry, because the document takes 7 µs for each entry; and a point can
   play only a part of its curve, so that splitting or cutting one changes
   nothing. A song without either is stored as before.
7. **A lane that is off, or in read-off, leaves the fixed value in charge.**

## Consequences

- The same result at any buffer size, after a jump, in a freeze and in a
  bounce, for everything Backline runs.
- Freeze fingerprints count lanes on settings before the fader.
- Two paths to test. Installed plugins are checked with a test plugin in
  the C++ tests, not with real ones.
- Replacing Tracktion's fader with ours must null against today's mixes
  first.

## Alternatives

- **Tracktion's curves for everything:** its own shapes and timing, nothing
  for the web page, and modulators would sit on a different clock.
- **Commands during playback for each move:** thousands of undo steps, and
  the binder in the loop.
