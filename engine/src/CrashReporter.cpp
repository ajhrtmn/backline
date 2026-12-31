// SPDX-License-Identifier: GPL-3.0-or-later
#include "CrashReporter.h"
#include "PluginWatch.h"

#include <csignal>
#if JUCE_WINDOWS
 #include <cstdlib>
#else
 #include <dlfcn.h>
 #include <unistd.h>
 #if JUCE_MAC
  #include <sys/ucontext.h>
 #else
  #include <ucontext.h>
 #endif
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

static void report (const juce::String& where)
{
    PluginWatch::crashed(); // before anything that may go wrong as well
    const auto stack = where + juce::SystemStats::getStackBacktrace();
    PluginWatch::stack (stack);
    CrashReporter::writeReport ("unhandled crash", stack);
}

static void onCrash (void*)  { report ({}); }

#if ! JUCE_WINDOWS
/** Whose code it was in, as a line of the stack. A Mac's own list goes from
    the handler to whoever called the function that crashed, and leaves that
    function out: a plugin whose thread has only the one would go unnamed. */
static juce::String crashedIn (const void* context)
{
    const auto* c = static_cast<const ucontext_t*> (context);
    if (c == nullptr)
        return {};
    const void* at = nullptr;
   #if JUCE_MAC && defined (__arm64__)
    at = reinterpret_cast<const void*> (__darwin_arm_thread_state64_get_pc (c->uc_mcontext->__ss));
   #elif JUCE_MAC && defined (__x86_64__)
    at = reinterpret_cast<const void*> (c->uc_mcontext->__ss.__rip);
   #elif JUCE_LINUX && defined (__x86_64__)
    at = reinterpret_cast<const void*> (c->uc_mcontext.gregs[REG_RIP]);
   #elif JUCE_LINUX && defined (__aarch64__)
    at = reinterpret_cast<const void*> (c->uc_mcontext.pc);
   #endif
    Dl_info in {};
    if (at == nullptr || dladdr (at, &in) == 0 || in.dli_fname == nullptr)
        return {};
    return "crashed in " + juce::String::fromUTF8 (in.dli_fname) + " "
           + juce::String::fromUTF8 (in.dli_sname != nullptr ? in.dli_sname : "?") + "\n";
}

static void onSignal (int, siginfo_t*, void* context)
{
    report (crashedIn (context));
    ::kill (::getpid(), SIGKILL); // as JUCE's own does
}
#endif

void CrashReporter::install (const juce::File& dir)
{
    crashDir() = dir;
    dir.createDirectory();
    juce::SystemStats::setApplicationCrashHandler (onCrash);
   #if ! JUCE_WINDOWS
    // Ours is told where it was.
    struct sigaction act {};
    act.sa_sigaction = onSignal;
    act.sa_flags = SA_SIGINFO;
    sigemptyset (&act.sa_mask);
    for (const int s : { SIGFPE, SIGILL, SIGSEGV, SIGBUS, SIGABRT, SIGSYS })
        sigaction (s, &act, nullptr);
   #endif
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
