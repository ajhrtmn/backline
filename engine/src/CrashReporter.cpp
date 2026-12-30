// SPDX-License-Identifier: GPL-3.0-or-later
#include "CrashReporter.h"
#include "PluginWatch.h"

#if JUCE_WINDOWS
 #include <csignal>
 #include <cstdlib>
#endif

namespace bl
{

static juce::File& crashDir()
{
    static juce::File dir;
    return dir;
}

juce::File CrashReporter::getDirectory()  { return crashDir(); }

juce::File CrashReporter::writeReport (const juce::String& reason, const juce::String& stackTrace)
{
    auto dir = crashDir();
    if (dir == juce::File())
        return {};

    dir.createDirectory();
    auto now = juce::Time::getCurrentTime();
    auto file = dir.getNonexistentChildFile ("crash-" + now.formatted ("%Y%m%d-%H%M%S"), ".txt", false);

    juce::String r;
    r << "Backline crash report\n"
      << "time:    " << now.toISO8601 (true) << "\n"
      << "version: " << BL_VERSION << " (" << toJuce (core_version()) << ")\n"
      << "reason:  " << reason << "\n"
      << "os:      " << juce::SystemStats::getOperatingSystemName() << "\n"
      << "cpu:     " << juce::SystemStats::getCpuModel() << ", " << juce::SystemStats::getNumCpus() << " cores\n"
      << "memory:  " << juce::SystemStats::getMemorySizeInMegabytes() << " MB\n\n"
      << "stack:\n" << stackTrace << "\n";

    // Best effort: the event log lives in Rust and may be unreachable after a bad crash.
    try
    {
        r << "recent events:\n";
        for (auto& line : recent_events (200))
            r << "  " << toJuce (line) << "\n";
    }
    catch (...) {}

    file.replaceWithText (r);
    return file;
}

static void onCrash (void*)
{
    PluginWatch::crashed(); // before anything that may go wrong as well
    const auto stack = juce::SystemStats::getStackBacktrace();
    PluginWatch::stack (stack);
    CrashReporter::writeReport ("unhandled crash", stack);
}

void CrashReporter::install (const juce::File& dir)
{
    crashDir() = dir;
    dir.createDirectory();
    juce::SystemStats::setApplicationCrashHandler (onCrash);
   #if JUCE_WINDOWS
    // There a program that gives up (abort) isn't a crash to the system, and
    // may put up a window of its own first.
    _set_abort_behavior (0, _WRITE_ABORT_MSG | _CALL_REPORTFAULT);
    std::signal (SIGABRT, [] (int)
    {
        onCrash (nullptr);
        PluginWatch::endNow();
    });
   #endif
}

juce::Array<juce::File> CrashReporter::pendingReports()
{
    juce::Array<juce::File> out;
    for (auto& f : crashDir().findChildFiles (juce::File::findFiles, false, "crash-*.txt"))
        if (! f.getFileName().endsWith (".seen.txt"))
            out.add (f);

    std::sort (out.begin(), out.end(), [] (auto& a, auto& b)
               { return a.getLastModificationTime() > b.getLastModificationTime(); });
    return out;
}

void CrashReporter::markSeen (const juce::File& report)
{
    report.moveFileTo (report.getSiblingFile (report.getFileNameWithoutExtension() + ".seen.txt"));
}

} // namespace bl
