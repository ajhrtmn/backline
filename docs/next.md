# Next: the desktop alpha, piece 8l (hear yourself sooner, also on an older computer)

**What it's for:** singing or playing through Backline should feel immediate, also on an old laptop. After this piece you see how late you hear yourself, in milliseconds, beside the armed track, and Backline finds the smallest delay your computer can hold and says what's in the way. After it: a headphone mix of its own (8m).

**Model and effort:** Opus 5.6, high (audio thread, and measuring before deciding).

**First:** CI and the nightly for the last push (`scripts/ci-red.sh`). Open on the Mac, cause unknown: the song stopped after a device's rate changed, and once "crashed at window" on arm64. The tests now print what they saw. AJ's Intel Mac, now and then: `scripts/check-mac.sh` leaves one page; it has never run on a Mac.

**State:** 8k is done, and notes are recorded and takes drawn as they're made. No real MIDI keyboard has been tried. New from AJ: 8q (where the song starts and ends), 8r (plugins told apart, loaded when needed), and the pattern maker (plan §2ac). Order: 8l, 8m, half of 8o, 8n, 8p, 8q, 8r.

**New from AJ (Dec 31), noted as 8s in `alpha.md`:** window jumping and resizing, deleting takes and tracks, nudge keys, meter reset, live waveforms, a calmer theme, tidying tools. Ask where it goes before 8l if AJ hasn't said.

**Read**
```gw
section docs/milestones/alpha.md Decided here
section docs/milestones/alpha.md 8l. Hear
section docs/milestones/alpha-risks.md 2. Recording
section docs/ways-of-building.md The tools of the trade
```

**Where:** Low latency mode (Alt+L) and the delay each plugin costs are built. `Recorder` knows the device's delay in and out; `Settings` has the buffer. Bring in Tracy first (BSD; our `tracing` spans can feed it) and look at a stuttering song block by block before choosing between two buffer sizes and "Make room".

**Watch out for:** two buffer sizes touch Tracktion's graph: measure on a spike, then an ADR. Nothing on the audio thread waits: `rtsan` on every new `rt_*`, then `scripts/sanitize.sh`. An export must stay the same, bit for bit. Kept sound (`Kept`) and takes are shifted by the device's delay: changing the buffer must not move them.

**Ask AJ:** How the by-hand lists went (pieces 5, 6 and 8k), above all a MIDI keyboard's timing. How the windows of pieces 1 to 6, LISTEN, themes and headers feel. Did the Windows app take the typing delay away, and does its window resize? From January 3: is the song still on their iPhone ("Song", "Here before")? Into ADR-0019. Has the microphone guide (Stripline, `docs/mic-modelling`) been sent?

**Done when:** 8l's exit test in `alpha.md`. The report gives the delay before and after on the slow test computer, and what stood in the way.
