// SPDX-License-Identifier: GPL-3.0-or-later
// GainPlugin: Backline's own fader, pan and mute on every track and the
// master, and the level of a send that automation rides (ADR-0014). The gain
// itself is worked out in Rust (bl-dsp gain_stage.rs), in steps lined up
// with the song, so it's the same at any buffer size.
#pragma once

#include "GuardPlugin.h"

namespace bl
{

class GainPlugin : public tracktion::Plugin
{
public:
    static const char* getPluginName() { return "Fader"; }
    static inline const char* xmlTypeName = "bl_gain";

    explicit GainPlugin (tracktion::PluginCreationInfo info) : tracktion::Plugin (info) {}
    ~GainPlugin() override { notifyListenersOfDeletion(); }

    /** A ridden send is three plugins: this one keeps the sound and puts the
        send's level on it, Tracktion's send takes it at 0 dB, and a second
        one of these puts the sound back. */
    enum class Role { fader, rideOn, rideOff };
    /** The sound between the two; only the audio thread touches it. */
    struct Dry { juce::AudioBuffer<float> sound; int frames = 0; };
    /** Message thread, before the plugin joins a track. */
    void setRide (Role r, std::shared_ptr<Dry> d) { role = r; dry = std::move (d); }
    Role getRole() const noexcept { return role; }

    /** What isn't sound stops here (message thread, before it joins a track). */
    void setGuard (rust::Box<StripGuard> g) { guard.emplace (std::move (g)); }
    bool isShut() const { return guard && (*guard)->is_shut(); }

    /** What it does; new settings and lanes go in here while it plays. */
    Gains& getGains() noexcept { return *gains; }
    const Gains& getGains() const noexcept { return *gains; }

    juce::String getName() const override            { return getPluginName(); }
    juce::String getPluginType() override            { return xmlTypeName; }
    juce::String getSelectableDescription() override { return getName(); }
    bool canBeAddedToClip() override                 { return false; }
    bool needsConstantBufferSize() override          { return false; }
    int getNumOutputChannelsGivenInputs (int n) override { return juce::jmax (2, n); }

    void initialise (const tracktion::PluginInitialisationInfo&) override;
    void deinitialise() override {}
    void applyToBuffer (const tracktion::PluginRenderContext&) override;

private:
    Role role = Role::fader;
    rust::Box<Gains> gains { gains_new() };
    std::optional<rust::Box<Fader>> fader;
    std::optional<rust::Box<StripGuard>> guard;
    std::shared_ptr<Dry> dry;
    double rate = 0;
};

/** Have Tracktion automate this plugin along these lines, and nothing else
    on it: a setting that isn't among them is where the hand left it again.
    For plugins Backline doesn't run itself. Message thread. */
void followLines (tracktion::Plugin&, const rust::Vec<BridgeLine>&);
/** A parameter by its number (Airwindows) or, under 0, its name. */
tracktion::AutomatableParameter* parameterFor (tracktion::Plugin&, int index, const juce::String& name);
/** Its line goes, and it stays where the line had it. Message thread. */
void leaveLine (tracktion::AutomatableParameter&);

/** Settings of Tracktion's effects that it has no automation for get it
    here; their sound reads it (cmake/TracktionFixes.cmake). Message thread,
    before the plugin joins a track. */
void addMissingAutomation (tracktion::Plugin&);

} // namespace bl
