// SPDX-License-Identifier: GPL-3.0-or-later
#include "PluginWatch.h"

#include <cstdlib>
#include <cstring>
#include <optional>

#if JUCE_WINDOWS
 #ifndef NOMINMAX
  #define NOMINMAX
 #endif
 #ifndef WIN32_LEAN_AND_MEAN
  #define WIN32_LEAN_AND_MEAN
 #endif
 #include <windows.h>
#else
 #include <unistd.h>
#endif

namespace bl
{
static std::optional<rust::Box<Run>> theRun;
/** Never freed: a crash may want it at any time. */
static std::atomic<const Notes*> notes { nullptr };
static std::atomic<bool> crashing { false };

static rust::Str str (const char* s) noexcept  { return rust::Str (s, std::strlen (s)); }

void PluginWatch::start (const juce::File& dir, int after)
{
    theRun.emplace (run_start (toRust (dir.getFullPathName()), (uint32_t) juce::jmax (0, after)));
    notes = (*theRun)->notes().into_raw();
    onWindowsCall = [] (const char* host, juce::uint32 doing)
    {
        if (const auto* n = notes.load())
        {
            if (host != nullptr)
                n->enter (str (host), doing);
            else
                n->out();
        }
    };
    onPluginKnown = [] (const char* host, const char* module)
    {
        if (const auto* n = notes.load())
            n->loaded (str (host), str (module));
    };
}

void PluginWatch::forget()
{
    onWindowsCall = nullptr;
    onPluginKnown = nullptr;
    if (auto* n = notes.exchange (nullptr))
        rust::Box<Notes>::from_raw (const_cast<Notes*> (n));
    theRun.reset();
}

void PluginWatch::end()
{
    if (theRun)
        (*theRun)->end();
    forget();
}

Run* PluginWatch::run()  { return theRun ? &**theRun : nullptr; }

bool PluginWatch::isOff (const juce::PluginDescription& d)
{
    return theRun && (*theRun)->is_off (toRust (hostName (d)));
}

void PluginWatch::crashed()
{
    crashing = true; // from here the watch ends us, if this gets stuck
    if (const auto* n = notes.load())
    {
        const auto c = thisThreadsCall();
        n->crashed (str (c.host != nullptr ? c.host : ""), (uint32_t) c.doing);
    }
}

void PluginWatch::stack (const juce::String& text)
{
    if (const auto* n = notes.load())
        n->stack (toRust (text));
}

int PluginWatch::thisProcess()
{
   #if JUCE_WINDOWS
    return (int) GetCurrentProcessId();
   #else
    return (int) getpid();
   #endif
}

void PluginWatch::endNow()
{
   #if JUCE_WINDOWS
    TerminateProcess (GetCurrentProcess(), 0);
   #endif
    std::_Exit (0);
}

//==============================================================================
HangWatcher::HangWatcher (int f) : juce::Thread ("Plugin watch"), faster (juce::jmax (1, f)) {}

HangWatcher::~HangWatcher()
{
    stopTimer();
    signalThreadShouldExit();
    notify();
    stopThread (5000);
}

void HangWatcher::begin()
{
    beat = juce::Time::getMillisecondCounter();
    startTimer (juce::jmax (10, 200 / faster));
    startThread();
}

void HangWatcher::setWindows (const juce::StringArray& hosts)
{
    const juce::ScopedLock sl (lock);
    windows.clear();
    for (const auto& h : hosts)
        windows.push_back (h.toStdString());
}

juce::uint32 HangWatcher::stillFor() const  { return juce::Time::getMillisecondCounter() - beat; }

bool HangWatcher::goesOn (const std::string& host, juce::uint32 beatThen) const
{
    PluginCall calls[64];
    const auto now = juce::Time::getMillisecondCounter();
    for (int i = 0, n = callsIntoPlugins (calls, 64); i < n; ++i)
        if (host == calls[i].host && (now - calls[i].since) * (juce::uint32) faster > 2000)
            return true;
    return beat == beatThen;
}

void HangWatcher::run()
{
    const auto began = juce::Time::getMillisecondCounter();
    juce::uint32 stuckInCrash = 0;
    std::string askedBy;
    while (! threadShouldExit())
    {
        wait (juce::jmax (5, 500 / faster));
        const auto now = juce::Time::getMillisecondCounter();
        if (crashing)
        {
            // The handler may wait for a lock that the crash left closed.
            stuckInCrash = stuckInCrash != 0 ? stuckInCrash : now;
            if (now - stuckInCrash > 8000)
                PluginWatch::endNow();
            continue;
        }
        PluginCall calls[64];
        rust::Vec<BridgeCall> seen;
        for (int i = 0, n = callsIntoPlugins (calls, 64); i < n; ++i)
            seen.push_back ({ rust::String::lossy (calls[i].host), (uint32_t) calls[i].doing,
                              (uint64_t) (juce::uint32) juce::jmax (0, (int) (now - calls[i].since)) * (uint64_t) faster, calls[i].window });
        rust::Vec<rust::String> open;
        {
            const juce::ScopedLock sl (lock);
            for (const auto& w : windows)
                open.push_back (rust::String::lossy (w));
        }
        const auto then = beat.load();
        const auto still = (uint64_t) juce::jmax (0, (int) (now - then));
        const auto found = rule->look ((uint64_t) (now - began) * (uint64_t) faster + 1, still * (uint64_t) faster, seen, open);
        if (const auto who = std::string (found.asking); who != askedBy)
        {
            askedBy = who;
            if (! who.empty() && asking)
                juce::MessageManager::callAsync ([tell = asking, host = juce::String::fromUTF8 (who.c_str())] { tell (host); });
        }
        if (found.host.empty() || ! ask)
            continue;
        const auto host = std::string (found.host);
        log_warn (toRust ("a plugin doesn't answer: " + toJuce (found.host)));
        const auto stillStuck = [this, host, then] { return ! threadShouldExit() && ! crashing && goesOn (host, then); };
        if (! ask (toJuce (found.title), toJuce (found.says), stillStuck))
        {
            if (stillStuck())
                rule->wait();
            continue;
        }
        if (const auto* n = notes.load())
            n->hung (found.host, found.doing);
        if (leave)
            leave();
    }
}

//==============================================================================
#if ! JUCE_MAC
void otherWindowsToFront()
{
   #if JUCE_WINDOWS
    EnumWindows ([] (HWND w, LPARAM) -> BOOL
    {
        DWORD process = 0;
        GetWindowThreadProcessId (w, &process);
        if (process == GetCurrentProcessId() && IsWindowVisible (w))
        {
            bool ours = false;
            for (int i = juce::ComponentPeer::getNumPeers(); --i >= 0;)
                if (auto* p = juce::ComponentPeer::getPeer (i))
                    ours = ours || p->getNativeHandle() == (void*) w;
            if (! ours)
                SetForegroundWindow (w);
        }
        return TRUE;
    }, 0);
   #endif
}
#endif
} // namespace bl
