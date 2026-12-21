# ADR-0008: Modulators run beside the plugin, not through the engine's

- Status: proposed (Dec 21, 2026). Built for the plugins Backline runs itself. AJ to accept or change.
- Date: 2026-12-21

## Context

Plan §2d asks for modulators: drop an LFO, an envelope or a follower on a plugin and drag it onto any knob. Tracktion has modifiers of its own, and could move any automatable parameter, including those of its own effects and of installed plugins.

What that would cost us:

- **The audio thread.** Tracktion applies a modifier through `AutomatableParameter::updateFromAutomationSources`, which sets the value, takes locks and posts an async update, on the audio thread. Our rule is no allocation, locks or posted messages there, and the real-time guard enforces it.
- **The song.** The CRDT document is the truth. Tracktion's modifiers live in its own state tree and would need mirroring, with ids of their own.
- **The same sound every time.** A modifier that free-runs from when playback began sounds different after each jump, and different in a freeze.

## Decision

A plugin's modulators are part of its entry in the song, and run in Rust next to the plugin's own DSP.

- **Model.** Each insert or instrument holds up to 4 modulators, each with up to 8 targets (`Modulator` in bl-model). The list is stored in the plugin's own entry, so it moves, copies and undoes with the plugin. As with the insert list, the last writer wins.
- **Kinds.** LFO (seven shapes, synced or free), envelope (set off by sound, the beat or notes) and follower (the level heard).
- **Depth is a share of the knob's travel**, −100 to 100 %, through the setting's control law, so an LFO on a frequency sweeps evenly in pitch. Several on one knob add up and stay in range. Only knobs can be moved, not switches or choices.
- **Time comes from the song position.** LFOs and beat envelopes are worked out from where the song is, in steps of 32 frames that line up with the song. The result is the same at any buffer size, after any jump, and in a freeze or bounce. "Random" is a hash of the cycle number. When the song is stopped they run on freely.
- **What they hear.** On an insert, the plugin's input. On an instrument, its own output, one step later.
- **Which plugins.** Those Backline runs: its own effects and the stock instruments, on tracks, busses and the master. The commands refuse others and say why.

## Consequences

- No locks, messages or allocation on the audio thread; the guard and the tests hold it to that. In the worst case (4 modulators with 8 targets each) they add under 1 ms per second of stereo to an effect, and about 2 ms to the synth with 16 notes held.
- **Tracktion's effects (EQ, reverb, delay…), Airwindows and installed plugins can't be modulated yet.** They need a way to change a parameter safely from the audio thread. Automation (M8) needs the same thing, so it should be decided once, there.
- Macro knobs don't exist yet, so there are none to modulate. Per-voice modulation comes later, as the plan says.
- A plugin's own smoothing rounds off very fast movement: a 10 Hz LFO on the utility's gain is shallower than drawn.
- "Notes" can't set off an envelope on an insert, because an insert doesn't see the track's live notes. The command refuses it.
- A freeze's fingerprint counts modulators, and then the meter too (bars can time them). Tracks without modulators keep the fingerprint they had, so older freezes stay valid.
