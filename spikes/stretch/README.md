# stretch: which stretcher? (ADR-0012)

Rubber Band's two engines, Signalsmith Stretch and our own light stretcher,
on drums, a voice and a full mix, at 0.8, 1.25 and 2 times and along a ramp.

    ./fetch.sh                       # both libraries, at fixed commits
    cargo run --release -- <out> [voice.ogg|wav ...]   # timings, and WAVs

Drums and the mix are made with Backline's own instruments. The voice is
`singing.ogg` from JUCE's examples unless you name files of your own.
Results: `docs/milestones/M6.md`, piece 4.

## What it found (Dec 22, 2026)

Times real time, one core, stereo: the slowest of 12 cases (drums, voice, mix;
0.8, 1.25 and 2 times, and a ramp), 8 s sounds.

| Runner | Rubber Band finer | faster | Signalsmith | our light one |
|---|---|---|---|---|
| Intel Mac (vDSP) | **6.1** | 19.4 | 27.1 | 67.1 |
| Windows (KissFFT) | **5.6** | 12.0 | 46.6 | 152.9 |
| Linux (built-in FFT) | 6.6 | 12.7 | 70.9 | 223.8 |

So the finer engine passes ADR-0012's bar of five. `bl-stretch` then runs it in
single precision, a fifth faster.

As released, the finer engine put a click recorded at 60 BPM up to 1.9 ms off at
130 and 3.7 ms off along a ramp. `bl-stretch` holds each hit at its own speed
and follows the map at every step: 0.05 ms.

[Bungee](https://github.com/bungee-audio-stretch/bungee) 2.4.8 (MPL-2.0) was
measured outside this folder: about 100 times real time on AJ's PC, clicks
within 0.3 ms as it comes, and a map is how it's driven anyway. It is the first
to try if Rubber Band ever has to go.
