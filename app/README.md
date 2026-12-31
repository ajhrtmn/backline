# app/ — the window

The JUCE desktop app: windows, views, menus and keys. It shows what the Rust
document holds and turns gestures into edits through the bridge.

| File | What it does |
|---|---|
| `Main.cpp` | The entry point and command-line options |
| `BacklineApplication.h` | The application: windows, menus, timers (autosave, session, new-build watcher, transport), open/save, import, Versions, dev notes, warm restart |
| `CanvasWindow.h` | The app's window: the canvas under the system's title bar and menus |
| `SmokeTest.h/.cpp` | `--smoke-test`: drives the app through its window, with an audio device that has no hardware |
| `CanvasComponent` | The canvas in that window: `bl-webui` drawn with OpenGL, its keys, pointer and dropped files |
| `PluginWindow.h`, `NotAnswering.h` | An installed plugin's window; the question when one hangs |
| `SoundDelay` | How late the sound is heard |
| `SmokePlugins.cpp`, `Tour.cpp` | The smoke test's plugin part; driving the app from a file for pictures |
| `Folders.h` | Where Backline keeps its own files |
| `VersionsPanel` | File > Versions: save one with a name, list and restore |
| `DiagnosticsPanel` | Help > Diagnostics: audio load, dropouts, RT violations, frame time, device, recent log |
| `BacklineLookAndFeel` | Colours and fonts from `bl/Tokens.h` (generated from `design/tokens.json`) |

Rules: no literal colours, sizes or fonts (use the tokens); every action is
reachable from a menu or key; the smoke test exercises each new feature and
saves a screenshot (`BL_SCREENSHOT_DIR`).
