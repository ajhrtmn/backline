# Next: the look first (fader caps, track headers), then on with M6b piece 4

**What it's for:** AJ wants the look and the metaphor right before more is built on them (Dec 29). This piece builds the fader cap and the track headers AJ chose from the pictures. When it's done, every fader reads exactly and is easy to grab, and you arrange what's on your track headers yourself, starting from a ready-made set. After it, our engine goes on with piece 4, and later the page plays with this look.

**Model and effort:** Opus 5.6, high.

**First:** which cap and which set a new user starts with: ask AJ if `M6b-ux.md` doesn't say. All seven caps are built, as a setting. If CI's Macs are red on "painted right" or the library search, see `c448347`.

**State:** the three failing checks of Dec 29 are fixed: a stretch brought twice, the Macs' painting check, the Intel Mac's search. Of piece 4 only the first step is there: an instrument with its MIDI FX is one part, `bl_dsp::note_slot`, and the desktop runs it. Our engine doesn't play instruments yet.

**Read**
```gw
section docs/milestones/M6b-ux.md Wanted: a fader cap
section docs/milestones/M6b-ux.md Wanted: it asks
section docs/design/backline-rules.md Accent
section docs/design/backline-rules.md Hands
```

**Where:** `bl-webui/src/fader.rs` (both faders), `header_level` and `header_switches` in `app.rs`, `heights.rs`, `fold.rs` (what gives way first). `faderCap` in `design/tokens.json` and the Fader rule change with the cap. What's on the headers is a setting of the window, by command, with undo.

**Watch out for:** a fader is known by its own id, not its place (`fader_with`). Smoke pictures and the header tests look for controls where they are now. A header is painted for 1,024 tracks: its budget stays.

**Then, piece 4** (`M6b.md`, 4; `docs/notes.md`, "Our engine beside Tracktion's"): give `bl-engine` a step that plays a strip's notes through a `NoteSlot`, then the cycle, the smoothing of jumps (`SeamPlugin.cpp`), the click, and `songOf` with lanes, tempo and instruments.

**Ask AJ:** did the Windows app take the typing delay away? Does its window resize? From January 3: is the song still on their iPhone ("Song", "Here before")? Into ADR-0019.

**Done when:** the caps to choose from and headers that stack and spread by width are in the app, on the desktop and in the page, at every height and by touch, with before and after pictures; every test is green.
