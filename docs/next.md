# Next: colours and themes, the last of the look before the desktop alpha

**What it's for:** AJ wants to choose colours and themes, have controls in the track's colour, and pass all of that on as a file. When it's done you pick a theme from pictures that change the whole window as you tap, tint each track's controls in its colour, and share a theme or a header layout by dropping a file. After it comes the desktop alpha: a whole DAW that other people can test (plan §4, "The order from Dec 29").

**Model and effort:** Opus 5.6, high.

**First:** pictures of a few themes for AJ to choose from, on a board like the one in `M6b-ux.md`; build after that. Ask what they think of the headers and Arrange now that they've used them.

**State:** built on Dec 29: seven fader caps, headers that stack and spread by width, Arrange by hand, copying plugins with Option. Our own engine (M6b piece 4) waits until after the alpha: only its first step is there, `bl_dsp::note_slot`.

**Read**
```gw
section docs/milestones/M6b-ux.md Wanted: colours, themes
section docs/milestones/M6b-ux.md Wanted: customizing
section docs/design/backline-rules.md Accent
section docs/design/backline-rules.md Say it more
section docs/design/backline-rules.md Making it your own
```

**Where:** `bl-webui/src/theme.rs` reads `design/tokens.json`; `Theme::own` is the track's colour while its strip is drawn (`level_by`), used by the caps so far. `app/arranging.rs` has the tray to put this in. Prefs are in `App::prefs`.

**Watch out for:** `Theme` is cloned for every strip that's drawn: keep it small. The painter repaints all when textures change, and a theme changes every colour. JUCE's own windows take their colours from the generated `bl/Tokens.h`.

**Ask AJ:** did the Windows app take the typing delay away? Does its window resize? From January 3: is the song still on their iPhone ("Song", "Here before")? Into ADR-0019.

**Done when:** a theme and tinted controls are chosen by tapping pictures, on the desktop and in the page; every theme passes the readability tests; a theme file goes out and comes back the same, and a damaged or hostile one changes nothing.
