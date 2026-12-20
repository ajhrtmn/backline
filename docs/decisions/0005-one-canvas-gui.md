# ADR-0005: One canvas GUI, drawn inside the desktop app

- Status: accepted (AJ, Dec 20, 2026); the embedding is proven by a spike in M3
- Date: 2026-12-20

## Context

Since M1 the GUI has two homes. The desktop app draws an arrange view with
JUCE. The canvas GUI (`bl-webui`, egui) runs in the browser page and as a
native window under Ubuntu, and everything M2 built is there: clip editing,
the inspector, panes, the knob, routing pickers. The M3 mixer would have to
be built twice, and the two would drift.

Two ways to make the canvas GUI the desktop GUI:

1. **Rust owns the window** (eframe/winit) and runs the C++ engine
   in-process. On macOS, winit wants the main thread, and so does JUCE:
   plugin editor windows are Cocoa views that must be created and driven on
   the main thread. Running JUCE's message loop on another thread works on
   Windows and Linux but not reliably on macOS.
2. **JUCE owns the window** and the canvas GUI is drawn inside it. egui has
   no window of its own: it takes input events and returns triangles, so a
   JUCE `OpenGLContext` can call into Rust each frame, pass the mouse and key
   events, and paint egui's output with `egui_glow` on JUCE's GL context.
   JUCE keeps the main thread, audio devices, plugin hosting and plugin
   windows; the page keeps using eframe in the browser.

## Decision

Option 2. The desktop app becomes a JUCE shell around the same `bl-webui`
`App` the page runs:

- A `CanvasComponent` (JUCE, `app/`) with an `OpenGLContext`. Each frame it
  calls `ui_frame(width, height, scale, events)` through `bl-bridge`, which
  runs `App::ui` and paints with `egui_glow` using JUCE's GL function loader.
- Input (mouse, wheel, keys, text, modifiers, clipboard) is translated from
  JUCE to egui events in C++; the cursor icon and clipboard text come back.
- Commands the GUI emits run through the same command layer (ADR-0004); the
  engine is rebound from the song after each change, as now.
- Things only the desktop has (audio settings, plugin scan, plugin windows,
  record, transport) are commands or bridge calls the canvas GUI can use; the
  page shows them disabled with a note.
- JUCE's own arrange view is retired once the canvas reaches it. The
  diagnostics panel moves into the canvas.

## Performance decides (AJ, Dec 20, 2026)

"We can refactor into whatever is most broadly performant." The structure
above holds only while it measures best. The spike records, on all four CI
targets: frame time for the edit window and mixer at 1080p and 4K, input
latency (event to pixels), and CPU on an idle frame, for egui painted with
OpenGL inside JUCE and for `egui_wgpu` (Metal, D3D12, Vulkan). The faster
one on the slowest reference machine (2018 Intel Mac mini) wins, and this ADR
is revised if it isn't option 2 as written. The same rule covers the engine:
where Tracktion offers two ways to route sound, the one that renders faster in
the M3 null tests is used.

## Consequences

- One GUI codebase. A feature lands in the page and the desktop together,
  and the page stays the quick way to review it.
- OpenGL on macOS is deprecated but supported by JUCE 8 and Apple; if it
  goes, `egui_wgpu` on a Metal layer is the replacement, behind the same
  `ui_frame` call.
- The spike must show, on all four CI targets: a frame drawn in the JUCE
  window, input reaching egui, and the smoke test passing with the canvas.
- The desktop app now links egui (MIT/Apache-2.0), already allowed by
  `cargo deny`.
