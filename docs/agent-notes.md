# Agent notes (live, shared between chats)

Short-lived notes between Claude chats working on Backline at the same time.
Read this at the start of a task. Add a section for your task while it runs;
when it ends, move anything lasting into the proper doc (`plan.md`,
`architecture.md`, `testing.md`, the milestone report) and delete your
section. Nothing here is a source of truth: the code and the docs are.

Format: `## <task> (<date>, chat: <short name>)`, then bullets: files you're
changing (so others stay out), traps found, results others can use.

## Who's working where

- Nobody. What comes next is in [`next.md`](next.md).
  Still waiting for AJ: the Logic loops licence, and fonts for Chinese and
  Arabic names.

## Finishing M1–M4 (Dec 21, 2026, chat: m4-lead; AJ: "finish all unfinished M4 and previous unfinished work")

In this order; tick each off here as it lands (move lasting notes out at the end):
1. ✓ Installed plugins' state and windows: ADR-0006, built (2467d5f).
2. ✓ MIDI FX in front of installed instruments (4d87db0).
3. ✓ M4 leftovers: clip mute and track on/off (§2m), folded stacks drawing their children's clips (§2p); plus AJ's clip colours (BL-MON-02 amended).
4. ✓ M3 leftovers, engine: sidechain (02467cf), freeze of tracks (f8d497e; stacks left), low-latency mode (9534071), render-ahead ADR-0007 (accepted, built later), gain reduction for master inserts and a new song starting with the master preset (1012050), preset effect sends (1e6151b). Also: plugins reorder everywhere (1012050).
5. ✓ M3 leftovers, stock plugins: Airwindows (`TRACKTION_AIR_WINDOWS`, MIT): 186 effects in the catalogue, insert menu and Plugins tab. Building it the first time needs `--parallel 2` on an 8 GB WSL (its three big sources ran WSL out of memory at 6).
6. ✓ M3 leftovers, editing and meters: clip normalize (5efbb6a), pre/post-fader metering (6dd35d4), later-clip-wins with 10 ms join crossfades, drawn in the edit window, with an engine null test. Left from §2p: crossfade handle drags, linked/unlinked ends, ghost outline while dragging, batch crossfades, crossfades on butting clips (needs media lengths), the 10 ms preference (M5). Clip gain lines now reach the engine (ClipGainPlugin).
7. ✓ (part) M3 leftovers, hardware and settings: the Settings window's audio page (7110f37), soft limits from a machine benchmark (bdd860e). Left for AJ's interface: the hardware insert with Ping, sends to hardware, the hardware page with channel names (§2n): they need spare ins and outs to verify.
8. ✓ M3 leftovers, teaching: modulators (ADR-0008) on the plugins Backline runs itself, and the "what is this doing?" explainers. Left: modulating Tracktion's effects, Airwindows and installed plugins (with automation, M8), macros, micro strips.
9. ✓ M1 gaps: metronome level -60..+6 dB (scaled click sounds), RF64 read in bl-project, the classic window's undo/redo/Versions through commands.
Needs AJ's hardware, not code: M1's device exit tests (an hour at 64 samples, a take in another DAW, a timed crash), real ASIO, real MIDI devices, M4 UX fix 9 (wheel). CLAP hosting waits on JUCE/Tracktion (or a wrapper; ask AJ).

## Performance comes first (AJ, Dec 22, 2026)

- The bar is Logic and Ableton: latency for recording and playback on par,
  also while editing, mixing and working with audio, MIDI and plugins. It
  must be usable as a professional tool, so a missed budget is a failure.
- Be careful with memory and processor time in the GUI, the audio engine, and
  between a move in the GUI and the sound.
- Refactoring code and data structures for this is wanted. So are async work
  and threads where they help; the audio thread never waits for another.
- Update only what changed (the rule is in `CLAUDE.md`, Design): change events,
  shared data, no checking again every frame. Put it in every handoff prompt.
- Before building anything, look for what exists: this repo first, then what
  we already depend on (Tracktion, JUCE, crates), then other open source
  tools that would get there better or faster. Say in the report what was
  looked at and why it was used or not. The licence must fit `deny.toml` or
  GPLv3, and go in `THIRD_PARTY.md`. (AJ, Dec 22, 2026.)
- Measure before and after, and write down misses too. No claim of being as
  good as another DAW without a measurement.

## Traps and lessons

In [`notes.md`](notes.md), by subject. Read only the subject you're working on.
