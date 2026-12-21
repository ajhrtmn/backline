# M5 — opening UX pass (Dec 21, 2026)

Walked: the page's Tracks view and the Loops tab at 1211 × 908 and
1500 × 900, with the demo song. Screenshots: `docs/images/m5-ux/`
(1 tracks at the narrower size, 2 the Loops pane). The desktop app runs the
same canvas (ADR-0005), so these are its screens too.

## What's there today

- The right pane has a **Loops** tab with a search box that does nothing and
  three empty groups. Presets are the built-in strips only (`strips`).
- The app opens on the last song or the demo song; there's no start screen.
- The model has a song key, a tempo and a meter. A clip has no speed or
  pitch of its own, and only WAV files can be imported.

## Decide first

1. **Where the index lives.** A SQLite file in the user's app folder, written
   by a new crate (`bl-library`) and treated as a cache: delete it and it is
   rebuilt. What you chose yourself (folders, favourites) is a plain text
   file beside it, so a damaged index never costs you anything. ADR-0009.
2. **Where key and tempo come from.** In order: the file's own chunks (Apple
   Loops in AIFF and CAF, ACID and `smpl` in WAV), then the file name
   ("Bass_120_Am.wav"), then analysis. Each result says which. ADR-0009 also
   proposes our own analysis in Rust in place of aubio, which finds tempo but
   has no key detection.
3. **What "follows the song" means, exactly.** One rule (`bl-loops`), used by
   the preview, the list and the drop:
   - speed = song tempo ÷ loop tempo, taking the loop at half or double time
     when that is nearer (a 70 BPM loop in a 140 BPM song plays as it is);
   - pitch = the shortest way to the song's key, at most 6 semitones; a minor
     loop in a major song goes to the relative minor, and the other way round;
   - drums, one-shots and loops with no key are never transposed; one-shots
     are never stretched;
   - "fits" means within 25 % of the tempo and 3 semitones of the key.
4. **The drop is the preview.** Preview and clip come from the same stretch
   code with the same two numbers, which the clip keeps (`speed`,
   `transpose`). The original file goes into `Audio Files/` untouched; the
   stretched copy is a cache, like a rate conversion (ADR-0003).
5. **One template format.** A patch, a track template and a session template
   are the same readable JSON, holding one track, a stack, or a whole song's
   tracks and settings. Strip presets are its inserts alone. No audio in any
   of them. Saving over one asks first and keeps the old copy.
6. **The start browser is a page of the same window**, not a dialog: it
   covers the edit window, opens with `start`, closes with Escape, and never
   blocks on a missing plugin.

## Fix in M5

7. **The right pane cuts off its own text** at the left edge (picture 2:
   "Previews" reads "reviews") and is too narrow for a list. Make it wider
   and resizable, and keep its contents inside.
8. **The right pane folds without saying so** (picture 1: its switch is lit,
   the pane isn't there). Opening it in a narrow window should fold the left
   pane instead: the pane you asked for wins.
9. **KEY and TEMPO can't be clicked.** Previews follow them, so they need a
   way in: a menu of keys, and a typed or dragged tempo.
10. **Track names run under the R button** ("Snare Top", "Overheads"). Cut
    long names with an ellipsis; the full name is in the tooltip.
11. **The Loops tab becomes the browser:** sources, search, filters (loops,
    one-shots, fits the song, favourites), a list that stays quick at 20,000
    rows, and the preview bar (level, follow key, follow tempo). Each row
    shows the loop's tempo and key and how far it moves to fit
    ("+2 st · 104 %"), in words as well as colour (BL-ENC-01).

## Not in M5 from this walk

The plan marks these M5 in other sections, but they aren't in M5's row or its
exit test: windows of their own for the edit view and mixer (§2r), the free
plugin browser (§2k), and the rest of Settings (§2s). They stay in the plan;
the report says where each stands. Macros and micro strips are carried over
(AJ, Dec 21).
