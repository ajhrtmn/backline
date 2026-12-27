// SPDX-License-Identifier: GPL-3.0-or-later
#include "SessionState.h"

namespace bl
{

juce::String SessionState::toJson() const
{
    auto* o = new juce::DynamicObject();
    o->setProperty ("format", formatVersion);
    o->setProperty ("written_by", writtenByVersion);
    o->setProperty ("project", projectPath);
    o->setProperty ("playhead_s", playheadSeconds);
    o->setProperty ("stream_safe", streamSafe);
    o->setProperty ("window", windowState);
    o->setProperty ("canvas", canvasState);
    return juce::JSON::toString (juce::var (o));
}

bool SessionState::fromJson (const juce::String& text, SessionState& out)
{
    out = {};
    auto v = juce::JSON::parse (text);
    auto* o = v.getDynamicObject();
    if (o == nullptr)
        return false;

    auto str = [o] (const char* k, juce::String& dst) { if (o->hasProperty (k) && o->getProperty (k).isString()) dst = o->getProperty (k).toString(); };
    auto num = [o] (const char* k, double& dst) { if (o->hasProperty (k)) { auto x = o->getProperty (k); if (x.isDouble() || x.isInt() || x.isInt64()) dst = (double) x; } };

    str ("project", out.projectPath);
    str ("written_by", out.writtenByVersion);
    str ("window", out.windowState);
    str ("canvas", out.canvasState);
    num ("playhead_s", out.playheadSeconds);
    if (o->hasProperty ("stream_safe"))
        out.streamSafe = (bool) o->getProperty ("stream_safe");

    // Keep values sane whatever the file says.
    out.playheadSeconds = juce::jmax (0.0, out.playheadSeconds);
    return true;
}

bool SessionState::save (const juce::File& f) const
{
    f.getParentDirectory().createDirectory();
    return f.replaceWithText (toJson()); // writes a temp file, then renames
}

SessionState SessionState::load (const juce::File& f)
{
    SessionState s;
    if (f.existsAsFile())
        fromJson (f.loadFileAsString(), s);
    return s;
}

bool SessionState::operator== (const SessionState& o) const
{
    return projectPath == o.projectPath && playheadSeconds == o.playheadSeconds
        && streamSafe == o.streamSafe
        && windowState == o.windowState && canvasState == o.canvasState
        && writtenByVersion == o.writtenByVersion;
}

} // namespace bl
