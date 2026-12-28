# Next: M6b piece 3, our engine: clips and the mixer

**What it's for:** M6b makes the web page a real, free studio. What's played of a song is now worked out in a crate of its own, `bl-play`, that a page can use. This piece builds the engine that turns it into sound: clips, fades, loops, faders, busses, sends, plugins and the master. When it's done, a command on your computer renders a song with our own engine, and it sounds the same as today's. Piece 4 adds automation, tempo and instruments, and then the page can play real songs.

**Model and effort:** Opus 5.6, max. If one chat isn't enough, write here where it stopped.

**State:** piece 2 is closed: `bl-play` has the rules, the bridge only translates, and edits reach the engine sooner than before (the numbers are in M6b.md).

**First:** the last finished CI and nightly on main. Red on the run before piece 2 was pushed: a key's name in `shown_tests.rs` on both Macs (mended, not yet seen green there); "a cut through 1,000 tracks" 3% over on Linux (a slow runner); and on the Intel Mac a take that ended by itself in "the transport plays, stops and moves" (`TestMain.cpp:1931`). That one passed six at once here. If it comes back, look at `Transport::poll`'s guard for a device that stops answering.

**From January 3, ask AJ** to open the test page (https://ajhrtmn.github.io/backline/) on their iPhone and send the report: is the song still there after a week ("Song", "Here before")? Write it into ADR-0019.

**Read**
```gw
section docs/milestones/M6b.md 3.
section docs/milestones/M6b.md 4.
section docs/decisions/0018-our-own-engine.md Decision
section crates/bl-play/README.md bl-play
section docs/notes.md Tracktion: playing
section docs/notes.md Speed
```

**Where it starts**
- `bl_play::EngineSong` is all there is to play: rows, clips, gains, sends, busses. `bl-play/src/types.rs` first.
- The judge: random songs in `tests/cpp/Bouncing.cpp` (`BL_SEED`, `BL_SONGS`), Tracktion's render in `engine/src/SongRender.cpp`.
- The spike's engine (`spikes/web-audio`) is thrown away; its way of getting sound to the audio thread stays (ADR-0019).

**Watch out for**
- `tree.rs` places folders and busses as *Tracktion* can have them. Ours needn't lose what Tracktion loses, but has to sound the same.
- Backline's plugins are in `bl-dsp`. EQ, reverb, delay, chorus, phaser and pitch are Tracktion's until piece 5: leave them out of the random songs, and say so.

**Done when:** the exit test of piece 3. The report has the worst null of the 300 songs, and render times beside Tracktion's.
