// Backline — "Note for dev": capture a thought about Backline without leaving the song.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineEngine.h"

namespace bl
{

/** One note, as written to disk. See docs/plan.md §2e "Session builds". */
struct DevNote
{
    juce::String text;
    juce::String buildVersion;
    juce::String projectPath;     // empty for an unsaved project
    juce::String projectTitle;
    juce::String versionId;       // the Version marking this moment, if any
    double playheadSeconds = 0.0;
    juce::StringArray recentLog;  // oldest first
    juce::Time when = juce::Time::getCurrentTime();
};

/** Writes `<dir>/<yyyy-mm-dd hhmmss> <first words>/` with note.md, log.txt and
    (if given) screen.png. Returns the folder, or an invalid File on failure. */
juce::File writeDevNote (const juce::File& dir, const DevNote&, const juce::Image& screenshot = {});

/** Lower-case, filesystem-safe first few words of a note, for its folder name. */
juce::String devNoteSlug (const juce::String& text);

} // namespace bl
