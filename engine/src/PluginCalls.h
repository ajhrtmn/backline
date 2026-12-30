// Who is inside which installed plugin, right now. Tracktion's own calls into
// plugins are marked (cmake/TracktionFixes.cmake), so a crash or a hang has a
// name. Marking takes no lock and asks for no memory: it's done for every
// block that plays.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include <juce_audio_processors/juce_audio_processors.h>

namespace bl
{
/** In the order of `Doing` in crates/bl-library/src/blame.rs. */
enum class Doing : juce::uint32 { load, settings, keep, prepare, play, window, close, something };

/** As songs name an installed plugin: "VST3:Big Pad". */
juce::String hostName (const juce::PluginDescription&);

/** `key` (a Tracktion plugin, or what it loaded) is this plugin from now on.
    On the window's thread. */
void pluginIs (const void* key, const juce::PluginDescription&);

/** This thread is in that plugin's code for as long as this lives. */
struct InPlugin
{
    InPlugin (const void* key, Doing) noexcept;
    ~InPlugin() noexcept;

private:
    int record;
    const char* hostBefore = nullptr;
    juce::uint32 doingBefore = 0, sinceBefore = 0;
    bool first = false;
    JUCE_DECLARE_NON_COPYABLE (InPlugin)
};

struct PluginCall
{
    const char* host = nullptr; // never freed
    Doing doing = Doing::something;
    juce::uint32 since = 0;
    bool window = false; // on the window's thread
};

/** Every call that hasn't come back, at most `most`. From any thread. */
int callsIntoPlugins (PluginCall* out, int most) noexcept;
/** The call this thread is in; its host is null if it's in none. */
PluginCall thisThreadsCall() noexcept;

/** Told as the window's thread goes into a plugin and comes out (null). */
extern std::atomic<void (*) (const char* host, juce::uint32 doing)> onWindowsCall;
/** Told which file a plugin's code is in, the first time it loads. */
extern std::atomic<void (*) (const char* host, const char* module)> onPluginKnown;
} // namespace bl
