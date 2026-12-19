// Backline — crash reporter. Local only: nothing is ever sent anywhere.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineEngine.h"

namespace bl
{

struct CrashReporter
{
    /** Install the crash handler. Reports are written to `dir` as
        `crash-<time>.txt` with the stack trace, system info and the recent
        event log. Call once at startup, on the message thread. */
    static void install (const juce::File& dir);

    /** Reports from earlier runs the user hasn't seen yet, newest first. */
    static juce::Array<juce::File> pendingReports();

    /** Mark a report as seen so it isn't offered again (renames it to `.seen.txt`). */
    static void markSeen (const juce::File& report);

    /** Write a report now without crashing (for tests and "Report a problem"). */
    static juce::File writeReport (const juce::String& reason, const juce::String& stackTrace);

    static juce::File getDirectory();
};

} // namespace bl
