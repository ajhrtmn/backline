// SPDX-License-Identifier: GPL-3.0-or-later
// GuardPlugin: a strip's guard (bl-bridge guard.rs) where its sound leaves
// before the fader, by a send. The fader has the same guard itself, so only a
// strip with such a send has one of these. Never in a render.
#pragma once

#include "BacklineEngine.h"

namespace bl
{

class GuardPlugin : public tracktion::Plugin
{
public:
    static const char* getPluginName() { return "Guard"; }
    static inline const char* xmlTypeName = "bl_guard";

    explicit GuardPlugin (tracktion::PluginCreationInfo info) : tracktion::Plugin (info) {}
    ~GuardPlugin() override { notifyListenersOfDeletion(); }

    /** Message thread, before the plugin joins a track. */
    void setGuard (rust::Box<StripGuard> g) { guard.emplace (std::move (g)); }
    bool isShut() const { return guard && (*guard)->is_shut(); }

    juce::String getName() const override           { return getPluginName(); }
    juce::String getPluginType() override            { return xmlTypeName; }
    juce::String getSelectableDescription() override { return getName(); }
    bool canBeAddedToClip() override                 { return false; }
    bool needsConstantBufferSize() override          { return false; }

    void initialise (const tracktion::PluginInitialisationInfo& info) override { rate = info.sampleRate; }
    void deinitialise() override {}
    void applyToBuffer (const tracktion::PluginRenderContext&) override;

private:
    std::optional<rust::Box<StripGuard>> guard;
    double rate = 0;
};

/** Audio thread: a strip's block through its guard, unless it's rendered. */
void checkStrip (const StripGuard&, const tracktion::PluginRenderContext&, double rate);

} // namespace bl
