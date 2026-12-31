# engine/ — sound

The C++ layer around [Tracktion Engine](https://github.com/Tracktion/tracktion_engine)
and JUCE. It never owns song state: `EditBinder` rebuilds a Tracktion `Edit`
from the Rust document whenever the document changes (the CRDT is the source
of truth).

| File | What it does |
|---|---|
| `EditBinder` | Document → Tracktion Edit (tracks, stacks, clips, levels, outputs, sends, mono); resolves assets to playable files |
| `DspPlugin` | Backline's own built-in plugins (bl-dsp: tone, noise, utility, gate, compressor, limiter) as inserts before the fader, delay reported for PDC, with auto gain-match and delta listen. `EditBinder::makeInsert` also makes Tracktion's effects (EQ, reverb, delay, chorus, phaser, pitch) and, once a scan has found it, Stripline |
| `MatchPlugin` | Around a plugin Backline doesn't run: a tap before it and a trim after it, for blend, gain-match and delta listen |
| `PreviewPlugin` | Last on the master, never in a render: the browser's preview, and what Compare by ear plays in place of the song |
| `SongRender` | A copy of the song played into something else than your ears, on its own thread: all of it or a stretch. `SongExport`, `SongPrint` (bounces, freezes) and `SongHearing` (Compare by ear) run it |
| `ClipGainPlugin` | On a clip: its gain line, and the part of a fade that a cut left |
| `MeterPlugin` | The smart-meter tap (last on each track and the master): feeds a slot of a Rust `MeterBank` on the audio thread |
| `MonoPlugin` | The mono switch: L and R become their average on both sides |
| `BuiltInPlugins` | Registers Backline's own plugins with an Engine (call once after making it) |
| `RealtimeGuard` | Debug builds trap allocation on the audio thread (`ScopedNoAlloc`) |
| `PluginCalls` | Which thread is in which installed plugin, and doing what. Part of `bl_thirdparty`: Tracktion's own code calls it |
| `PluginWatch` | Writes that down for the next start, says which plugins are off, and notices one that hangs |
| `CrashReporter` | Writes a local crash report; nothing is sent anywhere |
| `SessionState` | Where you were (song, playhead, zoom, scroll, open panels) for warm restarts |
| `DevNotes` | "Note for Dev": a note, the recent log and a screenshot, saved as a bundle |
| `Transport`, `Cycle` | Play, stop, record and the playhead; going round a stretch |
| `Recorder` | Hands the input to `bl-record` |
| `Inputs`, `MidiInputs`, `Microphone` | What the device's inputs are called, the MIDI devices, and whether the system lets us hear |
| `DeviceKeeper`, `DeviceEnd`, `GuardPlugin` | Keeps to the chosen device; the guard, listening level and test tone at the end; a strip's guard on a send |
| `InstrumentPlugin`, `GainPlugin`, `SeamPlugin` | Stock instruments; faders, pan and mute; smoothing where the sound jumps |
| `KeptStates`, `ThirdParty` | Installed plugins' settings in the song's folder, and hosting them |
| `Usage` | Load, dropouts and memory |
| `BacklineEngine.h` | One include for the app |

Agent rules: [`CLAUDE.md`](CLAUDE.md). Tests: `../tests/cpp`.
