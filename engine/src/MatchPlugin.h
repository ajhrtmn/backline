// SPDX-License-Identifier: GPL-3.0-or-later
// MatchPlugin: auto gain-match (plan §2l) around a plugin Backline doesn't
// run itself, a third-party plugin or one of the engine's effects (M4). The
// binder puts a Tap just before that plugin and a Trim just after it; both
// share one Rust Matcher, so the trim follows the loudness going in and
// coming out, as stock inserts do inside DspPlugin. Neither allocates
// while it plays.
#pragma once
#include "BacklineEngine.h"
#include <mutex>

namespace bl
{

/** What a Tap and its Trim share. Made by the binder; the Matcher itself is
    made when the audio is set up, at the track's rate. */
struct MatchShared
{
    std::mutex lifetime; // message thread only (initialise)
    std::optional<rust::Box<Matcher>> matcher;
    double rate = 0;
    bool gainMatch = false, delta = false;
    /** Message thread, at any time. */
    void setMatching (bool match, bool deltaListen);
};

class MatchPlugin : public tracktion::Plugin
{
public:
    static const char* getPluginName() { return "Gain match"; }
    static inline const char* xmlTypeName = "bl_match";

    enum class Role { tap, trim };

    explicit MatchPlugin (tracktion::PluginCreationInfo info) : tracktion::Plugin (info) {}
    ~MatchPlugin() override { notifyListenersOfDeletion(); }

    /** Message thread, before the plugin joins a track. */
    void setup (Role, std::shared_ptr<MatchShared>);
    /** Its side of the pair and what they do, in words (EditBinder::describeAll). */
    juce::String describe() const;
    /** The trim now, dB (0 before any audio). */
    float trimDb() const;

    juce::String getName() const override           { return getPluginName(); }
    juce::String getPluginType() override            { return xmlTypeName; }
    juce::String getSelectableDescription() override { return getName(); }
    bool canBeAddedToClip() override                 { return false; }
    bool needsConstantBufferSize() override          { return false; }
    int getNumOutputChannelsGivenInputs (int n) override { return juce::jmin (n, 2); }
    void initialise (const tracktion::PluginInitialisationInfo&) override;
    void deinitialise() override {}
    void reset() override;
    void applyToBuffer (const tracktion::PluginRenderContext&) override;

private:
    Role role = Role::tap;
    std::shared_ptr<MatchShared> shared;
};

} // namespace bl
