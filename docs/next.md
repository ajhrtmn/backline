# Next: the desktop alpha, piece 2 (a guard for your ears, and a listening level)

**What it's for:** the alpha is a whole DAW that other people can install and make a song with. After this piece no plugin can scream in your headphones: the sound fades within a hundredth of a second, the track that did it is named and muted, and the rest plays on. You also get a listening level: buttons and keys that turn down what you hear, without touching the mix, the meters or an export. After it comes the song that's damaged and still opens.

**Model and effort:** Opus 5.6, high.

**First:** main's CI, after the push of piece 1.

**State:** piece 1 is done: eight themes picked from pictures, controls in the track's colour (a switch, off to begin with), looks kept, shared and opened as a file, on the desktop and in the page. AJ's other wishes of Dec 29 are in the plan as pieces 8a to 8h.

**Read**
```gw
section docs/milestones/alpha.md Decided here
section docs/milestones/alpha.md 2. A guard
section docs/design/backline-rules.md Making it your own
```

**Where:** the engine's side goes beside `engine/src/MeterPlugin`, its rule in `bl-dsp` as a pure core with its tests. The level's buttons go in the top bar, `bl-webui/src/app/bar.rs` (what doesn't fit folds, `fold.rs`); its commands are window commands (`bl-commands/src/window.rs`), its value belongs to the computer (`App::prefs`), never to the song. Piece 8c will let people move the bar's parts, so make it a group of its own.

**Watch out for:** an export and every meter come before the listening level; test that bit for bit. Nothing may be asked for, locked or logged on the audio thread. Never run anything beside the app check: its recording tests are in real time.

**Ask AJ:** how the themes, the headers and Arrange feel in use. Did the Windows app take the typing delay away, and does its window resize? Whether to ask SignPath now for the free Windows signing (`alpha.md`, question 2). From January 3: is the song still on their iPhone ("Song", "Here before")? Into ADR-0019.

**Done when:** piece 2's two exit tests in `alpha.md`. The report says how fast the guard is, in ms, and what it costs.
