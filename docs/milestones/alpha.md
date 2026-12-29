# Desktop alpha: a whole DAW that other people can test

AJ, Dec 29, 2026: "I also want to like get to an "alpha" for this whole thing that is a full
functioning DAW that can be tested by other people easily on desktop, then we can do the custom
engine and web and collab and beyond..." It runs on Tracktion, with what M0 to M6 built.
What can go wrong, and what there is against it: `alpha-risks.md`, whose rows name their piece.

## Exit tests

| Test | Proven in |
|---|---|
| Five people who aren't AJ, coming from at least three other DAWs, install it, record, arrange, mix and export a song on their own computers without help: Windows, Mac and Linux among them | 11 |
| A night of the chaos test: the app never falls over for good, every song opens, and nothing that was saved is missing | 10 |
| From one report file alone, a fault made on purpose is found and played again here | 7 |

## For AJ to decide

| # | Question | When | What we'd do |
|---|---|---|---|
| 1 | Which themes, from pictures | piece 1 | |
| 2 | Signing: a Mac opens an app from the internet without a fight only if it's signed and notarised, which takes an Apple developer account that costs money every year. Windows: SignPath signs open source for free, once the project is approved (`release.yml` waits for it) | before 9 | Ask SignPath now, it takes time; Apple before piece 9 |
| 3 | Where testers send reports and talk | before 7 is done | An address of its own, no account needed to write |
| 4 | Who the five are | before 11 | People who make music, not programmers; one who has never used a DAW |
| 5 | Of piece 8's list, what's in and what waits | piece 8 | |

## Decided here

- **One piece per chat,** in this order. AJ may swap any two; the guard (2) comes before
  anyone else plays a note.
- **Every fix is built with the trouble it's for:** the test comes first and causes it.
- **Plain words, four rules:** work first; one broken piece costs only itself; said with what
  to do; every way out can be undone (`alpha-risks.md`).
- **Every screen made or changed** follows "Wanted" in `M6b-ux.md`: familiar to people from any
  DAW, changed by hand on the thing itself, big enough for a finger.
- **Not in the alpha:** our own engine, the web, sharing, stand-ins for plugins, video.

## Build order

### 1. Colours and themes
- **Delivers:** `M6b-ux.md`, "Wanted: colours, themes": themes picked from pictures, controls
  in the track's colour, a look saved, shared and opened as one small file.
- **Exit test:** every theme passes the readability tests; a file goes out and comes back the
  same; a damaged or hostile one changes nothing.
- **Where it starts:** `theme.rs`, `Theme::own`, the tray in `app/arranging.rs`. Pictures first.

### 2. A guard for ears and speakers
- **Delivers:** behind the master, always on and never in an export: past a level no music
  has, or at a sound that isn't a number, it fades out within a few ms, says which track it
  was, mutes that one and lets the rest play on. The computer's own speakers with an open
  microphone start unmonitored, with a word on headphones. A device used for the first time
  starts 20 dB down.
- **Exit test:** a plugin that screams, sends NaN or jumps by 60 dB, at any block size, is
  gone within 10 ms, and the right track is named. Loud music never sets it off: 300 random
  songs and a mastered one at full level, sample for sample as without it.
- **Budget:** nothing asked for on the audio thread; under 0.1% of a core.
- **Where it starts:** `engine/src/` beside `MeterPlugin`, its core in `bl-dsp`.

### 3. A song that's damaged opens and is mended
- **Delivers:** all that can be read opens. What can't is listed piece by piece in plain words
  with its fix beside it: find the file (by its fingerprint, not its name), take it from an
  autosave or a Version, leave the plugin out for now, go on without. Autosaves at growing
  distances (minutes, hours, days), each read back after it's written. Two copies that went
  their own ways, or a cloud folder's "conflicted copy", are put together with what differs
  side by side (Compare, Bring over). A bin for the song's files, 30 days. The original is
  kept until you say otherwise. `backline doctor` has the same core.
- **Exit test:** by seed, songs with bytes flipped, files cut off, taken away and swapped, and
  power lost at any write: none crashes the app, none loses what was still readable, every
  repair can be undone.
- **Where it starts:** `bl-project` (recovery, `doctor`), the tests named in `alpha-risks.md`, 1.

### 4. "No sound" and "Why can't I hear this?"
- **Delivers:** one place that walks from the device to the speaker with a test tone, finds
  what's wrong and mends it with a tap. On any track, "Why can't I hear this?" names the
  reason (a solo elsewhere, a mute, a fader, a stack that's off, a clip that's muted, no
  input) with the fix. "Standard view" puts the window back, never the song.
- **Exit test:** for every reason a track can be silent in 300 random songs, it names the right
  one, and its fix makes it heard.
- **Where it starts:** `bl-play/src/ways.rs` knows who is heard and what a mute silences.

### 5. Told before it's too late
- **Delivers:** minutes of recording left on the disk; "nothing is coming in" after two
  seconds; the microphone's permission asked for with why, on Mac and Windows; a take that
  clipped or has a gap says so; what a device does on being unplugged, plugged in again,
  taken over, or set to another rate; sleep and a closed lid; a drive pulled out.
- **Exit test:** each caused on purpose, with a made-up device in CI and by hand on the three
  systems, from a list AJ can go through.
- **Where it starts:** `tests/cpp/Taking.cpp`, `tests/cpp/Device.cpp`.

### 6. Plugins that misbehave
- **Delivers:** after a crash the song opens with the plugin that did it switched off, and
  offers it back; one that hangs is named, to wait for or switch off; windows that ask for a
  licence come to the front; **a safe start** (Shift, or offered after two failed ones): no
  plugins, the standard device and window.
- **Exit test:** a plugin made to crash, hang and lie, at each moment it can: the song is
  whole and playing again within one restart.
- **Where it starts:** `CrashReporter`, `ThirdParty.cpp`, the scan in a process of its own.

### 7. Really good logs, and "Report a problem"
- **Delivers:** AJ: "Will need really good logs and such for debugging". From one file: the
  computer and its sound devices, every command with its time, dropouts and what was loading,
  plugins with their versions, refusals and errors with their cause, a crash with its stack.
  `backline replay <report>` plays the commands again here. "Report a problem" makes the file,
  shows what's in it in plain words, leaves out names of songs, tracks and folders unless
  they're ticked, and sends nothing by itself.
- **Exit test:** ten faults put in on purpose, each found from its file alone. No name is in a
  file that hasn't one ticked (searched for, by test).
- **Budget:** under 0.5% of a core; the logs never take more than 50 MB; nothing on the audio
  thread but `bl-metrics`' events.
- **Where it starts:** `bl-metrics`, the command log and its replay (ADR-0004), `Crashes/`.

### 8. What a tester would miss at once
- **Delivers:** a walk through a first evening, as somebody from each of Logic, Pro Tools,
  Ableton, Reaper and GarageBand, and as a beginner; a list with what each gap costs, ordered
  with AJ; then the first of it. Likely on it: MP3 and FLAC, your own keys, a tuner, finding
  missing plugins, groups, the demo song, a first-run tour that ends with a sound made.
- **Exit test:** the walks again, with nobody stuck.

### 9. Installing, first run, updates
- **Delivers:** one file for each of Windows, Mac (both kinds) and Linux that installs and
  opens without a fight; a first run that finds the sound and plays within a minute; updates
  that are offered and never forced; a song from an older version is copied before its first
  save in a new one; going back a version; a plain page that says what it is, what an alpha
  means, and how to get out of trouble. Nothing goes online unasked, the look for updates too.
- **Exit test:** fresh computers in CI install, start, play, update, go back and uninstall.
- **There is:** `release.yml` makes a Windows folder, unsigned until SignPath approves it. No
  Mac or Linux package yet.

### 10. The chaos test
- **Delivers:** a night of random songs played, recorded, edited and saved while the disk
  fills, files and devices go, the app is killed and bytes are broken, all by seed.
- **Exit test:** the second one above, three nights in a row, and what it found is mended.

### 11. The five, and closing
- **Delivers:** they get it, with one page. We watch, or read their reports, and mend what
  stops them. Then the UX pass, the report, and what the engine, web and sharing get out of it.
