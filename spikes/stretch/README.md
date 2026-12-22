# stretch: which stretcher? (ADR-0012)

Rubber Band's two engines, Signalsmith Stretch and our own light stretcher,
on drums, a voice and a full mix, at 0.8, 1.25 and 2 times and along a ramp.

    ./fetch.sh                       # both libraries, at fixed commits
    cargo run --release -- <out> [voice.ogg|wav ...]   # timings, and WAVs

Drums and the mix are made with Backline's own instruments. The voice is
`singing.ogg` from JUCE's examples unless you name files of your own.
Results: `docs/milestones/M6.md`, piece 4.
