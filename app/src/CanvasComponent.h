// SPDX-License-Identifier: GPL-3.0-or-later
// CanvasComponent: the canvas GUI (bl-webui's App, through bl-canvas) inside
// a JUCE component (ADR-0005). Frames are laid out on the message thread,
// against the app's open project, and painted with OpenGL on JUCE's GL
// thread. JUCE keeps the window, audio and plugin windows.
#pragma once

#include "BacklineEngine.h"
#include <juce_opengl/juce_opengl.h>

#include <functional>
#include <optional>

namespace bl
{

class CanvasComponent : public juce::Component,
                        public juce::FileDragAndDropTarget,
                        private juce::OpenGLRenderer,
                        private juce::Timer,
                        private juce::AsyncUpdater
{
public:
    explicit CanvasComponent (Project&);
    ~CanvasComponent() override;

    /** Show `p` (another project opened), or show it again after it changed
        outside the canvas (undo, recording, the old arrange view). */
    void setProject (Project& p);

    /** The browser's previews play on this deck from now on. */
    void usePreview (const Preview& deck) { canvas->use_preview (deck); }
    void useHearing (const Hearing& deck) { canvas->use_hearing (deck); }

    /** The start page (templates, recent songs) open or closed. */
    void showStart (bool on) { canvas->show_start (on); requestFrame(); }

    /** The canvas GUI itself, for what the shell tells and asks it. Call
        requestFrame after anything that changes what it shows. */
    Canvas& gui() { return *canvas; }

    /** Keys the shell's own menus use, asked before the canvas gets a key.
        True: handled. */
    std::function<bool (const juce::KeyPress&)> onShellKey;

    /** Whether a key is down now, by its code; the smoke test has no hands. */
    std::function<bool (int)> isKeyDown { [] (int code) { return juce::KeyPress::isKeyCurrentlyDown (code); } };

    /** A command from the canvas changed the project: rebind the engine. */
    std::function<void()> onSongChanged;
    /** Called before each frame is laid out, to hand the GUI live state
        (meter readings). Return true to keep frames coming at about 30 Hz
        (meters still moving); false lets the canvas wait for input. */
    std::function<bool (Canvas&)> onBeforeFrame;
    /** The user asked to reset every meter. */
    std::function<void()> onResetMeters;
    /** Notes played from the keyboard this frame (musical typing). */
    std::function<void (const rust::Vec<BridgeLiveNote>&)> onLiveNotes;
    /** After every frame: what it asks of the shell beyond the above (the
        track live MIDI plays, MIDI inputs to switch). */
    std::function<void (const CanvasFrame&)> onFrame;

    struct Stats
    {
        bool glReady = false;       // the GL painter started
        juce::String glError;       // why it didn't, if it didn't
        juce::uint64 frames = 0;    // laid out (message thread)
        juce::uint64 painted = 0;   // painted (GL thread)
        float meanLayoutMs = 0, worstLayoutMs = 0, meanPaintMs = 0, worstPaintMs = 0;
        float meanShare = 0;        // of the window, painted per frame
        int differing = -1;         // pixels checkPainting found wrong; -1 before it did
        int furthest = 0;           // the largest difference in one of their colours, of 255
        juce::Rectangle<int> where; // around them
        juce::uint32 triangles = 0;
        juce::uint32 songNodes = 0;
        int failedFrames = 0;       // frames where the GUI failed (and was skipped)
    };
    Stats getStats() const;
    /** The same in a line, for the log. */
    juce::String describeStats() const;

    /** Ask for a picture of the next painted frame; poll `takeSnapshot`. */
    void requestSnapshot();
    /** Lay out and paint again soon, even with no input (an idle GUI asks
        for no frames; the smoke test needs some). */
    void requestFrame() { triggerAsyncUpdate(); }
    juce::Image takeSnapshot();
    /** Only what changed is painted. Have the next frame compared with all of
        it painted afresh; poll Stats::differing. */
    void checkPainting();

    void resized() override;
    void mouseMove (const juce::MouseEvent&) override;
    void mouseDrag (const juce::MouseEvent&) override;
    void mouseDown (const juce::MouseEvent&) override;
    void mouseUp (const juce::MouseEvent&) override;
    void mouseExit (const juce::MouseEvent&) override;
    void mouseWheelMove (const juce::MouseEvent&, const juce::MouseWheelDetails&) override;
    bool keyPressed (const juce::KeyPress&) override;
    bool keyStateChanged (bool isKeyDown) override;
    bool isInterestedInFileDrag (const juce::StringArray&) override { return true; } // refused in words
    void filesDropped (const juce::StringArray&, int x, int y) override;
    void focusGained (FocusChangeType) override;
    void focusLost (FocusChangeType) override;

    /** The name egui gives a key, or empty if egui has none for it. */
    static juce::String eguiKeyName (const juce::KeyPress&);

private:
    // GL thread.
    void newOpenGLContextCreated() override;
    void renderOpenGL() override;
    void openGLContextClosing() override;
    static juce::Image readBack();

    // Message thread.
    void handleAsyncUpdate() override;
    void timerCallback() override;
    void runFrame();
    CanvasEvent event (juce::uint8 kind, const juce::ModifierKeys&) const;
    CanvasEvent pointer (juce::uint8 kind, const juce::MouseEvent&) const;
    void push (CanvasEvent);
    void letGoOfKeys (bool all);

    Project* project;
    rust::Box<Canvas> canvas;               // message thread
    rust::Box<CanvasPainter> painter;       // GL thread
    std::vector<CanvasEvent> pending;       // message thread
    std::vector<std::pair<int, juce::String>> heldKeys; // code and egui's name; message thread
    int repaintAfterMs = -1;
    double lastRunAt = 0;
    bool animating = false;
    bool frameWaits = false;                // asked for, and not due yet
    /** The processor paints: every frame takes time from the song's sound. */
    std::atomic<bool> software { false };
    int shownCursor = -1;

    juce::OpenGLContext gl;
    mutable juce::CriticalSection lock;     // stats and the snapshot
    Stats stats;
    double layoutTotal = 0, paintTotal = 0, shareTotal = 0;
    bool snapshotWanted = false, checkWanted = false;
    juce::Image snapshot;

    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR (CanvasComponent)
};

} // namespace bl
