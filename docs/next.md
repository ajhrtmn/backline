# Next: M6 piece 8b, blend, sends and quick cuts

**Model and effort:** Opus 5.6, high. One chat, this piece only; stop and report when it's done.

**State:** M6 pieces 1 to 8 and 8a are built and pushed. 7a (keeps plugin settings from being lost) isn't built: say so in the report, don't build it here. All M6 decisions and ADRs 0009 to 0015 are accepted; don't reopen them.

**First:** CI and the last nightly on main are green, or that comes first.

**Read**
```gw
section docs/milestones/M6.md 8b
section docs/plan.md 2v
section docs/notes.md song
section docs/notes.md automation
section docs/notes.md screen
section docs/notes.md bridge
section docs/notes.md tracktion
section docs/notes.md export
```
Before writing tests, the subjects `c++`, `waiting`, `random` and `speed` of `docs/notes.md`. No ADR covers blend: write one if a choice in it isn't obvious.

**Where it goes**
- Blend: a new insert field needs its bridge step (notes, Bridge), the lane and modulator target beside the other insert settings, and a place in strips and templates. Around a plugin that reports latency the dry side is delayed as much.
- Sends: `bl-webui`'s mixer strips. Give each knob an id of its own, and let the hand go when it leaves the screen. `knob.rs` already sees to the wheel in a scrolled pane.
- Cuts: `clip.split` is there. A cut through many tracks is one undo step (`Project::together`). `clip.join` writes a new file from the song itself, not from what's heard.

**Watch out for**
- At 100% the path must be the old one to the bit, not a sum with zero.
- A change of blend during a take waits if it would change the plugin chain (`during_take`).
- The toolbar gets a scissors: look at it 1,000 pixels wide with lanes on (`tour-8.txt`).

**Open, not part of this:** sound under WSLg is about 4 dB too quiet; small jumps at a tempo change; pop-out windows (plan 2r); JUCE assertions from `tracktion_AudioFileCache.cpp:1015` in tests that pass.

**Done when:** the exit test passes, CI is green on all four targets and the nightly is green, CHANGELOG, architecture, M6, testing and notes are true, and this file is written anew for piece 9. The report has measured numbers, what existing work was looked at and why it was used or not, and what AJ can try.
