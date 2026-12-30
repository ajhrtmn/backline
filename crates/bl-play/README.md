# bl-play: what is played of a song

The rules between a song and whatever plays it: which clip is heard where and
with which fades, which lanes and modulators move what, where every track, send
and bus leads, and what an edit changes of all that. No engine, file, screen or
clock is in here, so it builds for the web. Two sides use it: `bl-bridge` puts it
in C++'s words for Tracktion, and our own engine, `bl-engine`, reads it as it is.

```rust
let song = bl_play::song_from(&snapshot, &master_inserts, cycle, &listening, &last);
let plan = bl_play::plan(&last, &song); // the steps from the one to the other
```

| File | What it does |
|---|---|
| `src/types.rs` | The words: rows, plugins, clips, steps. Plain data |
| `src/flat.rs` | A snapshot laid flat: rows, routes, and where clips come from |
| `src/song.rs` | `EngineSong`: all of it worked out, shared with the song before, and what can be asked of it |
| `src/clips.rs`, `loops.rs`, `patching.rs` | A track's clips as pieces of sound: overlaps, crossfades, loops, drawn-out clicks |
| `src/lanes.rs`, `modulation.rs`, `plugins.rs` | What moves which setting, and who runs a plugin |
| `src/tree.rs` | Folders, stacks and busses as Tracktion can have them |
| `src/ways.rs` | Where each row leads, whether it's heard there, and what a mute silences: what our own engine mixes by |
| `src/silence.rs` | Why a track can't be heard at a place: every reason, from its clips to the master |
| `src/time.rs` | A time in the song as beats and bars, for what keeps time with it |
| `src/steps.rs`, `take.rs` | From one song to the next (ADR-0010), and what waits while recording |
| `src/copies.rs`, `dress.rs` | Stretched sounds (ADR-0012): their names, the port they come through, and what plays until they're there |

**Sharing is the speed.** Rows whose clips, tempo and lanes are as they were keep
the same `Arc`s as in `last`, so an edit costs what it changed. Give `song_from`
the song the engine has, not a blank one.

**A new field** doesn't compile until `steps.rs` says which step carries it, and
`bl-bridge/src/song.rs` how C++ hears of it.

Test: `cargo test -p bl-play` (more songs: `BL_SONGS=5000`; one again:
`BL_SEED=<n> BL_SONGS=1`) · budget: `cargo test --release -p bl-play --test perf -- --ignored`
