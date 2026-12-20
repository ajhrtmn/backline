// SPDX-License-Identifier: GPL-3.0-or-later
#include "CanvasComponent.h"

namespace bl
{

/** Finds GL functions by name for bl-canvas (egui_glow). Windows'
    wglGetProcAddress knows only newer functions, so the OpenGL 1.1 ones
    (glClear, glViewport, ...) come from opengl32.dll itself. */
extern "C" void* blCanvasGlLoader (const char* name)
{
    void* p = juce::OpenGLHelpers::getExtensionFunction (name);
   #if JUCE_WINDOWS
    const auto v = (std::intptr_t) p;
    if (v == 0 || v == 1 || v == 2 || v == 3 || v == -1)
    {
        static juce::DynamicLibrary opengl32 ("opengl32.dll");
        p = opengl32.getFunction (name);
    }
   #endif
    return p;
}

CanvasComponent::CanvasComponent()
{
    setOpaque (true);
    setWantsKeyboardFocus (true);
    try { canvas.emplace (canvas_demo()); }
    catch (const std::exception& e) { stats.glError = juce::String ("the canvas GUI didn't start: ") + e.what(); }

    // egui_glow needs GL 3.2 core (or ES 3); JUCE draws nothing itself here.
    gl.setOpenGLVersionRequired (juce::OpenGLContext::openGL3_2);
    gl.setRenderer (this);
    gl.setComponentPaintingEnabled (false);
    gl.setContinuousRepainting (false);
    gl.attachTo (*this);
    startTimerHz (60);
}

CanvasComponent::~CanvasComponent()
{
    stopTimer();
    gl.detach(); // runs openGLContextClosing on the GL thread first
}

CanvasComponent::Stats CanvasComponent::getStats() const
{
    const juce::ScopedLock sl (lock);
    return stats;
}

void CanvasComponent::requestSnapshot()
{
    {
        const juce::ScopedLock sl (lock);
        snapshotWanted = true;
        snapshot = {};
    }
    gl.triggerRepaint();
}

juce::Image CanvasComponent::takeSnapshot()
{
    const juce::ScopedLock sl (lock);
    return snapshot;
}

//==============================================================================
// The GL thread.

void CanvasComponent::newOpenGLContextCreated()
{
    juce::String error;
    if (! canvas)
        error = "no canvas";
    else
        try { (*canvas)->attach_gl ((size_t) &blCanvasGlLoader); }
        catch (const std::exception& e) { error = e.what(); }

    const juce::ScopedLock sl (lock);
    stats.glReady = error.isEmpty();
    if (error.isNotEmpty())
        stats.glError = "OpenGL: " + error;
}

void CanvasComponent::openGLContextClosing()
{
    if (canvas)
        (*canvas)->detach_gl();
}

void CanvasComponent::renderOpenGL()
{
    if (! canvas || ! (*canvas)->has_gl())
        return;

    std::vector<CanvasEvent> events;
    {
        const juce::ScopedLock sl (lock);
        events.swap (pending);
    }
    if (! events.empty())
        (*canvas)->push_events (rust::Slice<const CanvasEvent> (events.data(), events.size()));

    const auto scale = (float) gl.getRenderingScale();
    const int w = juce::roundToInt (scale * (float) getWidth());
    const int h = juce::roundToInt (scale * (float) getHeight());
    const auto now = (int64_t) juce::Time::currentTimeMillis();
    auto f = (*canvas)->frame ((uint32_t) juce::jmax (1, w), (uint32_t) juce::jmax (1, h), scale, now);

    cursor = f.cursor;
    repaintAfterMs = f.repaint_after_ms;

    bool readBack = false;
    {
        const juce::ScopedLock sl (lock);
        if (f.has_copied)
        {
            clipboard = toJuce (f.copied);
            hasClipboard = true;
        }
        if (f.cpu_ms < 0)
            ++stats.failedFrames;
        else
        {
            ++stats.frames;
            cpuTotal += f.cpu_ms;
            stats.lastCpuMs = f.cpu_ms;
            stats.meanCpuMs = (float) (cpuTotal / (double) stats.frames);
            // The first frames build font atlases; they aren't the steady state.
            if (stats.frames > 3)
                stats.worstCpuMs = juce::jmax (stats.worstCpuMs, f.cpu_ms);
        }
        stats.triangles = f.triangles;
        stats.songNodes = f.song_nodes;
        readBack = snapshotWanted;
        snapshotWanted = false;
    }
    if (readBack)
        readBackSnapshot (w, h);
}

void CanvasComponent::readBackSnapshot (int width, int height)
{
    using namespace juce::gl;
    if (width <= 0 || height <= 0)
        return;
    juce::HeapBlock<juce::uint8> rgba ((size_t) width * (size_t) height * 4);
    glPixelStorei (GL_PACK_ALIGNMENT, 1);
    glReadPixels (0, 0, width, height, GL_RGBA, GL_UNSIGNED_BYTE, rgba.get());

    juce::Image img (juce::Image::RGB, width, height, false);
    juce::Image::BitmapData bd (img, juce::Image::BitmapData::writeOnly);
    for (int y = 0; y < height; ++y)
    {
        const auto* row = rgba.get() + (size_t) (height - 1 - y) * (size_t) width * 4; // GL rows go up
        for (int x = 0; x < width; ++x)
            bd.setPixelColour (x, y, juce::Colour (row[x * 4], row[x * 4 + 1], row[x * 4 + 2]));
    }
    const juce::ScopedLock sl (lock);
    snapshot = img;
}

//==============================================================================
// The message thread.

void CanvasComponent::timerCallback()
{
    const int c = cursor.load();
    if (c != shownCursor)
    {
        shownCursor = c;
        using MC = juce::MouseCursor;
        static const MC::StandardCursorType types[] = {
            MC::NormalCursor, MC::NoCursor, MC::PointingHandCursor, MC::IBeamCursor, MC::CrosshairCursor,
            MC::UpDownLeftRightResizeCursor, MC::DraggingHandCursor, MC::DraggingHandCursor,
            MC::LeftRightResizeCursor, MC::UpDownResizeCursor, MC::WaitCursor, MC::NormalCursor,
            MC::TopLeftCornerResizeCursor, MC::TopRightCornerResizeCursor };
        setMouseCursor (c >= 0 && c < (int) std::size (types) ? MC (types[c]) : MC (MC::NormalCursor));
    }

    juce::String copied;
    {
        const juce::ScopedLock sl (lock);
        if (hasClipboard)
        {
            copied = clipboard;
            hasClipboard = false;
        }
    }
    if (copied.isNotEmpty())
        juce::SystemClipboard::copyTextToClipboard (copied);

    // The GUI asked to be drawn again without input (an animation, a timer).
    const int after = repaintAfterMs.load();
    const auto now = juce::Time::getMillisecondCounterHiRes();
    if (after >= 0 && now - lastFrameAt >= after)
    {
        lastFrameAt = now;
        gl.triggerRepaint();
    }
}

static juce::uint8 modBits (const juce::ModifierKeys& m)
{
    return (juce::uint8) ((m.isShiftDown() ? 1 : 0) | (m.isCtrlDown() ? 2 : 0)
                        | (m.isAltDown() ? 4 : 0) | (m.isCommandDown() ? 8 : 0));
}

CanvasEvent CanvasComponent::event (juce::uint8 kind, const juce::ModifierKeys& m) const
{
    CanvasEvent e;
    e.kind = kind;
    e.x = e.y = e.dx = e.dy = 0.0f;
    e.button = 0;
    e.down = false;
    e.mods = modBits (m);
    return e;
}

CanvasEvent CanvasComponent::pointer (juce::uint8 kind, const juce::MouseEvent& m) const
{
    auto e = event (kind, m.mods);
    e.x = m.position.x;
    e.y = m.position.y;
    e.button = m.mods.isRightButtonDown() || m.mods.isPopupMenu() ? 1 : m.mods.isMiddleButtonDown() ? 2 : 0;
    return e;
}

void CanvasComponent::push (CanvasEvent e)
{
    {
        const juce::ScopedLock sl (lock);
        if (pending.size() < 4096)
            pending.push_back (std::move (e));
    }
    gl.triggerRepaint();
}

void CanvasComponent::mouseMove (const juce::MouseEvent& m) { push (pointer (0, m)); }
void CanvasComponent::mouseDrag (const juce::MouseEvent& m) { push (pointer (0, m)); }
void CanvasComponent::mouseExit (const juce::MouseEvent& m) { push (event (5, m.mods)); }

void CanvasComponent::mouseDown (const juce::MouseEvent& m)
{
    grabKeyboardFocus();
    push (pointer (0, m));
    auto e = pointer (1, m);
    e.down = true;
    push (e);
}

void CanvasComponent::mouseUp (const juce::MouseEvent& m)
{
    auto e = pointer (1, m); // JUCE still reports the released button here
    e.down = false;
    push (e);
}

void CanvasComponent::mouseWheelMove (const juce::MouseEvent& m, const juce::MouseWheelDetails& w)
{
    auto e = pointer (2, m);
    // JUCE gives about 0.1-0.25 per wheel notch; egui scrolls in points.
    const float points = 200.0f;
    e.dx = w.deltaX * points * (w.isReversed ? -1.0f : 1.0f);
    e.dy = w.deltaY * points * (w.isReversed ? -1.0f : 1.0f);
    push (e);
}

void CanvasComponent::focusGained (FocusChangeType) { auto e = event (6, {}); e.down = true; push (e); }
void CanvasComponent::focusLost (FocusChangeType)   { auto e = event (6, {}); e.down = false; push (e); }

juce::String CanvasComponent::eguiKeyName (const juce::KeyPress& k)
{
    using KP = juce::KeyPress;
    const int c = k.getKeyCode();
    static const std::pair<int, const char*> named[] = {
        { KP::returnKey, "Enter" }, { KP::escapeKey, "Escape" }, { KP::tabKey, "Tab" },
        { KP::backspaceKey, "Backspace" }, { KP::deleteKey, "Delete" }, { KP::spaceKey, "Space" },
        { KP::leftKey, "ArrowLeft" }, { KP::rightKey, "ArrowRight" }, { KP::upKey, "ArrowUp" },
        { KP::downKey, "ArrowDown" }, { KP::homeKey, "Home" }, { KP::endKey, "End" },
        { KP::pageUpKey, "PageUp" }, { KP::pageDownKey, "PageDown" }, { KP::insertKey, "Insert" } };
    for (auto [code, name] : named)
        if (c == code)
            return name;
    for (int i = 1; i <= 12; ++i)
        if (c == KP::F1Key + i - 1)
            return "F" + juce::String (i);
    // Letters, digits and punctuation: egui names them by the character.
    if (c > 32 && c < 127)
        return juce::String::charToString ((juce::juce_wchar) juce::CharacterFunctions::toUpperCase ((juce::juce_wchar) c));
    return {};
}

bool CanvasComponent::keyPressed (const juce::KeyPress& k)
{
    const auto m = k.getModifiers();
    const auto name = eguiKeyName (k);

    // The clipboard is the shell's job: egui only says copy, cut or paste.
    if (m.isCommandDown() && ! m.isShiftDown() && ! m.isAltDown())
    {
        if (name == "C") { push (event (7, m)); return true; }
        if (name == "X") { push (event (8, m)); return true; }
        if (name == "V")
        {
            auto e = event (9, m);
            e.text = rust::String (juce::SystemClipboard::getTextFromClipboard().substring (0, 1 << 16).toStdString());
            push (e);
            return true;
        }
    }

    if (name.isNotEmpty())
    {
        // JUCE reports presses, not releases: send both, so egui sees a tap.
        auto e = event (3, m);
        e.key = rust::String (name.toStdString());
        e.down = true;
        push (e);
        e.down = false;
        push (e);
    }
    const auto ch = k.getTextCharacter();
    if (ch >= 32 && ch != 127 && ! m.isCommandDown() && ! m.isCtrlDown())
    {
        auto e = event (4, m);
        e.text = rust::String (juce::String::charToString (ch).toStdString());
        push (e);
    }
    return true; // the canvas handles every key while it has focus
}

} // namespace bl
