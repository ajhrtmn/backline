# Next: the desktop alpha, piece 6 (plugins that misbehave)

**What it's for:** the alpha is a whole DAW that other people can install and make a song with. Testers bring their own plugins, and some of those crash, hang or hide a window. After this piece a bad plugin costs you that plugin, not your evening: the song opens with it switched off and offers it back, one that hangs is named, and holding Shift starts Backline without any. After it come good logs and "Report a problem".

**Model and effort:** Opus 5.6, high.

**First:** CI and the nightly for the last push. The new device tests (`Troubles.cpp`) have only run on Linux; `Microphone.mm` and the Windows half of `Microphone.cpp` have never been compiled here. A red there comes first.

**State:** pieces 1 to 5 are done with made-up devices. By hand, piece 5 is AJ's: `docs/milestones/alpha-by-hand.md`. Pieces 8k to 8o (keep what I just played, hearing yourself sooner, a headphone mix, a light song, two interfaces) wait for AJ to place them (question 10).

**Read**
```gw
section docs/milestones/alpha.md Decided here
section docs/milestones/alpha.md 6. Plugins
section docs/milestones/alpha-risks.md 4. Plugins
section docs/milestones/alpha-risks.md 7. When it happens
```

**Where:** `engine/src/CrashReporter`, the scan in a process of its own (`BacklineApplication.h`), `tests/cpp/Installed.h` for a plugin that's installed in a test. Which plugin to leave off after which crash is a pure rule; the shell only reports. `app/sounding.rs` is a window that says and mends.

**Watch out for:** a plugin left off keeps its settings, also through a save (`KeptStates`). A crash in a take: the take comes back too. A test that crashes on purpose needs a process of its own. Nothing runs beside the app check: it records in real time.

**Ask AJ:** Where 8k to 8o go. How the by-hand list went. How "Why can't I hear this?", No Sound, Standard View, the mending window, Clean Up, LISTEN, the themes, headers and Arrange feel. Did the Windows app take the typing delay away, and does its window resize? From January 3: is the song still on their iPhone ("Song", "Here before")? Into ADR-0019. Has the microphone guide (Stripline, `docs/mic-modelling`) been sent?

**Done when:** piece 6's exit test in `alpha.md`. The report says at which moments a plugin was made to crash, hang and lie, on which systems, and how long until the song played again.
