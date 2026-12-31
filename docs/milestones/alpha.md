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
| 1 | Which themes, from pictures | piece 1 | **Decided** (Dec 29, 2026): all eight, Orchid first, controls in the track's colour off until it's switched on. The track's colour is to be on by default since Dec 31 (8s) |
| 2 | Signing: a Mac opens an app from the internet without a fight only if it's signed and notarised, which takes an Apple developer account that costs money every year. Windows: SignPath signs open source for free, once the project is approved (`release.yml` waits for it) | at 9 | **Decided** (Dec 31, 2026): no signing unless it has to be (see \"Decided here\") |
| 3 | Where testers send reports and talk | before 7 is done | An address of its own, no account needed to write |
| 4 | Who the five are | before 11 | People who make music, not programmers; one who has never used a DAW |
| 5 | Of piece 8's list, what's in and what waits | piece 8 | |
| 6 | The formant plugin: in the alpha, or right after it | before 8e | **Decided** (Dec 29, 2026): in the alpha, piece 8f, its delay measured first |
| 7 | Changing a clip's key: in the alpha, or after it | before 8g | **Decided** (Dec 29, 2026): in it, for MIDI and one voice at a time; recorded chords after the alpha |
| 8 | Which rows of `mixers.md` are in | piece 4 | **Decided** (Dec 30, 2026): 2 and 4 in 8i, 1 in 8j. 9 and 10 when the measuring of microphones begins; the rest as `mixers.md` says |
| 9 | One of your own knobs, after a setting under it was moved by hand | before 8j | The knob stays where it is, marked as changed, and takes over again at its next turn |
| 10 | Where 8k to 8o go | any time | **Decided** (Dec 30, 2026): right after 6, in this order: 8k, 8l, 8m, the first half of 8o, 8n. Then 8p, 8q, 8r (Dec 31) |
| 11 | The details of the one-key set (8p) | before 8p | **Decided** (Dec 30, 2026: "I just want all my needed tools accessible easily and quickly via key commands"): ours to settle. Z paste, X cut, C copy; Shift for zooming up and down; after 8n |

## Decided here

- **No signing unless it has to be** (AJ, Dec 31, 2026; this replaces what decision 2 leaves for piece 9).
  The people are likely ones AJ works with, mostly on the web. Desktop isn't written off; native is wanted
  most on iPhone and iPad. Piece 9 ships unsigned, with the warning's clicks shown in pictures (a Mac build
  still gets the free ad-hoc signature).
- **One piece per chat,** in the order they stand here (8i comes before 8a, and 8j after it). AJ may swap any two; the guard (2) comes before
  anyone else plays a note.
- **Every fix is built with the trouble it's for:** the test comes first and causes it.
- **Plain words, four rules:** work first; one broken piece costs only itself; said with what
  to do; every way out can be undone (`alpha-risks.md`).
- **Every screen made or changed** follows "Wanted" in `M6b-ux.md`: familiar to people from any
  DAW, changed by hand on the thing itself, big enough for a finger.
- **Must be in it** (AJ, Dec 29, 2026: "All the aforementioned should be in alpha"): themes and
  look files (1), the listening level (2), and all of 8a to 8h; since Dec 30, 2026 also 8i
  and 8j. None of them is put off.
- **Not in the alpha:** our own engine, the web, sharing, stand-ins for plugins, video,
  changing the key of recorded chords.

## Build order

**Where it stands** (Dec 31, 2026). In the order they're built:

| Done | Next, in order | After those | Noted, not yet placed |
|---|---|---|---|
| 1 to 6, 8k | 8l, 8m, first half of 8o, 8n, 8p, 8q, 8r | 7, 8, 8i, 8a, 8j, 8b to 8h, rest of 8o, 9, 10, 11 | 8s (touches 8a, 8c, 8p and decision 1) |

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
- **And a listening level** (AJ, Dec 29, 2026: "A global master output volume... that doesn't
  impact the actual levels and such, but can turn things down while streaming... a way to
  jump between levels instead of having to drag the volume"). It sits in the same place,
  behind the master and its meters, before the guard: the mix, the meters, bounces and
  exports are the same whatever it says.
  - A few levels of your own (to begin with 0, -10, -20 dB and off), each a button in the bar
    and a key, and one key that goes back and forth between the last two. Saving one is
    holding its button; a fader for anything between. Commands do the same.
  - It says so when it isn't at 0, so a quiet song isn't mistaken for a quiet mix. It belongs
    to this computer, not to the song, and changes over some 20 ms, without a click.
  - A program that records the computer's sound for a stream hears it turned down too. The
    stream's own bus (plan §2i) will have a choice.
  - **Exit test:** an export and every meter, bit for bit the same at any listening level; no
    click between two of them; kept after a restart.
- **Done (Dec 29, 2026).** Noise and a jump of 60 dB are silent 3.0 ms after they begin, and
  never past the ceiling before that, in blocks of 32, 256 and 1024; what's infinite or not a
  number is never heard at all, and the other tracks play on without a gap. The right track is
  named and muted each time (`tests/cpp/Guarding.cpp`). 300 random songs, up to 12 dB over full
  scale, and a mastered one come out the same to the bit (`crates/bl-engine/tests/ears.rs`).
  With 64 tracks the guards and the level take 1.2 to 1.4 µs of a block of 128: about 0.05% of a core.
  - *Decided:* the guard comes before the listening level, not after it: what it does is then
    the same however quietly you listen.
  - *Its ceilings:* +18 dBFS at the device, +60 dB in a strip. A plugin that gets loud but
    stays below that, or jumps from very quiet to as loud as music, can't be told from music.
  - *Speakers beside a microphone* are known by their devices' names, and what isn't known isn't
    guessed at. It needs trying on real laptops: the hand list of piece 5.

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
- **Clean up came with it** (AJ, Dec 29, 2026: "an easy way to clean up projects and their
  unused media", without needless storage, memory or processing; and to know where joins and
  bounces came from, so that sources can go with some sense).
- **Done (Dec 29, 2026).** 12,000 songs damaged by seed (8001 to 14000, 20001 to 26000), none
  crashed and none lost what could still be read: 5,176 opened as they were, 6,824 after a
  repair, 231 of those begun afresh from their sounds since no copy of the song was left.
  11,769 were whole again. 19,915 repairs, each taken back afterwards, with every recording as it
  was to the byte.
  - *It costs a healthy song* 0.6 ms at opening, with 1,000 sounds. What's unused, by 100
    Versions: 0.4 s on a thread of its own. 50 lost sounds among 5,000 files: 32 ms. What
    joins were made of holds no memory, with 50,000 of them noted.
  - *Found on the way, and fixed:* a file name planted as a link could have a save write
    outside the song; a list of sounds with one digit flipped was believed; an Alternate
    could pass for the song it came from.
  - *Set aside, each in the plan (§2, "Clean up"):* old Versions playing a stand-in for a
    source that's gone, and several songs cleaned up at once.
  - Decisions: ADR-0020.

### 4. "No sound" and "Why can't I hear this?"
- **Delivers:** one place that walks from the device to the speaker with a test tone, finds
  what's wrong and mends it with a tap. On any track, "Why can't I hear this?" names the
  reason (a solo elsewhere, a mute, a fader, a stack that's off, a clip that's muted, no
  input) with the fix. "Standard view" puts the window back, never the song.
- **Exit test:** for every reason a track can be silent in 300 random songs, it names the right
  one, and its fix makes it heard.
- **Where it starts:** `bl-play/src/ways.rs` knows who is heard and what a mute silences.
- **Done (Dec 30, 2026).** 18 reasons. In the 300 random songs every one of the 2,226 silent tracks
  was named right and heard again once mended, and no reason was given for the 774 that could be
  heard; in 300 others 2,189 and 811. The judge plays the song with and without the track and
  knows none of the rules (`crates/bl-engine/tests/silence.rs`; 900 new songs every night). In a
  song of 1,024 tracks one track is answered in 8 ms, a whole silent song in 87 ms.
  - *Not judged by ear:* instruments, live inputs and installed plugins, which that engine
    doesn't play. Their reasons are tested as rules; a plugin is only ever "maybe".
  - *Came with it* (AJ, Dec 30, 2026): Cmd/Ctrl+D duplicates the track without its clips, and a hunt
    that runs by itself every night: hands doing anything in the window, memory never given
    back, code nothing uses (`docs/testing.md`).
  - *It found, and they're fixed:* tracks with the same name couldn't be moved by their own
    faders; `recording.discard` typed while recording deleted that very take; an unfinished
    recording was asked about for ever; a very low window broke the song's menu.

### 5. Told before it's too late
- **Delivers:** minutes of recording left on the disk; "nothing is coming in" after two
  seconds; the microphone's permission asked for with why, on Mac and Windows; a take that
  clipped or has a gap says so; what a device does on being unplugged, plugged in again,
  taken over, or set to another rate; sleep and a closed lid; a drive pulled out.
- **Exit test:** each caused on purpose, with a made-up device in CI and by hand on the three
  systems, from a list AJ can go through.
- **Where it starts:** `tests/cpp/Taking.cpp`, `tests/cpp/Device.cpp`.
- **Done with a made-up interface (Dec 30, 2026); by hand is AJ's:** `alpha-by-hand.md`, twelve rows on
  each of three systems. Caused on purpose, on every system CI builds for: unplugged in a take and
  under a playing song, with and without word from the system; back again; taken over; another
  rate, twice; stuck; asleep; nothing coming in; too loud; a dropout; a drive pulled out. After each
  the take is kept, the next one works, and you hear yourself as before.
  - *What's said* is `bl_record::watch`, *which device* is `bl_record::device`; both pure. The shell
    looks at the device when something changed or is missed, and at the disk every two seconds
    while recording, every twenty otherwise, on a thread of its own.
  - *It costs* 0.02 us a tick when all is well, and 1.4 us ten times a second for the words.
  - *Changed on the way:* a device that stops answering is started again and the song goes on;
    before, it stopped. A silence of three seconds remains until it's noticed.
  - *Only by hand:* the Mac's question for the microphone, both settings pages, real sleep, real
    drivers. *Not built:* a take that goes on to another disk when its drive is pulled.

### 6. Plugins that misbehave
- **Delivers:** after a crash the song opens with the plugin that did it switched off, and
  offers it back; one that hangs is named, to wait for or switch off; windows that ask for a
  licence come to the front; **a safe start** (Shift, or offered after two failed ones): no
  plugins, the standard device and window.
- **Exit test:** a plugin made to crash, hang and lie, at each moment it can: the song is
  whole and playing again within one restart.
- **Where it starts:** `CrashReporter`, `ThirdParty.cpp`, the scan in a process of its own.
- **Done with a made-up plugin (Dec 30, 2026); with real ones it's AJ's:** `alpha-by-hand.md`, the second
  table. On Linux; the same tests run on macOS and Windows in CI. Made to crash, to give up (abort) and to hang at each of seven moments: loading, getting its
  settings, getting ready, playing, being asked for its settings, its window opening, being closed.
  Also a crash on a thread of its own, Backline ended by force while it hung, and lies about its delay, its
  tail and its sound. Each time the next start had the song whole with what was done last, and playing
  without the plugin within half a second (budget 5 s); given back, it had its settings.
  - *Who's to blame* is `bl_library::blame`, pure: the plugin the crashed thread was in, else the one
    nearest the top of the stack, else (ended by force) the one the window's thread was in. Never a guess.
  - *It costs* 0.15 us for each plugin and block (debug build), without a lock or an allocation.
  - *Found on the way:* installed plugins had no windows at all. Tracktion asks the app for one and nobody
    answered. Now they have.
  - *Changed:* an edit is in an autosave five seconds later instead of two minutes (6 ms for 64 tracks).
  - *Not covered:* a crash from a full stack on the audio thread leaves no name (after two such starts
    the safe start is offered). A plugin that says it's more than ten seconds late is taken as ten, so
    the song begins that much later. Everything still runs in our own process.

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
  with AJ; then the first of it. Likely on it: MP3 and FLAC, your own keys, finding
  missing plugins, groups, the demo song, a first-run tour that ends with a sound made.
- **And what we don't know we don't know** (AJ, Dec 30, 2026): one more walk, as somebody who mixes
  and masters for a living in Pro Tools or LUNA with outboard gear. What they rely on, what each
  thing is for in plain words, and whether it's built, planned or missing, in a table AJ can read
  (`docs/studio.md`). By a word search only, so far: hardware inserts, reamping, Dante, stems,
  comping, clip gain and Atmos are in the plan (§2n, §2ab); moving a recorded drummer's hits
  onto the beat isn't found. Nothing on it is built here but what a tester would miss.
- **Exit test:** the walks again, with nobody stuck.

### 8i. Hear it as others will, and crushed underneath
- **Delivers:** `mixers.md`, rows 2 and 4.
  - *As others will:* mono, a small speaker and one ear, a button and a key each, behind the mix
    in the same place as LISTEN (2). It belongs to this computer, not to the song, and says so
    while it's on. `master.mono` changes the song and stays for who wants that; the button
    people reach for is this one.
  - *Crushed underneath:* a parallel compressor among the ready-made returns
    (`bl-commands/src/strips.rs`), sent to from any track or several, in one step to undo.
- **Exit test:** an export and every meter, bit for bit the same with each of the three on; no
  click going in or out; mono is the sum, to the sample. The parallel return lines up with what
  it's under: with its compressor doing nothing the two add up to the same sound, louder, and
  nothing is hollowed out.
- **Budget:** nothing asked for on the audio thread; under 0.1% of a core, and none when off.

### 8a. Several at once, and right-click
- **Delivers:** `M6b-ux.md`, "Wanted: several at once": tracks and clips selected together,
  a stack made from them, colours for tracks, Cmd/Ctrl+D for tracks, and menus with everything
  your hand looks for. It stands alone, any time after 1.
- **Exit test:** each thing in both menus, on one and on fifty, is one step to undo and also
  a command; a song from before opens with the colours it had.

### 8j. Your own strips
- **Delivers:** `mixers.md`, row 1: up to eight big knobs with names of your own, each moving one
  or several settings of any plugins on the track, each with its own range and direction. Made
  by hand, saved with a saved strip, put on any track. After 8a, so that a turn moves the same
  knob on every selected track.
- **The first step of plan §2w, not a second system:** the same file and rules as its quick
  controls, which are one plugin's. Its editor, the desk and the views stay in M7.
- **First, an ADR** (§2w asks for it): how a setting is known again in another version or format of
  its plugin. And question 9 above.
- **Exit test:** "Bite" and "Boom" over three plugins, one of them installed, made without
  reading a list of settings; the same on another track, in another song and after a restart;
  each turn one step to undo, also on fifty tracks; a knob recorded as automation plays back what
  was heard. A plugin that's missing or has changed marks its part of a knob, and the rest works.
- **Budget:** a turn that moves eight settings on fifty tracks stays under 4 ms a frame.

### 8b. Recording at a glance, and a tuner
- **Delivers:** `M6b-ux.md`, "Wanted: a tuner": count-in, rolls, looped takes and punches set
  up and seen in one place, punches you can open up, and a tuner one tap away.
- **Exit test:** the takes and punches of M6 piece 5, to the sample, with every mix of count-in,
  rolls, cycle and punch; the tuner within 1 cent on recorded strings and voices, 27 Hz to 2 kHz.

### 8k. Keep what I just played, for sound too (done, Dec 31, 2026)
- **From AJ** (Dec 30, 2026): lost recordings are mostly human error, "like not recording a take
  when I should have".
- **Delivers:** while a track is armed, what comes in is kept for the last few minutes, whether or
  not Record was pressed. One button and one command, the same as for MIDI (`capture`), make a
  take of it, in its place in the song if the song was playing. How far back is a setting, with
  what it costs shown; it's in memory only, never on the disk until it's asked for, and gone
  when the track is disarmed. Armed but not recording while the song plays is said, once.
- **Exit test:** five minutes played with Record never pressed come back to the sample, on every
  armed track; nothing is left on the disk or in memory when it isn't wanted.
- **Budget:** nothing asked for on the audio thread; two inputs for five minutes stay under 60 MB
  (16-bit would be half: decide by what it does to a quiet take).
- **As built:** all 24 bits, packed without loss (`bl-record/src/pack.rs`): 50.7 MB for a guitar and a voice,
  86 at the very most, and never over an eighth of the computer's memory: then it goes less far back. Five
  minutes unless you choose otherwise (`capture.keep`, Settings). A stretch played with the song goes back
  to its place; one played with the song standing still goes to the edit cursor, trimmed of its quiet.
  Capture again gives the one before. Came with it, from AJ the same day: notes typed or played on
  screen are recorded, takes are drawn as they're made, and an instrument is changed from its slot.

### 8l. Hear yourself sooner, also on an older computer
- **From AJ** (Dec 30, 2026): "latency issues on older machines".
- **Delivers:** how late you hear yourself, in milliseconds, beside the armed track, measured where
  it can be. Low latency mode (Alt+L, built) also goes past delaying plugins on the other tracks
  and the master (plan, M7, brought forward). A small buffer for the armed track with a large one
  for everything that only plays, if measuring says the engine can; otherwise "Make room" freezes
  what's heavy for the length of the take and gives it back after. Backline looks for the smallest
  buffer that holds on this computer, and says what's in the way.
- **Exit test:** a song that stutters at 64 samples on the slow test computer records at 64 with
  no gap for ten minutes; what's exported afterwards is the same, bit for bit.

### 8m. A headphone mix of its own
- **From AJ** (Dec 30, 2026). The simple half of M8's headphone mixes (plan, "Headphone mixes").
- **Delivers:** one mix for whoever sings, to outputs of its own: more me, less band, its own click
  and reverb; begun as a copy of the main mix. Several, and talkback, stay in M8.
- **Exit test:** no move in one mix changes the other or an export, bit for bit; it's no later
  than the main one.

### 8n. A song that stays light
- **From AJ** (Dec 30, 2026): "session bloat". Clean Up (3) frees one song's unused sounds.
- **Delivers:** several songs cleaned up at once (plan §2, "Clean up"); every file and Version by
  size, so the big ones are seen; and what else makes a song heavy, in one list with a tap each:
  tracks with nothing on them, plugins that are off or do nothing, long takes used for a few bars.
  Nothing goes by itself.
- **Exit test:** a song a year old by seed, 300 tracks and 5,000 files: the list in under a
  second, and the song sounds the same, bit for bit, after all of it is done.

### 8o. Two interfaces at once
- **From AJ** (Dec 30, 2026): an Apollo Solo for most things and a HeadRush beside it, "I cant be the
  only one who'd want it". Plan §2n, "Several interfaces at once".
- **Delivers:** a second interface's inputs in the same list, recorded along with the first one's
  and kept in time with them; then its outputs too, as a send and return for pedals (needs the
  hardware insert and its Ping, from M8).
- **Exit test:** as in §2n. The first half stands alone; the second can wait for M8.

### 8p. One-key commands, and your own keys
- **Delivers:** AJ's set (Dec 30, 2026: "one key commands like PT"), as a keymap beside the three there are:

  | Key | Does | What the Backline keymap has on it today |
  |---|---|---|
  | `<` `>` (comma, period; no Shift needed) | moves the playhead back and on, as in Logic | grid coarser, finer |
  | `I` `O` | zoom in, out (along the song) | nothing |
  | Shift+`I` `O` | taller, shorter tracks | nothing (Cmd/Ctrl+Down, Up do it) |
  | `D` | duplicate | the same |
  | `R` | record | the same |
  | `S` | save | solo |
  | `T` | split | next tool |
  | `Z` `X` `C` | paste, cut, copy | zoom to selection, split, cycle |
  | Space | play, pause | play, stop |
  | Cmd/Ctrl+`K` | musical typing, open and closed (AJ, Dec 30, 2026: not plain `K`, which is a note there) | nothing |

  **The rule behind it** (AJ, Dec 30, 2026: "base functions and like escalators"): the plain letter does the
  everyday thing; Shift, Alt/Option and Cmd/Ctrl are for a variation of it, or for something with bigger
  consequences. Bounce and bounce in place always need one, so a stray key can't set them off. A test
  holds every keymap we ship to that; your own keys may break it, after a word about it.

  AJ will have more later. What loses its key (solo, cycle, tools, grid, zoom to selection) gets another.
- **And changing them by eye:** a keyboard drawn on screen with what each key does; press or tap a key to
  see it, drag a command onto it or choose one from a search. A key that's taken says by what, and offers
  to swap. One key back to normal, or all; undo; your keys are a file to take along or share.
- **While something borrows the letters** (musical typing, or whatever else comes; AJ, Dec 30, 2026: "obvious
  augments"), every one-key command stays in reach with one modifier added, the same for all of them:
  `S` saves, the modifier with `S` saves while you play. Proposed: Alt/Option, since Cmd/Ctrl+`Z` is undo
  and Shift is the variation; what's on Alt with a letter today (`D`, `F`, `K`, `L`) moves. The keyboard on
  screen and the strip of key caps show what each key does right now. Cmd/Ctrl+`K` closes it.
- **Where it starts:** `bl-edit/src/keys.rs` (keymaps are fixed tables today; save, musical typing and the
  playhead's nudge have to be actions there), `App::shortcuts`, the cheat sheet (`?`).
- **What it's measured by:** every tool AJ needs, reached quickly and easily by a key.
- **Exit test:** an evening's work, from an empty song to a bounce, is done by keys alone: a list of every
  tool in it with its key, none missing; every key of the set does its job in the app; any command put on any free key, by mouse,
  by touch and as a typed command, works at once and after a restart; no command is lost without a word;
  with musical typing open every command of the set still works with the modifier, and no note sticks;
  a damaged or hostile keys file leaves the last good one; typing in a text field never sets one off.

### 8q. Where the song starts and ends
- **From AJ** (Dec 31, 2026): "move the start of the song back and the end, like Logic, which defines the
  usable and hearable space".
- **Delivers:** a start and an end marker on the ruler, dragged by mouse or finger, on the grid, or set by
  command (`song.start`, `song.end`). The start goes back before bar 1 (bars 0, -1 …) for a pickup or an
  intro, and nothing already there moves: bar 1 stays bar 1. Play from the start, Return, playing on
  past the end, bounces, stems and shared files keep to what's between them; a long tail rings out if
  you want it. What's outside stays in the song, dimmed and not heard. The end follows the last clip
  until somebody moves it.
  They also bound the view (AJ, same day): zooming out and scrolling stop at the markers with a little
  room on either side, so "fit the song" means the song; a marker dragged outward makes more room.
- **Mind:** places in the song are counted from 0 everywhere and are never negative, in the model, the
  engine and in files. Either 0 becomes the marker's place and bar 1 an offset, or places may be negative;
  an ADR first, with old songs, the tempo map, video and takes in it.
- **Exit test:** a song given four bars in front sounds the same from bar 1 on, bit for bit; a bounce holds
  exactly what's between the markers; undo; an older Backline says why it can't open it instead of
  playing it wrong; two people moving a marker at once end up with one.

### 8r. Telling plugins apart, and loading only what's needed
- **From AJ** (Dec 31, 2026). Both are written down in the plan, §2ac. The icons and colours are small and
  come with whatever touches the menus next. Loading starts by measuring a heavy song with real plugins.
- **Exit test:** every plugin in every list has its kind, by icon and word; a song with 100 plugins opens
  in half the time and memory it takes today with half its tracks frozen, and every plugin's settings are
  the same byte for byte after opening, saving and thawing.

### 8s. From AJ's hands on it (Dec 31, 2026; not yet placed in the order)
AJ's words, sorted. Each needs its test first.

**Broken**
- The window starts jumping and creeping up and to the left as the mouse moves in and out of it and things are
  clicked.
- The window resizes only from the corners "sometimes": not dependably from the left, the bottom or other edges.
  (Both: ask which computer. The edges of our own are only used under WSLg, `bin/backline-ui.rs`, `mod frame`.)

**Missing**
- Delete takes. There is no command for it (`bl-commands/src/comping.rs` has list, promote, rename, colour).
- Delete tracks: "in general". `track.delete` and the menu's "Delete Track" are there, so AJ doesn't find it
  or it doesn't work for them: right-click the header, the Delete key, several at once (with 8a). Reproduce first.
- Select several tracks and size them vertically together (with 8a).
- Click a meter to reset what it holds (peak, clip), as in Logic and Pro Tools.
- "Still no" playhead nudge on `,` and `.` (the `<` `>` keys, no Shift). Planned in 8p; AJ expected it already,
  so it shouldn't wait for the rest of 8p.
- Clip gain, fades and the like redraw the waveform while dragging, as Pro Tools does.

**Look**
- The main fuchsia/purple is "a little aggressive". "I'd like to use the current level as a highlight" (read as:
  today's strength only for highlights), tone it down elsewhere, and make the default theme more professional.
- Controls take the track's colour by default. This reverses "off until it's switched on" (decision 1).

**Keeping a big song tidy**
- Tools to sort and group automation lanes and takes, group stacks and the like, across the editor, timeline,
  mixer and tracks, "to reduce visual clutter and cognitive load". Design with pictures first.

**More from AJ, same day: cleaning up the whole window**
- Deleting tracks, takes and the like is easy to find, and choosing several is intuitive. At the very least
  Delete is in the right-click menu (and on a long press, for touch: nothing is right-click only).
- More visual cleanup and organising. The important things are one click or tap away.
- System and debug information is gathered into one grouped pop-over, or something like it.
- Borrow from the best design systems in any field, not only music and media: whatever presents it better for
  people today on desktop, phone and the responsive web.
- Menus are fine if uncluttered. Balance them against one- or two-tap controls.
- Mind the screen space and the cognitive load, for newcomers and pros alike.
- To start from: an inventory of everything on screen (keep in view, one tap away, in a menu, gone), then
  pictures for AJ before any code. Touches 8a and 8c.

**More from AJ, later the same day: sub-colours, and one look at everything about time and versions**
- Automation and take lanes can take sub-colours of their own, as part of keeping things organised.
- History, arrangement, Versions and all that goes with them need a deep UX pass, and real GUIs to start
  using and testing. It may not all fit in the alpha, but it's to be thought about on the way there, toward
  one set of GUI ideals and building blocks shared by all of it.
- To start from: walk what's there (the History lane, Compare, Bring over, sections, takes, the Versions
  list), say what each lacks, and draw them as one family before building more. What goes in the alpha is
  AJ's call, from those pictures.

### 8c. The bar at the top, your way
- **Delivers:** `M6b-ux.md`, "Wanted: the bar at the top": its parts in your order, hidden or
  shown, by hand; kept in the look's file. After 2 and 8b, whose parts go on it.
- **Exit test:** any order at any width loses nothing (it's under "More"); Play and Record stay;
  an older look's file leaves the bar alone.

### 8d. Windows of their own
- **Delivers:** `M6b-ux.md`, "Wanted: windows of their own": the mixer, the piano roll, the
  tracks and the browser each pulled out into a window that isn't tied to the main one.
- **Exit test:** mixer on one screen and tracks on another while the song plays, one selection
  and one undo; places kept after a restart, also with a screen gone; no edit or key is lost
  between them.
- **Budget:** two windows in view stay under 4 ms a frame each; a hidden one draws nothing.

### 8e. Backwards, and a choice of stretching
- **Delivers:** `M6b-ux.md`, "Wanted: backwards": Reverse, twice and half as fast in a clip's
  right-click, and how it's stretched: like tape, keeping the pitch, for drums, for voices.
  After 8a, whose menus it goes in. The formant plugin is 8f.
- **Exit test:** reversed twice is the same, sample for sample; like tape is exactly the
  resampled recording; a voice moved by an octave keeps its formants within a semitone; a song
  from before sounds the same, bit for bit.

### 8f. A formant plugin
- **Delivers:** `M6b-ux.md`, "Wanted: backwards", its last point: formants without the pitch,
  pitch without the formants, and a mix, live on any track.
- **First, a spike:** the delay and the cost of Rubber Band's live shifter against a small one of
  our own in `bl-dsp`, on a voice. AJ listens to both and picks; the choice goes in an ADR.
- **Exit test:** a voice's formants land within a semitone of what's asked while its pitch stays
  within 5 cents, and the other way round; at zero it's the same sound, only later; its delay
  is reported and made up for on playback; the hostile sounds every plugin of ours is given.
- **Budget:** under 1% of a core for a stereo track; nothing asked for on the audio thread. The
  delay's limit is set by the spike, and low latency mode says what it does with it.

### 8g. A clip's key, and changing it
- **Delivers:** `M6b-ux.md`, "Wanted: a clip knows its key": the key it hears, shown on the clip,
  and Change key, which moves notes to their place in the new scale. MIDI and one voice at a
  time; recorded chords come after the alpha, and offer the straight shift until then. After 8e, whose
  Voice setting it uses.
- **Exit test:** the right key, or its relative, on nine of ten labelled clips of our own, and
  "not sure" rather than wrong on noise and drums; A minor to C major and back is the same MIDI,
  note for note; a sung scale lands within 10 cents of the new one.

### 8h. Everything done to a clip
- **Delivers:** `M6b-ux.md`, "Wanted: everything done to a clip": the Inspector lists it, changes
  it and puts it back, for one clip or many. After 8a. Best before 8e and 8g, which add their
  lines to it.
- **Exit test:** every change a clip can have is in the list (a test fails when a new one isn't);
  each put back by itself, and all of them, sounds as recorded, sample for sample; on fifty
  clips it's one step to undo.
- **Budget:** a frame with a clip selected stays under 4 ms.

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
