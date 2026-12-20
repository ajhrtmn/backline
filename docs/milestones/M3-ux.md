# M3 — opening UX pass (Dec 20, 2026)

Walked: the page's Mixer and Tracks views at 1400 × 900 and at a narrow
width, the inspector, and the desktop app's smoke-test screenshots
(`screenshots/1-…6-*.png`).

## Decide first

1. **One GUI for both.** The desktop app (JUCE) shows the arrange view of
   M1: no mixer, no clip editing, no inspector. Everything M2 built lives in
   the canvas GUI (`bl-webui`). Building M3's mixer twice would double the
   work and the two would drift. Recommended: the canvas GUI becomes the
   desktop GUI too, with the engine running in-process behind it (the Rust
   window links the C++ engine through `bl-bridge`, the reverse of today);
   JUCE keeps audio devices, plugin hosting and plugin editor windows.
   Until then, the mixer is built in the canvas GUI only and the desktop
   app's arrange view stays as it is.

## Fix in M3

Mixer (page):

2. **No meters.** The point of M3: every strip gets a meter beside its
   fader (peak with hold, RMS body; LUFS and true peak in a readout above
   the name, switchable), and the master gets a loudness panel.
3. **Strips run off the right edge** (Bass Synth, Vox Lead and Bus 1 can't
   be reached). The strip row must scroll sideways, keep the master pinned
   on the right, and follow the selected track.
4. **No master strip.** Add it, pinned at the right like Logic and Pro
   Tools, with the mono check switch on it.
5. **Strips show only fader, pan and R/M/S.** Each strip needs, top to
   bottom as in Pro Tools' mix window: input, inserts (micro-strips with a
   bypass dot and gain-match badge), sends (name and a mini knob), output,
   then pan, mono, R/M/S, the fader and meter, and the name. Sections fold
   (same `section` behaviour as the inspector) so a short window shows
   fader and meter first.
6. **Busses don't read as busses.** Summing stacks and aux tracks need the
   BUS marker in the mixer too, and a stack's child strips grouped under
   it (a thin bracket in the stack's colour edge; folded stacks hide their
   children here as in the edit window).
7. **The selected track isn't marked** on its strip (the inspector shows
   Kick In, its strip looks like the rest). Use the accent rail used in the
   track headers.
8. **Every strip repeats the full dB scale.** Keep the scale on the first
   strip and the master; others show ticks only, which also gives the meter
   room.
9. **Pan knobs are tiny and unlabeled** on strips (34 pt). Raise to 40 pt
   with the readout always visible; right-click mode menu stays.
10. **A tall empty band** sits under the strips at 900 px. Faders should take
    the height that's there (long-throw is the point).

Inspector:

11. "Plugins arrive with plugin hosting (M3)" becomes real insert slots:
    click to open the plugin browser filtered to effects, drag to reorder,
    the bypass dot and gain-match badge as on strips.
12. INPUT and OUTPUT sit under the fader in a narrow column and wrap; move
    them to a row above the fader, like Logic's channel strip order.

Edit window:

13. The master row says "automation lanes arrive with the mixer (M3)":
    in M3, show the master's volume lane there (automation editing itself
    is M6; showing the line is enough now).

## Leave for later

- The desktop app's diagnostics panel and menus (fine for now; they move
  with decision 1).
- Plugin editor windows' look (they're the plugins' own).
