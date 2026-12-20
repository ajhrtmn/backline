# bl-canvas

The canvas GUI inside the desktop app ([ADR-0005](../../docs/decisions/0005-one-canvas-gui.md)).

JUCE owns the window, the main thread, audio and plugin windows. Its
`CanvasComponent` (`app/src/`) collects mouse, wheel, key and clipboard input
and, on JUCE's OpenGL thread, calls `Canvas::frame` through `bl-bridge`. This
crate runs the same `bl_webui::App` the web page runs and paints it with
`egui_glow` on JUCE's GL context.

| File | Holds |
|---|---|
| `src/lib.rs` | `Canvas`: queue input, run one frame, paint it, report cursor, clipboard, repaint timing and cost |
| `src/input.rs` | The shell's plain input (`Input`, `Mods`) and its translation to egui events; nonsense input is dropped |

Without GL (tests, or a machine with no OpenGL 3.2) a frame still runs the
GUI, so everything but the pixels is tested with `cargo test -p bl-canvas`.
The pixels are checked by the app's smoke test, which types a command through
JUCE key events, sees the song change and reads a frame back as a picture.
