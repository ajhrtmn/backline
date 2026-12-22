// Backline — where you were: the open project and how the window looked.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineEngine.h"

namespace bl
{

/** Everything needed to put you back where you were after a restart (a new
    build, a crash, or just quitting for the night). The song itself lives in
    the project folder; this is only the view onto it.

    Stored as JSON in the app data folder, written atomically. Unknown keys
    are ignored and missing ones keep their defaults, so old and new builds
    can share the file.
*/
struct SessionState
{
    juce::String projectPath;          // empty = nothing on disk was open
    double playheadSeconds = 0.0;
    double pixelsPerSecond = 40.0;
    juce::Point<int> scroll;           // arrange viewport position
    juce::StringArray collapsedNodes;  // node ids of collapsed stacks
    bool diagnosticsVisible = false;
    bool streamSafe = false;           // plan §2i: hide paths, names, emails
    bool actionOverlay = false;        // show each action on screen
    juce::String windowState;          // from DocumentWindow::getWindowStateAsString
    juce::String canvasState;          // the canvas's own preferences and place (Canvas::prefs)
    juce::String writtenByVersion;

    static constexpr int formatVersion = 1;

    juce::String toJson() const;
    /** Parse; returns defaults (and false) for anything unreadable. */
    static bool fromJson (const juce::String&, SessionState& out);

    /** Atomic write (temp file + rename). */
    bool save (const juce::File&) const;
    static SessionState load (const juce::File&);

    bool operator== (const SessionState&) const;
};

} // namespace bl
