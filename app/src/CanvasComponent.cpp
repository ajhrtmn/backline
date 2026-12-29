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

/** A little under two ticks of the 60 Hz timers, so it's every second one. */
static constexpr double softwareFrameMs = 30.0;

CanvasComponent::CanvasComponent (Project& p)
    : project (&p), canvas (canvas_new (p)), painter (canvas->painter())
{
    setOpaque (true);
    setWantsKeyboardFocus (true);

    // egui_glow needs GL 3.2 core (or ES 3); JUCE draws nothing itself here.
    gl.setOpenGLVersionRequired (juce::OpenGLContext::openGL3_2);
    gl.setRenderer (this);
    gl.setComponentPaintingEnabled (false);
    gl.setContinuousRepainting (false);
    gl.attachTo (*this);
    startTimerHz (60);
    triggerAsyncUpdate();
}

CanvasComponent::~CanvasComponent()
{
    stopTimer();
    cancelPendingUpdate();
    gl.detach(); // runs openGLContextClosing on the GL thread first
}

void CanvasComponent::setProject (Project& p)
{
    project = &p;
    canvas->refresh (p);
    triggerAsyncUpdate();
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

void CanvasComponent::checkPainting()
{
    {
        const juce::ScopedLock sl (lock);
        checkWanted = true;
        stats.differing = -1;
    }
    requestFrame();
}

juce::String CanvasComponent::describeStats() const
{
    const auto c = getStats();
    return "canvas: " + juce::String ((juce::int64) c.frames) + " frames laid out (mean "
         + juce::String (c.meanLayoutMs, 2) + " ms, worst " + juce::String (c.worstLayoutMs, 2)
         + "), " + juce::String ((juce::int64) c.painted) + " painted (mean "
         + juce::String (c.meanPaintMs, 2) + " ms, worst " + juce::String (c.worstPaintMs, 2)
         + ", " + juce::String (100.0f * c.meanShare, 1) + "% of the window, by the " + (software ? "processor" : "graphics card") + "), " + juce::String ((int) c.triangles) + " triangles";
}

juce::Image CanvasComponent::takeSnapshot()
{
    const juce::ScopedLock sl (lock);
    return snapshot;
}

//==============================================================================
// The GL thread: paint what the message thread laid out.

void CanvasComponent::newOpenGLContextCreated()
{
    juce::String error;
    try
    {
        painter->attach_gl ((size_t) &blCanvasGlLoader);
        software = painter->is_software();
    }
    catch (const std::exception& e) { error = e.what(); }
    {
        const juce::ScopedLock sl (lock);
        stats.glReady = error.isEmpty();
        if (error.isNotEmpty())
            stats.glError = "OpenGL: " + error;
    }
    // A new context has no textures: lay out afresh so it gets them.
    triggerAsyncUpdate();
}

void CanvasComponent::openGLContextClosing()
{
    painter->detach_gl();
}

void CanvasComponent::renderOpenGL()
{
    const float ms = painter->paint();
    bool wanted = false, check = false;
    {
        const juce::ScopedLock sl (lock);
        if (ms >= 0)
        {
            ++stats.painted;
            paintTotal += ms;
            stats.meanPaintMs = (float) (paintTotal / (double) stats.painted);
            if (stats.painted > 3) // the first frames upload font atlases
                stats.worstPaintMs = juce::jmax (stats.worstPaintMs, ms);
            shareTotal += painter->painted_share();
            stats.meanShare = (float) (shareTotal / (double) stats.painted);
            wanted = std::exchange (snapshotWanted, false);
            check = std::exchange (checkWanted, false);
        }
    }
    if (! wanted && ! check)
        return;
    const auto shown = readBack();
    int differing = -1, furthest = 0;
    juce::Rectangle<int> where;
    if (check && painter->paint_whole() >= 0)
    {
        const auto whole = readBack();
        differing = shown.isValid() && shown.getBounds() == whole.getBounds() ? 0 : 1;
        furthest = differing > 0 ? 255 : 0;
        for (int y = 0; y < shown.getHeight() && y < whole.getHeight(); ++y)
            for (int x = 0; x < shown.getWidth() && x < whole.getWidth(); ++x)
                if (const auto a = shown.getPixelAt (x, y), b = whole.getPixelAt (x, y); a != b)
                {
                    ++differing;
                    furthest = juce::jmax (furthest, std::abs (a.getRed() - b.getRed()), std::abs (a.getGreen() - b.getGreen()),
                                           std::abs (a.getBlue() - b.getBlue()));
                    where = where.isEmpty() ? juce::Rectangle<int> (x, y, 1, 1) : where.getUnion ({ x, y, 1, 1 });
                }
    }
    const juce::ScopedLock sl (lock);
    if (check)
    {
        stats.differing = differing;
        stats.furthest = furthest;
        stats.where = where;
    }
    if (wanted)
        snapshot = shown;
}

juce::Image CanvasComponent::readBack()
{
    using namespace juce::gl;
    GLint vp[4] = {};
    glGetIntegerv (GL_VIEWPORT, vp); // egui_glow set it to the whole surface
    const int width = vp[2], height = vp[3];
    if (width <= 0 || height <= 0 || width > 16384 || height > 16384)
        return {};
    juce::HeapBlock<juce::uint8> rgba ((size_t) width * (size_t) height * 4);
    glPixelStorei (GL_PACK_ALIGNMENT, 1);
    glReadPixels (0, 0, width, height, GL_RGBA, GL_UNSIGNED_BYTE, rgba.get());

    juce::Image img (juce::Image::RGB, width, height, false);
    {
        juce::Image::BitmapData bd (img, juce::Image::BitmapData::writeOnly);
        for (int y = 0; y < height; ++y)
        {
            const auto* row = rgba.get() + (size_t) (height - 1 - y) * (size_t) width * 4; // GL rows go up
            for (int x = 0; x < width; ++x)
                bd.setPixelColour (x, y, juce::Colour (row[x * 4], row[x * 4 + 1], row[x * 4 + 2]));
        }
    }
    return img;
}

//==============================================================================
// The message thread: input in, frames laid out against the project.

void CanvasComponent::handleAsyncUpdate()
{
    // Without a graphics card, what only follows the song (its playhead, its
    // meters) is drawn half as often. A hand is always answered at once.
    if (software && pending.empty() && juce::Time::getMillisecondCounterHiRes() - lastRunAt < softwareFrameMs)
        frameWaits = true;
    else
        runFrame();
}

void CanvasComponent::runFrame()
{
    frameWaits = false;
    if (getWidth() <= 0 || getHeight() <= 0)
        return;
    if (! pending.empty())
    {
        canvas->push_events (rust::Slice<const CanvasEvent> (pending.data(), pending.size()));
        pending.clear();
    }
    const auto scale = (float) juce::jmax (1.0, gl.getRenderingScale());
    const auto w = (uint32_t) juce::roundToInt (scale * (float) getWidth());
    const auto h = (uint32_t) juce::roundToInt (scale * (float) getHeight());
    animating = onBeforeFrame != nullptr && onBeforeFrame (*canvas);
    auto f = canvas->run_frame (*project, w, h, scale, (int64_t) juce::Time::currentTimeMillis());
    lastRunAt = juce::Time::getMillisecondCounterHiRes();
    repaintAfterMs = f.repaint_after_ms;

    {
        const juce::ScopedLock sl (lock);
        if (f.cpu_ms < 0)
            ++stats.failedFrames;
        else
        {
            ++stats.frames;
            layoutTotal += f.cpu_ms;
            stats.meanLayoutMs = (float) (layoutTotal / (double) stats.frames);
            if (stats.frames > 3)
                stats.worstLayoutMs = juce::jmax (stats.worstLayoutMs, f.cpu_ms);
        }
        stats.triangles = f.triangles;
        stats.songNodes = f.song_nodes;
    }

    if (f.cursor != shownCursor)
    {
        shownCursor = f.cursor;
        using MC = juce::MouseCursor;
        static const MC::StandardCursorType types[] = {
            MC::NormalCursor, MC::NoCursor, MC::PointingHandCursor, MC::IBeamCursor, MC::CrosshairCursor,
            MC::UpDownLeftRightResizeCursor, MC::DraggingHandCursor, MC::DraggingHandCursor,
            MC::LeftRightResizeCursor, MC::UpDownResizeCursor, MC::WaitCursor, MC::NormalCursor,
            MC::TopLeftCornerResizeCursor, MC::TopRightCornerResizeCursor,
            MC::CopyingCursor };
        setMouseCursor (shownCursor < (int) std::size (types) ? MC (types[shownCursor]) : MC (MC::NormalCursor));
    }
    if (f.has_copied)
        juce::SystemClipboard::copyTextToClipboard (toJuce (f.copied));

    gl.triggerRepaint();
    if (f.reset_meters && onResetMeters)
        onResetMeters();
    if (! f.live_notes.empty() && onLiveNotes)
        onLiveNotes (f.live_notes);
    if (onFrame)
        onFrame (f);
    if (f.song_changed && onSongChanged)
        onSongChanged(); // may call setProject: it only queues another frame
}

void CanvasComponent::timerCallback()
{
    // While a key is held: a release nobody told us of can't make it stick.
    if (! heldKeys.empty())
        letGoOfKeys (false);
    // The GUI asked to be laid out again without input (an animation, a timer).
    const auto since = juce::Time::getMillisecondCounterHiRes() - lastRunAt;
    if ((repaintAfterMs >= 0 && since >= juce::jmax ((double) repaintAfterMs, software ? softwareFrameMs : 0.0))
        || (animating && since >= 33.0) || (frameWaits && since >= softwareFrameMs))
        runFrame();
}

void CanvasComponent::resized() { triggerAsyncUpdate(); }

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
    if (pending.size() < 4096)
        pending.push_back (std::move (e));
    triggerAsyncUpdate();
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
    const float points = 200.0f * (w.isReversed ? -1.0f : 1.0f);
    e.dx = w.deltaX * points;
    e.dy = w.deltaY * points;
    push (e);
}

void CanvasComponent::focusGained (FocusChangeType) { auto e = event (6, {}); e.down = true; push (e); }
void CanvasComponent::focusLost (FocusChangeType)   { letGoOfKeys (true); auto e = event (6, {}); e.down = false; push (e); }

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

/** The keys that came up since, or all of them. */
void CanvasComponent::letGoOfKeys (bool all)
{
    for (auto h = heldKeys.begin(); h != heldKeys.end();)
    {
        if (! all && isKeyDown (h->first))
        {
            ++h;
            continue;
        }
        auto e = event (3, juce::ModifierKeys::currentModifiers);
        e.key = rust::String (h->second.toStdString());
        e.down = false;
        h = heldKeys.erase (h);
        push (std::move (e));
    }
}

bool CanvasComponent::keyStateChanged (bool down)
{
    letGoOfKeys (false);
    return juce::Component::keyStateChanged (down);
}

void CanvasComponent::filesDropped (const juce::StringArray& files, int x, int y)
{
    std::vector<rust::String> paths;
    for (const auto& f : files)
        paths.emplace_back (f.toStdString());
    canvas->drop_files (rust::Slice<const rust::String> (paths.data(), paths.size()), (float) x, (float) y);
    requestFrame();
}

bool CanvasComponent::keyPressed (const juce::KeyPress& k)
{
    if (onShellKey && onShellKey (k))
        return true;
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
        auto e = event (3, m);
        e.key = rust::String (name.toStdString());
        e.down = true;
        push (e);
        // Down for as long as it's held: a typed note lasts that long. macOS
        // never tells when a key with Cmd comes up, so a shortcut is a tap.
        const bool shortcut = m.isCommandDown() || m.isCtrlDown() || m.isAltDown();
        const auto code = k.getKeyCode();
        if (! shortcut && isKeyDown (code))
        {
            if (std::none_of (heldKeys.begin(), heldKeys.end(), [code] (const auto& h) { return h.first == code; }))
                heldKeys.emplace_back (code, name);
        }
        else
        {
            e.down = false;
            push (e);
        }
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
