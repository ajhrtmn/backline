// Plugins that misbehave (alpha piece 6): what this run does with them is
// written down as it happens, so the next start knows which one to leave off;
// one that doesn't answer is named while it's still stuck. The rules are in
// Rust (crates/bl-library/src/blame.rs, runs.rs). One per process, as the
// crash handler is.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include "BacklineEngine.h"
#include "PluginCalls.h"

namespace bl
{
struct PluginWatch
{
    /** Learns from the runs that are over. `after`: the process this one
        takes over from, or 0. On the window's thread. */
    static void start (const juce::File& dir, int after = 0);
    /** Closed the usual way. */
    static void end();
    /** As after a crash: this run is forgotten, its file stays (tests). */
    static void forget();
    /** Null before `start`. */
    static Run* run();
    static bool isOff (const juce::PluginDescription&);

    /** As the program crashes, on the thread that did: first who, then the
        stack once there is one. */
    static void crashed();
    static void stack (const juce::String&);

    static int thisProcess();
    /** Ends the program where it stands: nothing is closed, since what's
        stuck would be asked to close too. */
    [[noreturn]] static void endNow();
};

/** Looks twice a second, on a thread of its own, whether a plugin is stuck. */
class HangWatcher : private juce::Thread, private juce::Timer
{
public:
    /** On the watch's thread, for as long as it takes: true to switch the
        plugin off. `goesOn` turns false when it answers after all. */
    std::function<bool (const juce::String& title, const juce::String& says, const std::function<bool()>& goesOn)> ask;
    /** After that: save what can be, start again, and don't come back. */
    std::function<void()> leave;
    /** On the window's thread: this plugin has a question of its own open. */
    std::function<void (const juce::String& host)> asking;

    /** `faster` is for tests: a second counts as so many. */
    explicit HangWatcher (int faster = 1);
    ~HangWatcher() override;
    void begin();
    /** Plugins whose own window is open; on the window's thread. */
    void setWindows (const juce::StringArray& hosts);
    /** How long the window's thread has done nothing. */
    juce::uint32 stillFor() const;

private:
    void run() override;
    void timerCallback() override  { beat = juce::Time::getMillisecondCounter(); }
    bool goesOn (const std::string& host, juce::uint32 beatThen) const;

    const int faster;
    std::atomic<juce::uint32> beat { 0 };
    juce::CriticalSection lock;
    std::vector<std::string> windows;
    rust::Box<HangWatch> rule { hang_watch() };
};

/** Windows this program has that aren't JUCE's (a licence, a sign-in): to the
    front. Nothing on Linux, where they come up in front by themselves. */
void otherWindowsToFront();
} // namespace bl
