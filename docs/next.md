# Next: M6 piece 9, bounce in place, and stacks

**Model and effort:** Opus 5.6, high. One chat, this piece only; stop and report when it's done.

**State:** M6 pieces 1 to 8, 8a and 8b are built and pushed. 7a (keeps plugin settings from being lost) isn't built: say so in the report, don't build it here. All M6 decisions and ADRs 0009 to 0015 and 0017 are accepted; don't reopen them.

**First:** look at the last finished CI and nightly on main. Red comes first. Still running: start, and look again before you push.

**Read**
```gw
section docs/milestones/M6.md 9.
section docs/notes.md song
section docs/notes.md bridge
section docs/notes.md tracktion
section docs/notes.md export
section docs/notes.md recording
```
Before writing tests, the subjects `c++`, `waiting`, `random` and `speed` of `docs/notes.md`.

**Where it starts**
- Decided (M6, question 7): a bounce prints clips, instrument, MIDI FX and inserts, before the fader. The new track takes over fader, pan, sends and their automation; the old one is switched off and hidden, never deleted.
- `SongExport` (`engine/src`) already renders a song of its own on its own thread, shows progress, leaves no file when given up, and nulls against what's played. Look there before writing a renderer; `renderFreeze` is the one to replace.
- `clip.join` (8b, `bl-project/src/join.rs`) shows how a new file and its clip go into the song as one undo step, and how a full disk leaves nothing behind. It leaves plugins out; a bounce is for those.

**Watch out for**
- Tracktion's convenience render ignores mutes and solos, and so does the tests' `render()`. A render also leaves bypassed plugins out along with their delay.
- `EngineSong::rough`: no quick, stretched stand-ins in a file. `engine_song_kept`: no take that's only being listened to.
- A bounce during a take waits (`during_take`).
- New controls follow BL-TCH-01: also by a plain tap.

**Open, not part of this:** touch in the whole desktop window (plan 2v, end); sound under WSLg is about 4 dB too quiet; small jumps at a tempo change; pop-out windows (plan 2r); JUCE assertions from `tracktion_AudioFileCache.cpp:1015` in tests that pass.

**Done when:** the exit test and all tests here pass, it's pushed, CHANGELOG, architecture, M6, testing and notes are true, and this file is written anew for piece 10. The report has measured numbers, what existing work was looked at and why it was used or not, and what AJ can try.
