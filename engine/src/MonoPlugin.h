// SPDX-License-Identifier: GPL-3.0-or-later
// MonoPlugin: the mono switch on a track or the master. Sums left and right
// to the middle and plays the sum on both sides.
#pragma once

#include "BacklineEngine.h"

namespace bl
{

/** Left and right become (L + R) / 2 on both sides, so a centred sound keeps
    its level and a hard-panned one drops 6 dB, as a mono check should show.
    On a track it sits before the fader, so the pan knob still places the
    mono sound; on the master it sits last, after everything else. */
class MonoPlugin : public tracktion::Plugin
{
public:
    static const char* getPluginName() { return "Mono"; }
    static inline const char* xmlTypeName = "bl_mono";

    explicit MonoPlugin (tracktion::PluginCreationInfo info) : tracktion::Plugin (info) {}
    ~MonoPlugin() override { notifyListenersOfDeletion(); }

    juce::String getName() const override           { return getPluginName(); }
    juce::String getPluginType() override            { return xmlTypeName; }
    juce::String getSelectableDescription() override { return getName(); }
    bool canBeAddedToClip() override                 { return false; }
    bool needsConstantBufferSize() override          { return false; }

    void initialise (const tracktion::PluginInitialisationInfo&) override {}
    void deinitialise() override {}
    void applyToBuffer (const tracktion::PluginRenderContext&) override;
};

} // namespace bl
