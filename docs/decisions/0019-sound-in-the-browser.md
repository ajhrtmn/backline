# ADR-0019: Sound in the browser: the engine inside the audio thread, by messages

- Status: proposed; the numbers are in, it waits for AJ's yes
- Date: 2026-12-27

## Context

M6b makes the web page a studio, on our own engine (ADR-0018). A page gives
sound one thread with a deadline of a few milliseconds, no files and no waiting.
There are two ways to get a song into it:

- **Messages.** The engine lives whole inside that thread, with its own memory.
  A worker reads the tracks from the browser's file store and posts pieces of
  them. Works from any web host.
- **Shared memory.** The worker writes where the thread reads. The page must be
  served with two headers GitHub Pages can't send, so a service worker adds
  them.

The spike (`spikes/web-audio`, live at https://ajhrtmn.github.io/backline/)
plays 16 stereo tracks at 48 kHz from storage, a compressor on each, two
instruments and a limiter.

| Dec 27, 2026 | Chrome 159, AJ's PC | Firefox 162, AJ's PC | Safari 27.2, AJ's iPhone |
|---|---|---|---|
| Ten minutes | 0 dropouts | 0 dropouts | 1 dropout (57 ms), just after the page was left |
| Load | 6% | 7% | 12% |
| Smallest buffer, steady for 8 s | 10 ms | not told; 10 to 20 ms between blocks | 2.7 ms |
| Delay out, as the browser says | 40 to 48 ms | 37 to 42 ms | 10.7 ms |
| First answer after the tap (30 s allowed) | 9.9 s | not timed | not timed |
| Page hidden | plays on | not tried | plays on, 147 s of it seen, and 10 s while recording |
| Round trip, speaker to microphone | not tried | not tried | 126.8 ms, five times the same |
| A take | pretend microphone: no sample lost; left in the middle, 4.9 s of about 5 still there | not tried | 45.5 s recorded, 45.5 kept, the microphone heard on through 25 s away from the page; one never stopped, then the page reloaded: 151 s still there |
| MIDI | yes | yes | none |
| Room for files | 10 GB | 10 GB | 38 GB; 1 GB in a private tab |
| Private window | files work | files work | no files: the song stays in memory |

Chrome's ten minutes ran beside our C++ tests for the first half, and in a
hidden window for the last four. **Not measured: Android and Chromebook.** The
page is 451 KB (1 MB allowed).

Shared memory in Chrome: half a minute, no dropouts, load 3%. The browser's
clock in that thread tells whole milliseconds, so 3 against 6 is a hint, not a
result. The engine with no deadline takes 5% either way.

## Decision

**Messages.** The engine sits whole inside the page's audio thread, and a
worker keeps it 3 seconds ahead. It held for ten minutes in both browsers on
the PC and on the iPhone, never waited for storage, and needs nothing from the host.

**We change to shared memory if** a device we want to serve drops sound this
way at a 40 ms buffer and doesn't by shared memory. The page has both, so it
takes one try on that device. First on the list: a Chromebook and a cheap
Android phone.

## Consequences

- Any web host will do, and no service worker is needed for sound.
- **Near silence costs four times as much on a PC** (205 ms for a second of the
  song, not 52; the iPhone doesn't mind). WebAssembly can't round tiny numbers
  to zero as the desktop does. Our engine does it itself, in every loop that
  feeds back, and a budget test covers a song that fades out.
- SIMD gains nothing as our code is written now. It's there when we write for it.
- What a player hears late on a PC is mostly the browser (40 ms), not our
  buffer. Live playing through the page is for phones, or for the desktop app.
- An iPhone starts sound only inside a tap, each new one again: the studio
  makes one sound output and keeps it. It refuses the microphone while the page
  says it only plays (`audioSession`): say "play-and-record" before asking.
- Leaving the page costs an iPhone a moment of sound (57 ms, once in five
  times). A take has to count what it lost there.
- 127 ms from speaker to microphone is too long to hear yourself through the
  page. A take is moved back by what was measured; whether that stays the same
  from day to day is for piece 8 to find out.
- Only one tab can hold a song's files. With the page open twice, the iPhone's
  second tab was most likely refused for that ("InvalidStateError") and played
  from memory. The studio says the song is open in another tab.
- Stop ends a take too. AJ pressed the big Stop twice and the spike recorded on.
- Where there's no file store the song stays in memory, and the page says it
  goes when the tab closes.
- `clock.rs`, `loopback.rs` and `test/drive.mjs` are worth keeping for piece 7.
