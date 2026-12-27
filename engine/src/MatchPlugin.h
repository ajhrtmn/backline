// SPDX-License-Identifier: GPL-3.0-or-later
// MatchPlugin: what Backline adds around a plugin it doesn't run itself, a
// third-party plugin or one of the engine's effects: its blend (plan §2v),
// auto gain-match and delta listen (M4, plan §2l). The binder puts a Tap just
// before that plugin and a Trim just after it; both share one Rust Matcher,
// so the slot blends and matches as Backline's own do inside DspPlugin.
// Neither allocates while it plays.
#pragma once
#include "BacklineEngine.h"
#include <mutex>

namespace bl
{

/** What a Tap and its Trim share. Made by the binder; the Matcher itself is
    made when the audio is set up, at the track's rate. */
struct MatchShared
{
    /** Around this plugin; `playing` if it was on the track before. */
    MatchShared (tracktion::Plugin& p, bool playing) : plugin (tracktion::makeSafeRef (p)), joins (playing) {}

    /** Message thread, at any time: as the song has it. */
    void set (const BridgeInsert&);
    void setBypassed (bool);
    /** The lane of its blend; new ones go in here while it plays. */
    SettingLanes& getLanes() noexcept   { return *lanes; }
    /** Whether it does nothing now: it stays until the chain changes. */
    bool isIdle() const;

    /** Message thread, while the audio is set up: a Matcher for this rate and
        block, as late as the plugin says it is. */
    void prepare (double sampleRate, int blockSize);

    std::optional<rust::Box<Matcher>> matcher;
    double rate = 0;

private:
    friend class MatchPlugin;
    std::mutex lifetime; // message thread only
    tracktion::SafeSelectable<tracktion::Plugin> plugin;
    rust::Box<SettingLanes> lanes { setting_lanes_new() };
    int block = 0;
    float mix = 100.0f;
    bool gainMatch = false, delta = false, bypassed = false, joins = false;
};

class MatchPlugin : public tracktion::Plugin
{
public:
    static const char* getPluginName() { return "Blend and match"; }
    static inline const char* xmlTypeName = "bl_match";

    enum class Role { tap, trim };

    explicit MatchPlugin (tracktion::PluginCreationInfo info) : tracktion::Plugin (info) {}
    ~MatchPlugin() override { notifyListenersOfDeletion(); }

    /** Message thread, before the plugin joins a track. */
    void setup (Role, std::shared_ptr<MatchShared>);
    /** Its side of the pair and what they do, in words (EditBinder::describeAll). */
    juce::String describe() const;
    bool isIdle() const { return shared == nullptr || shared->isIdle(); }
    /** The trim now, dB (0 before any audio). */
    float trimDb() const;

    juce::String getName() const override           { return getPluginName(); }
    juce::String getPluginType() override            { return xmlTypeName; }
    juce::String getSelectableDescription() override { return getName(); }
    bool canBeAddedToClip() override                 { return false; }
    bool needsConstantBufferSize() override          { return false; }
    int getNumOutputChannelsGivenInputs (int n) override { return juce::jmin (n, 2); }
    void initialise (const tracktion::PluginInitialisationInfo&) override;
    /** The graph was made again: the plugin may be later than it was. */
    void initialiseWithoutStopping (const tracktion::PluginInitialisationInfo&) override;
    void deinitialise() override {}
    void reset() override;
    void applyToBuffer (const tracktion::PluginRenderContext&) override;

private:
    Role role = Role::tap;
    std::shared_ptr<MatchShared> shared;
};

} // namespace bl
