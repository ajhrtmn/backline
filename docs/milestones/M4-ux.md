# M4 — opening UX pass (Dec 20, 2026)

Closed Dec 21: fixes 7, 8, 10, 11, 12 and 13 are done; 9 needs a check by hand. See `docs/milestones/M4.md` ("Closing UX pass").

Walked: the page's Tracks and Mixer views and the Plugins tab at
1211 × 908, with an instrument track added (`track.add instrument Keys`)
beside the demo song's Bass Synth. Screenshots: `docs/images/m4-ux/`
(1 tracks, 2 plugins tab, 3 mixer). The desktop app runs the same canvas
(ADR-0005), so these are its screens too.

## What's there today

- Instrument tracks exist as a kind (`instrument_track`), and the model
  already keeps MIDI clips off audio tracks. That's all: a MIDI clip has
  no notes, nothing makes sound, and the track looks exactly like an
  audio track everywhere.

## Decide first

1. **Where notes live.** Recommended: a MIDI clip keeps its notes in the
   document, in a `notes` list on the clip (pitch, start, length,
   velocity), with times in ticks (960 per quarter note) from the clip's
   start. Clips stay placed in samples as today; ticks keep a phrase's
   rhythm when the tempo track arrives (M6). Notes are edited in place
   (one map per note), so two people editing different notes both keep
   theirs. Caps: notes per clip and per song in `bl_model::limits`.
2. **How an instrument makes sound.** Recommended: a second bl-dsp trait,
   `Instrument` (notes in, audio out), beside `Processor`. The engine
   hosts it as a Tracktion plugin that reads the block's MIDI and hands
   the events to Rust in one `rt_*` call per block (a fixed-size slice,
   no allocation). Hosted synths (third-party) use Tracktion's own
   external-plugin path in the same instrument slot.
3. **Key-to-sound < 10 ms, measured how.** Recommended: the synth adds no
   latency (a note at frame *n* sounds at frame *n*), tested in Rust; the
   engine path is tested by injecting a note into a live MIDI input in
   the C++ tests and finding the first sound within one block; the budget
   is then block + device latency, which the report states for 128
   samples at 48 kHz (2.7 ms per block). A real interface can't be tested
   in CI; say so.
4. **"No stuck notes in a 1-hour fuzz" in simulated time.** Recommended:
   a pure Rust harness that runs the whole note path (MIDI FX, voice
   allocation, transport stops, loops, jumps, clip edits, track off,
   instrument swaps) for one hour of song time at 48 kHz from a seed, and
   checks every note-on is matched by an off and every voice falls
   silent. Nightly runs more seeds. Wall-clock hours in CI would waste
   runners.
5. **Musical typing vs single-key mode.** Letters are already edit keys.
   Recommended: musical typing is a toggle (command `keys.musical
   on|off`, a toolbar button and a key in each keymap), shown by a strip
   of key caps at the bottom of the edit window while it's on; while on,
   the two keyboard rows play notes and the edit keys pause.
6. **Piano roll: one widget, two places.** The editor window and the
   in-place view on tall tracks are one `PianoRoll` widget in bl-webui
   given a rectangle; the window just gives it more room and a keyboard
   strip. Ghost notes from other tracks come with it (plan §2d).

## Fix in M4

Tracks (picture 1):

7. **Instrument tracks look like audio tracks.** The header needs a
   marker (the desktop arrange already says INST) and the record button
   should mean "record MIDI" there. The instrument's name shows under the
   track name.
8. **Clicking the Keys header didn't select it** in this walk (Gtr R
   stayed selected). Check by hand; if real, a hit-test bug to fix first.
9. **The tracks don't scroll with the mouse wheel** in this walk (the
   9th track was below the master row until two stacks were folded).
   Synthetic wheel events may not reach the canvas, so check by hand; a
   long song must scroll.

Inspector and mixer (picture 3):

10. **Bass Synth's strip says "No input".** An instrument track's input is
    a MIDI input (all inputs, or one device and channel), and its strip
    needs an **instrument slot** above the inserts: the stock synth by
    default, any instrument from the Plugins tab, a MIDI FX slot list
    above it.
11. **Gain-match badges on third-party inserts** use the same badge as
    stock ones; nothing new to design.

Plugins tab (picture 2):

12. **Stale text:** "arrives with plugin hosting (M3)". Stock lists the
    real stock plugins now; add an **Instruments** group (stock synths
    first, then hosted ones), and **MIDI FX**.

New screens (sketch in the page first, plan §2j order):

13. **Piano roll** (window and in place), **chord pads**, **step input**
    (a small panel: note length, rest, tie, chord), **capture** (a
    button that keeps the last minute you played without recording),
    **quantize/humanize** (a panel: grid, strength, swing, seeded
    humanize), **scale lock** (song key and scale; notes off the scale
    snap or are blocked).

## Not in M4 from this walk

- Folded stacks drawing their children's clips (plan §2p) and clip mute
  and track on/off (§2m) are M4 rows of other sections; they stay in the
  plan and are picked up if time allows, otherwise listed in the report.
