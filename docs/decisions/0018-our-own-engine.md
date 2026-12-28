# ADR-0018: Our own engine, piece by piece, before iOS and Android

- Status: accepted (AJ, Dec 26, 2026: "lets assume it, I'm fine with the thin
  c++")
- Date: 2026-12-26

## Context

AJ, Dec 26, 2026: "maybe we do our own replacement before we do ios and such",
"consider the options and what is ultimately optimal for everything I want",
and "I'm fine with our own solutions if it's feasible and makes sense and can
increase performance"; later that day: "I wouldn't mind moving everything to
rust eventually as feasible". Wanted: free and open source, fast on small machines,
as many machines as possible, app stores too.

**What it costs to keep what we have** (vendors' own pages, read Dec 26, 2026).
The desktop needs none of this: Backline is GPL there.

| Library | Free commercial licence | Paid | Source |
|---|---|---|---|
| JUCE | Starter, up to $20,000 a year | Indie $40 a month or $800 once, up to $300,000 | juce.com/get-juce |
| Tracktion Engine | Personal, up to $50,000 a year, their branding required | Indie $35 a seat a month, 12 months, up to $200,000 | engine.tracktion.com |
| Rubber Band | none | £590 once with a prominent credit, £1,490 without (fewer than ten people) | breakfastquay.com/technology/license.html |

So money isn't the reason: about £590, or nothing with a stretcher of our own.
The limits count donations and funding too (JUCE's forum; read the licences).

**App stores and the GPL.** The FSF holds that the App Store's terms clash
with it. Signal ships a GPLv3 app there by adding a written permission for it
to its licence (scancode-licensedb.aboutcode.org, `signal-gpl-3.0-exception`).
Only the owners of the code can give one. Once an app holds only our code and
permissive or licensed parts, Backline can stay GPLv3 and do the same.
Contributors have to agree. Proper legal advice first.

**What there is to build on, in Rust or free of the GPL.**
- Sound cards: `cpal` 0.18 names CoreAudio on iOS and AAudio on Android 8 and
  later (docs.rs). Its delay on phones is unmeasured.
- VST3: the SDK is under the MIT licence since 3.8 (Oct 2025).
- CLAP: `clack`, MIT or Apache-2.0, calls itself feature-complete, with an API
  that still changes.
- VST3 and Audio Units from Rust: nothing mature found. `rack` calls its VST3
  experimental. This is the hard part.
- Stretching: our light stretcher, already the web's (ADR-0012). Signalsmith
  Stretch is MIT and says it's best between 0.75 and 1.5 times.

**What Tracktion does for us.** Playing on many cores, delay compensation,
recording, plugin hosting: 115,000 lines by its own count, under some 5,000 of
ours in `engine/`. JUCE does windows, devices, MIDI and plugin windows.

**What it costs us.** M6 piece 9 alone worked round four faults that made songs
sound wrong: the first block of a render out of place when plugins are late, a
solo that forgets stacks routed to a bus, stacks inside a folder inside a stack
left out, and sends to an empty stack left out. How it compares in speed with
an engine of ours isn't known: there's nothing to measure yet.

**We're building one anyway.** M6b needs a small Rust engine for the browser,
where Tracktion can't run, and its songs must null with the desktop's.

## Options

| | Free and open | Speed | Phones, stores | Work and risk |
|---|---|---|---|---|
| A. Keep all three, take the licences | yes, with their branding and limits | as now | yes; AUv3 through JUCE | least |
| B. A separate web engine, Tracktion on the desktop | yes | as now | the web app only, or A | two engines to keep alike for ever |
| **C. Grow the web's engine into the desktop's, a piece at a time** | yes, nobody's limits | can be made for our data; to be measured | the same engine everywhere | large, but each piece is useful alone and can be stopped |
| D. Write it all anew at once | yes | unknown | late | months without anything to show |

## Decision

**C, with A as the way back.** Nothing changes before M6b.

1. **M6b builds the engine for the web behind the engine port, and as if it
   were the desktop's**: no browser types in its core.
2. **Then the desktop takes it over in this order:** offline renders (bounce,
   freeze, export: no deadline, and piece 9's random songs are the judge),
   playing, recording, devices and MIDI, and hosting other people's plugins
   last. Until then those plugins run in Tracktion.
3. **A piece replaces Tracktion's only if** it nulls below -120 dB on the same
   songs, is at least as fast on the slowest machine we test on, has no more
   dropouts at the same buffer, and passes the same hostile tests. If one
   doesn't get there, Tracktion's stays.
4. **The aim is Rust all through, as far as that's feasible** (AJ). JUCE goes
   after Tracktion: windows, devices and MIDI first. A thin C++ layer for VST3
   and Audio Units stays for as long as Rust has nothing as good.
5. **iOS and Android come after playing and recording are ours,** or with A's
   licences if that takes too long.

**Since then.** M6b piece 3 (Dec 27, 2026): our engine plays clips and the
mixer, nulls with Tracktion below -120 dB on 300 random songs, and renders
faster, 2 times where plugins do the work and 30 to 120 where mixing does. So
the first of these pieces, offline renders, waits only for piece 4 (lanes,
tempo, instruments) and 5 (the six effects that are Tracktion's).

## Consequences

- One engine for desktop, web and phones, and faults are ours to mend.
- Two engines for a while, and tests that compare them on every push.
- Plugin hosting may stay with Tracktion or JUCE for a long time; on the
  desktop that costs nothing.
- Still to find out, on the way: the M6b spike's measurements, the licence
  texts read by someone who knows, and what AUv3 on iPad needs.
