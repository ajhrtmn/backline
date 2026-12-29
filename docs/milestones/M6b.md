# M6b — Backline Web: a free studio in the browser

Status: **waiting for the desktop alpha** (AJ, Dec 29, 2026; plan §4), pieces 1 to 3 done and
piece 4 begun; no date, so decision 4's January 22 is off. Planned Dec 27, 2026; AJ answered all seven questions below the same day. The look
behind it: `docs/milestones/M6b-ux.md`. Why and for whom: plan §2z. The engine:
ADR-0018.

## Exit tests (plan §2z)

| Test | Proven in |
|---|---|
| On a Chromebook, a new user records two takes over a beat they made, comps, mixes and exports, with no account | pieces 8 to 11, whole in 14 |
| That song opens on the desktop, and its mix nulls below -90 dB for what both can play | piece 10 |
| 16 audio tracks play for 10 minutes on a Chromebook without a dropout | pieces 1 and 7 |

## Decisions (AJ, Dec 27, 2026: 1 and 2 in their own words, 3 to 7 as recommended)

| # | Question | Decided |
|---|---|---|
| 1 | **Which devices can you put a page on?** The exit tests need a Chromebook; the plan also names an iPhone and a cheap Android phone | **AJ, Dec 27, 2026: an iPhone and this PC.** Android and Chromebook results stay open, and so does every exit test that names a Chromebook, until one has been tried: a slow PC doesn't count as one |
| 2 | **May a page go public now, on GitHub Pages?** Phones give sound and microphone only to pages served over HTTPS, so the spike can't reach yours otherwise. The repo is public already | **AJ, Dec 27, 2026: yes.** Piece 1 puts up one page, marked as a test and linked from nowhere. It may be a playground people can try, not only a measuring page (AJ, same day). The studio itself stays offline until piece 12, when AJ says so |
| 3 | **Shall we write our own EQ, reverb, delay, chorus, phaser and pitch?** They're Tracktion's now, so the web has none | Yes, once, for both. The EQ must sound the same as today's. The others get our own sound; songs made before keep the old one on the desktop, until you've listened and said ours may take over |
| 4 | **What counts as open for BandLab's people, and do we aim for January 22?** M6's 20 pieces took six days, so it's within reach, but phones depend on question 1 | Aim for it, promise nothing. Open means pieces 1 to 12: record, comp, mix, make a beat and export, on a computer and by touch |
| 5 | **The song viewer: in M6b, or after?** The plan has it in M6b. It's a large piece, and nobody leaving BandLab waits for it | After the opening, as piece 13, still in M6b |
| 6 | **May the older page go?** `classic.html` and its Dev view (built and planned parts side by side) is a second copy of the core to build and serve | Yes, in piece 7. If you still use the Dev view for reviewing, say so and it stays out of the public page only |
| 7 | **Would you look at BandLab yourself for 15 minutes?** Its pages refuse us. What do you, or people you teach, use there that isn't in the table in `M6b-ux.md`? What does "Download Stems" give: WAV, all from 0:00, effects printed? | Yes, before January 22, and keep one downloaded song: it's the test for piece 10 |

For AJ to do: 7, before January 22.

## Decided here

| What | Why |
|---|---|
| The engine lives whole inside the page's audio thread, with its own memory. The page sends it changes and sound as messages. No shared memory | Works from any web host, with no special headers. The spike found it fast enough (ADR-0019); the way back is shared memory with a service worker that adds the headers |
| Sound is read from storage while it plays, a few seconds ahead | All of it at once is 920 MB for 16 tracks of 5 minutes |
| The engine is built and judged on the desktop first, against Tracktion, with no browser near it | Piece 9 of M6 left a maker of random songs that judges exactly this. A fault is found in seconds, not by ear in a page |
| One set of rules for what's played: it moves out of the C++ bridge | Two would drift apart |
| No code from openDAW or other AGPL work | App stores later (ADR-0018) |
| Stretched clips use our light stretcher in the page (ADR-0012). A song from the desktop brings its good copies along; one from the page gets them when it opens on the desktop | A stretched clip made in the page may sound rougher there. The exit test's "what both can play" leaves these out |
| Installed plugins and Airwindows play from a frozen copy in the page, and the strip says so | They can't run there. Airwindows is MIT and could be built for the web later |
| Nobody is counted, and the page loads nothing from other sites | Plan §0 |

## What's already there (checked in the code)

| Area | Have | Missing |
|---|---|---|
| Song and commands | All of it, running in the page | Starting, opening and saving songs there |
| What's played | Made for C++ in `bl-bridge` | A crate both engines read |
| Engine | Effects, instruments, MIDI FX, blend, meters, modulators and automation curves in `bl-dsp`, safe on the audio thread | Mixing tracks, reading clips, fades, stacks, sends, delay compensation: Tracktion does those |
| Effects | 5 in Rust | 6 (decision 3) |
| Recording | Passes, punch, journal and a WAV that can always be read (`bl-record`, over a `Store`) | A store and a microphone in the browser |
| Files | Reading, converting, waveforms, stretched copies | The same without folders and threads |
| Export | WAV mix | Stems, on either; saving from a page |
| Steps | Piano roll, drum pads | The step sequencer, everywhere |
| Touch | Everything by a plain tap (BL-TCH-01), folding bars | 44 points, long press, one view at a time |

Measured for this plan (AJ's PC, WSL, release, quiet), for a second of stereo:
compressor 0.8 ms, limiter 2.4 ms, multiband 2.8 ms; sixteen notes of Synth 8.4 ms, of
Keys 16.3 ms. Nothing has been measured in a browser yet: that's piece 1. The page is
17.5 MB, 5.3 MB compressed.

## Build order

One chat each. Every piece also: writes its commands and explainers, adds them to the
fuzzers, updates its docs. Budgets marked * are aims until piece 1 has measured real
devices; it may change them, and says so here.

| # | Piece | Needs | Model, effort |
|---|---|---|---|
| 1 | Spike: sound in the browser (ADR-0019), done | — | Opus 5.6, high |
| 2 | What's played, out of the bridge, done | — | Opus 5.6, high |
| 3 | Our engine: clips and the mixer, done | 2 | Opus 5.6, high |
| 4 | Our engine: automation, tempo and instruments | 3 | Opus 5.6, high |
| 5 | Our own EQ, reverb, delay, chorus, phaser and pitch | — | Opus 5.6, high |
| 6 | Songs kept in the browser | — | Opus 5.6, high |
| 7 | The page plays | 1, 4, 6 | Opus 5.6, high |
| 8 | Recording in the page | 7 | Opus 5.6, high |
| 9 | The step sequencer | 7 | Opus 5.6, medium |
| 10 | Out and in: export, stems, the desktop | 5, 7 | Opus 5.6, medium |
| 11 | By touch | 7, 8, 9 | Opus 5.6, medium |
| 12 | Installed, offline, and open | 10, 11 | Opus 5.6, medium |
| 13 | The song viewer, local | 6 | Opus 5.6, high |
| 14 | Closing: UX pass, long fuzz, report | all | Opus 5.6, medium |

Pieces 2 to 6 don't need a phone or a browser, so they can go ahead while
Android and Chromebook results are missing.

### 1. Spike: sound in the browser
- **Delivers:** a page that measures the machine it's opened on, and ADR-0019 from what it finds. It plays 16 streamed tracks with a compressor each and two instruments, by the way decided above and by shared memory, counts late blocks, and shows its numbers as text to copy. It's also a small playground: play and stop, a fader and a mute for each track, and pads for the instruments, so there's something to try while it measures. The code is thrown away; the numbers stay.
- **Answers, for each device:** the smallest steady buffer; delay out and round trip, also over Bluetooth; what happens to sound and to a take when the screen locks or another app opens; MIDI; how much can be stored, and whether it's still there after a week unused; sound in a page added to the home screen.
- **Exit test:** ten minutes on Chrome and Firefox on AJ's PC and on their iPhone, with the late blocks written down; Android and Chromebook listed as not measured. The ADR names one way and what would make us change it.
- **Budget:** the page under 1 MB, a first answer within 30 seconds of the first tap.
- **Hostile:** the page hidden, asleep and woken; headphones pulled out; a device at 44.1 kHz; no microphone allowed; storage refused (a private window).
- **Built and closed (Dec 27, 2026).** The page is up at https://ajhrtmn.github.io/backline/, 451 KB, and holds nothing of the studio. The numbers and the choice are in ADR-0019: messages, not shared memory.
- **Ten minutes:** no dropout in Chrome or Firefox on AJ's PC; one on their iPhone (57 ms), just after the page was left. Round trip there: 126.8 ms. An ordinary tab keeps files, with room for 38 GB. A take there was whole, also while the page was away. *Open on the iPhone:* Bluetooth, the home screen, headphones pulled out, and storage after a week.
- **Hostile, tried on the PC:** hidden (Chrome), asleep and woken (both), sound at 44.1 kHz (the browser converts it; not on a device of that rate), microphone refused (Chrome), private windows (both). *Not tried:* headphones pulled out. Storage refused: seen on the iPhone.
- **Tests:** 14 in Rust and 4 of the page's own threads in Node.
- **Not measured:** Android and Chromebook.
- **The budgets marked \*:** a 5-minute WAV within 5 s stands: the iPhone makes and stores the test song (98 MB) in 0.4 s, and Chrome wrote 1,082 MB a second. Under 250 MB for a 16-track song stands: the engine with 5.5 s of every track takes 74. Play within 150 ms stands as an aim: the browser's own part is 11 ms on the iPhone and up to 48 on the PC. Those that name a Chromebook stay aims.

### 2. What's played, out of the bridge
- **Delivers:** `EngineSong`, its lanes, modulation and steps in a crate without C++ types; the bridge only translates. Nothing changes on screen or in sound.
- **Exit test:** every C++ and golden test passes unchanged, and the crate builds for the web.
- **Budget:** no edit reaches the engine more than 5% later than now (the bench "measure"), at 1,024 tracks.
- **Hostile and fuzz:** the "any run of edits" test in both forms: against the old answer before that one goes, then against a song built from nothing.
- **Built and closed (Dec 27, 2026).** `bl-play` works out what's played, from a song's snapshot to the steps between two songs. It knows no C++, file or engine; stretched copies come through a port (`bl_play::copies::Copies`) that `bl-project` fills in. `bl-bridge/src/song.rs` puts it in C++'s words, a row or its clips only when C++ asks.
- **Against the old code:** 40,804 songs after random edits, 16 of the 416 runs with recordings and stretched copies on disk, gave C++ the same answers to the letter: rows, clips, lanes, steps, and what goes in during a take.
- **An edit reaches the engine sooner,** at 1,024 tracks of ten clips and two plugins (AJ's PC, the middle of 25 or 9, new and old one after the other):

| Edit | Before | After |
|---|---|---|
| A fader | 17.8 ms | 11.1 ms |
| A clip moved | 16.4 ms | 9.2 ms |
| A plugin's setting | 16.8 ms | 12.5 ms |
| A plugin added | 22.7 ms | 21.6 ms |

  The old code's fader took from 14.9 to 18.4 ms in other runs. Again: `BL_MEASURE=1024 build-release/tests/cpp/BacklineTests --only "measure: "`, five minutes. The new sound graph after a clip or a plugin still takes Tracktion 4 s at that size, as before.
- **Tests:** 1,430 in Rust and 6,163 checks in C++; the C++ and golden tests are as they were (only the bench can be told how many tracks). New: `bl-play/tests/hostile.rs` (1,200 random songs, each against one worked out from nothing) and a budget in `tests/perf.rs`. The web build and its page test pass.

### 3. Our engine: clips and the mixer
- **Delivers:** a crate that plays a song into a buffer: clips with gain, fades, crossfades, loops and patches; faders, pans, mute, solo, stacks, busses, sends, sidechains, blend, inserts, delay compensation, the master. Sound comes through a port, so it doesn't know about files or browsers. A desktop command renders with it, for tests only.
- **Exit test:** 300 random songs null below -120 dB against Tracktion's render, as ADR-0018 asks of anything that may replace it.
- **Budget:** a render takes no longer than Tracktion's of the same song. No allocation, lock or panic in the audio path (debug builds trap it).
- **Hostile and fuzz:** sound that arrives late (silence and a count, never a wait), NaN in a file, 1,024 tracks, routes that change at every block, blocks from 1 to 4,096 frames.
- **Built and closed (Dec 27, 2026).** `bl-engine` plays what `bl-play` works out (its README says how). `backline render <song> <file.wav>` renders with it.
- **Exit test: met.** 350 random songs, 324 of them with a sound in them, are at most -126.4 dB apart. All 350 took Tracktion 198 s and ours 11. No song took ours longer, even leaving out the half second Tracktion waits before each.
- **What's in those songs:** up to five tracks, three stacks or folders and two busses, any routes, sends, keys, mutes and solos; clips cut, moved over each other, faded, looped, trimmed, drawn on, with gain lines; our seven plugins set by chance, blended, gain-matched, keyed, bypassed; fader lanes; the master's own. *Not in them:* the EQ, reverb, delay, chorus, phaser and pitch (Tracktion's until piece 5), instruments, tempo changes and other lanes (piece 4). Fifteen more have what chance seldom brings, such as keys from muted tracks, busses of busses and 36 busses.
- **Budget: met** (AJ's PC, the middle of three):

| Rendered | Tracktion, playing only | Ours, reading the files too |
|---|---|---|
| 64 tracks, 30 s | 2.59 s | 0.08 s |
| 64 tracks with a compressor and a limiter each, 10 s | 1.96 s | 0.99 s |
| 512 tracks, 10 s | 10.98 s | 0.09 s |

  Tracktion also waits half a second before each render, which isn't counted here. Both use half the cores; on one, ours is slower than Tracktion on four where plugins do most of the work (2.8 s for the second row).
- **Playing live** has room to spare, on one core, for each second of the song: 16 tracks 0.7 ms, 16 with a compressor each 13 ms, 1,024 tracks 25 to 38 ms, 1,024 silent ones 1 ms. An edit among 1,024 tracks is ready in 2 ms and put in between two blocks in under 0.1 ms.
- **Hostile:** all of the above, and routes that lead round in circles, files that can't be read, clips with absurd numbers (60,000 cases), a mix out of turn. Every request for memory on the audio path is a panic in a debug build, and says where.
- **Found on the way, and mended for the desktop too:** a stack as a key was silent (Tracktion leads only tracks to what listens); the multiband's filters made noise 100 dB down, now 148; resetting a plugin or a meter asked for memory on the audio thread; a DC filter cost 53 times as much once the sound had gone.
- **Tests:** 1,470 in Rust and 6,264 checks in C++. New: `tests/cpp/OurEngine.cpp` (random songs, odd corners, budgets), 26 in `bl-engine` with 4 budgets, and `bl-dsp`, `bl-meters`, `bl-play` and `bl-project` each have some for what moved or was mended. The nightly compares 300 new songs and plays 200 through the hostile tests.

### 4. Our engine: automation, tempo and instruments
- **Delivers:** lanes, modulators, tempo and meter changes, stretched copies, the metronome, instruments with MIDI FX, live notes, the cycle; edits while it plays, without a gap.
- **Exit test:** the same 300 songs with all of it, below -120 dB. The same edits while playing as `KeepsPlaying.cpp`, with no click and no stuck note.
- **Budget:** an edit is heard within 100 ms, as on the desktop (M6 piece 2). 16 tracks, each with a compressor and an EQ, take under 5% of one core on AJ's PC.
- **Hostile and fuzz:** the stuck-note hour (M4) on this engine; random transport and edits by seed.
- **Where it starts:** `songOf` in `tests/cpp/OurEngine.cpp`: add lanes, tempo and instruments there first, and see the songs part. Then `examples/nulls.rs` for a loop of seconds (`docs/testing.md` says how). Lanes on pans, mutes, sends and plugins, and modulators, already play (`bl_dsp::slot`, `GainStage`) but only fader lanes are compared with Tracktion.
- **Instruments** still run in the bridge (`bl-bridge/src/instrument.rs`). Move what isn't C++'s next to `bl-dsp/src/slot.rs`, as piece 3 did for inserts.
- **Edits:** `Maker` carries plugins, faders, delays and sound from one mix to the next. A clip that's edited under the playhead still jumps: `SeamPlugin.cpp` has the rule.
- **Traps:** Tracktion's beats are a hair late on purpose (`LATE_BY` in `bl-play/src/song.rs`). What a gate or a gain-match does depends on all it has heard: compare those only in songs played from the start.

### 5. Our own EQ, reverb, delay, chorus, phaser and pitch
- **Delivers:** the six in `bl-dsp`, written from published formulas, with today's names, ranges and defaults, modulated and gain-matched like the others; the desktop can use both.
- **Exit test:** the EQ nulls below -90 dB against today's over 1,000 random settings. The others match today's level within 0.5 dB, and AJ has listened to each against the old one with Compare by ear.
- **Budget:** each under 10 ms for a second of stereo (the budget every built-in has).
- **Hostile and fuzz:** the built-ins' own set: NaN, silence, jumps in every setting, all rates, tails that end.

### 6. Songs kept in the browser
- **Delivers:** as many songs as fit, listed on the start page; New, open, rename, copy, delete with a way back; dropping or choosing audio files; "Save a copy" as one file and opening it again; "Only in this browser" until there's a copy. The song from the old page is taken over. `bl-project`'s files and threads behind interfaces that the desktop and the page each fill in.
- **Exit test:** a song with 16 tracks of 5 minutes is saved, the tab is killed at 200 random moments, and it opens each time as it was at most 2 seconds before.
- **Budget:** 100 songs listed in 300 ms; a song opens in 1 s*; a 5-minute WAV is in within 5 s*, with the window still drawing.
- **Hostile:** storage full in the middle of a write; storage deleted by the browser; the same song in two tabs (the second only looks); a copy that's cut short, too big, or made to do harm (names with paths, a file that unpacks to 100 GB).

### 7. The page plays
- **Delivers:** play, stop, place, cycle, meters and the metronome; sounds and loops heard before use; musical typing and pads; MIDI keyboards where the browser has them. Play stands where it's always seen. A first visit opens the start page; the demo makes a sound. The older page goes (decision 6).
- **Exit test:** 16 tracks with inserts for 10 minutes without a dropout on AJ's PC and iPhone (a Chromebook when there is one), while the mixer is open and faders move.
- **Budget:** play is heard within 150 ms*; under 250 MB for that song*; a frame under 16 ms* on a Chromebook; no frames when stopped.
- **Hostile:** the first sound without a tap (browsers refuse it: say so, and start at the tap); another output in mid-song; an hour in the background; random transport with edits.

### 8. Recording in the page
- **Delivers:** arming, count-in, cycle, punch and takes as on the desktop, and comping them. A short test finds the machine's own delay, once per input and output. The browser's echo, noise and level "improvements" are off. Bluetooth is named when it's what makes things late.
- **Exit test:** a click played out and recorded back sits within 2 ms* of where it was played, on each device. Two takes are comped by finger.
- **Budget:** a tab killed in mid-take loses under 2 seconds; no sample is lost in 10 minutes.
- **Hostile:** microphone refused, taken away or used by another app; the screen locks; storage fills; the rate changes in mid-take.

### 9. The step sequencer
- **Delivers:** a grid for drums and notes, in the page and on the desktop at once: steps, lengths from 1 to 64, velocity by dragging, swing, a few patterns by hand to start from. What it makes is ordinary notes in an ordinary clip, so the piano roll opens it too.
- **Exit test:** a new user has a beat of 8 bars going within a minute of an empty song. Steps to notes and back is the same clip, for 10,000 random patterns.
- **Budget:** a step is heard at its next pass, and within 100 ms while playing; a frame under 4 ms with 64 steps by 16 rows on AJ's PC.
- **Hostile:** clips made elsewhere that don't fit a grid (shown as they are, never moved until you say); changes of meter in a pattern.

### 10. Out and in
- **Delivers:** the mix and stems as WAV, 16, 24 or 32 bits, all from 0:00, on both; the phone's own share sheet; a song opened on the desktop and back; "Bring in a folder of stems", which lines them up at 0:00, asks the tempo and says which are empty; a guide for people coming from BandLab.
- **Exit test:** a song made in the page nulls below -90 dB between the two. Its stems, added up with the master's plugins off, null against the mix. AJ's own BandLab stems come in, in time.
- **Budget:** three minutes of 16 tracks export within a minute on a Chromebook*, while the page still answers.
- **Hostile:** stems of other rates and lengths, a hundred of them, two with one name; an export left in the middle; nowhere to save.

### 11. By touch
- **Delivers:** one view at a time on a phone, with play and record at the thumb; the desktop's panes on a tablet; a long press opens each menu a right-click does; pinch zooms both ways; every control at least 44 points in the page, or with a bigger way to the same thing. The desktop window on a touch screen gets it too (plan §2v, end).
- **Exit test:** record, comp, cut, mix, make a beat and export with touch events only, at 375 and 820 points wide; then AJ does it on a real phone.
- **Budget:** a finger's move is drawn in the next frame; no layout is slower than the desktop's.
- **Hostile:** two hands at once, a palm, a call in mid-drag, turning the phone, the on-screen keyboard over a field.

### 12. Installed, offline, and open
- **Delivers:** the page added to a home screen or desktop; working without a network once loaded; a new version that waits until you're done; the "Get Backline" menu (plan §2f) from one file the release makes; a zip anyone can put on their own host. Then the page goes public, when AJ says so.
- **Exit test:** loaded once, then a song recorded, mixed and exported with the network off. The zip works from a plain folder on another host. CI checks every link in the menu.
- **Budget:** 4 MB compressed to the first screen (5.3 now), and under 5 s* on a Chromebook over 10 Mbit.
- **Hostile:** an update in the middle of a take; half an update; an old page with a song from a newer one (it opens to look at, and isn't harmed).

### 13. The song viewer, local
- **Delivers, exit test, budget and hostile cases:** plan §2, "The song viewer", without WordPress and other hosts, which are M8b.

### 14. Closing
- The UX pass against `docs/design/backline-rules.md`, this time with real devices; the three exit tests above, whole; a long nightly with the web engine in it; the report and AJ's list.

## Risks

| Risk | What we do |
|---|---|
| A Chromebook can't play 16 tracks this way | Piece 1 says so before anything is built on it. Then: shared memory; bigger buffers; tracks frozen as you go |
| iPhones stop sound or a take when the screen locks. Reports conflict: a WebKit bug on background sound was closed as fixed, with newer complaints from iOS 26 | Piece 1 tries it. The least we do: keep the screen on during a take, and lose nothing if it's cut short |
| Browsers delete what a page kept. Safari can after seven days of use without a visit; whether a page on the home screen is spared wasn't settled by what we read | "Only in this browser" until a copy is saved; ask for lasting storage; piece 1 looks after a week |
| Our engine doesn't null with Tracktion somewhere | Each is a finding: theirs (M6 piece 9 found four), ours, or a choice, and written down. -90 dB is the milestone's test; -120 is what lets it replace theirs |
| Two engines to keep alike | The 300 songs run on every push, both ways |
| It isn't open by January 22 | Nobody was promised it. Their stems stay free to download, so they can come later; MIDI doesn't, so the guide says to save that before the date |
