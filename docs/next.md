# Next: the desktop alpha, piece 1 (colours and themes)

**What it's for:** the alpha is a whole DAW that other people can install and make a song with. Its plan has eleven pieces: the look, a guard for your ears, songs that mend themselves, help when there's no sound, good logs, installers, then five testers. This piece finishes the look: you pick a theme from pictures that change the whole window as you tap, tint each track's controls in its colour, and pass a look on as a file. After it comes the guard that stops a plugin from screaming in your headphones.

**Model and effort:** Opus 5.6, high.

**First:** pictures of a few themes for AJ to choose from; build after that. Ask what they think of the headers and Arrange, now that they've used them. Remind AJ of `alpha.md`'s question 2: asking SignPath takes time, so now is good.

**State:** built on Dec 29 and on main: seven fader caps, headers that go from flat to tall as they narrow, Arrange by hand, Option-drag to copy plugins. The three checks that failed on CI are mended; if a Mac is red on "painted right" or the library search, see `c448347`. Our own engine and the web wait until after the alpha.

**Read**
```gw
section docs/milestones/alpha.md Decided here
section docs/milestones/alpha.md 1. Colours
section docs/milestones/M6b-ux.md Wanted: colours, themes
section docs/milestones/M6b-ux.md Wanted: customizing
section docs/design/backline-rules.md Accent
section docs/design/backline-rules.md Making it your own
```

**Where:** `bl-webui/src/theme.rs` reads `design/tokens.json`; `Theme::own` is the track's colour while its strip is drawn (`level_by`), so far only for the caps. The tray to put this in: `app/arranging.rs`. What's kept between sessions: `App::prefs`.

**Watch out for:** `Theme` is cloned for every strip that's drawn: keep it small. JUCE's own windows take their colours from the generated `bl/Tokens.h`. Never run anything beside the app check: its recording tests are in real time.

**Ask AJ:** did the Windows app take the typing delay away? Does its window resize? From January 3: is the song still on their iPhone ("Song", "Here before")? Into ADR-0019.

**Done when:** piece 1's exit test in `alpha.md`, on the desktop and in the page, and AJ has chosen the themes.
