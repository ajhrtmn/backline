// SPDX-License-Identifier: GPL-3.0-or-later
// CanvasComponent: the canvas GUI (bl-webui's App, through bl-canvas) drawn
// with OpenGL inside a JUCE component (ADR-0005). JUCE keeps the window,
// the main thread, audio and plugin windows; this passes input in and lets
// Rust paint each frame on JUCE's GL thread.
#pragma once

#include "BacklineEngine.h"
#include <juce_opengl/juce_opengl.h>

#include <atomic>
#include <optional>

namespace bl
{

class CanvasComponent : public juce::Component,
                        private juce::OpenGLRenderer,
                        private juce::Timer
{
public:
    CanvasComponent();
    ~CanvasComponent() override;

    struct Stats
    {
        bool glReady = false;       // the GL painter started
        juce::String glError;       // why it didn't, if it didn't
        juce::uint64 frames = 0;
        float lastCpuMs = 0, worstCpuMs = 0, meanCpuMs = 0;
        juce::uint32 triangles = 0;
        juce::uint32 songNodes = 0; // tracks in the canvas's song
        int failedFrames = 0;       // frames where the GUI failed (and was skipped)
    };
    Stats getStats() const;

    /** Ask for a picture of the next frame; poll `takeSnapshot` for it. */
    void requestSnapshot();
    /** The picture, once a frame has been read back (else an invalid image). */
    juce::Image takeSnapshot();

    // Input, from JUCE to the canvas.
    void mouseMove (const juce::MouseEvent&) override;
    void mouseDrag (const juce::MouseEvent&) override;
    void mouseDown (const juce::MouseEvent&) override;
    void mouseUp (const juce::MouseEvent&) override;
    void mouseExit (const juce::MouseEvent&) override;
    void mouseWheelMove (const juce::MouseEvent&, const juce::MouseWheelDetails&) override;
    bool keyPressed (const juce::KeyPress&) override;
    void focusGained (FocusChangeType) override;
    void focusLost (FocusChangeType) override;

    /** The name egui gives a key, or empty if egui has none for it. */
    static juce::String eguiKeyName (const juce::KeyPress&);

private:
    void newOpenGLContextCreated() override;
    void renderOpenGL() override;
    void openGLContextClosing() override;
    void timerCallback() override;

    CanvasEvent event (juce::uint8 kind, const juce::ModifierKeys&) const;
    CanvasEvent pointer (juce::uint8 kind, const juce::MouseEvent&) const;
    void push (CanvasEvent);
    void readBackSnapshot (int width, int height);

    juce::OpenGLContext gl;
    std::optional<rust::Box<Canvas>> canvas; // used on the GL thread once attached

    juce::CriticalSection lock; // guards the fields below
    std::vector<CanvasEvent> pending;
    juce::String clipboard;
    bool hasClipboard = false;
    Stats stats;
    double cpuTotal = 0;
    bool snapshotWanted = false;
    juce::Image snapshot;

    std::atomic<int> cursor { 0 }, repaintAfterMs { -1 };
    int shownCursor = -1;
    double lastFrameAt = 0;

    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR (CanvasComponent)
};

} // namespace bl
