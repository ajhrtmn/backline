// SPDX-License-Identifier: GPL-3.0-or-later
// ClipGainPlugin: a clip's gain line, heard. Tracktion's clip gain is one
// number, so a clip with a line gets this on its own plugin list: a table
// of gains (made by the bridge from bl-model's line) read at the edit time.
#pragma once

#include "BacklineEngine.h"

namespace bl
{

/** Multiplies a clip's sound by its gain line. The table holds one linear
    gain every `step` song samples from song sample `origin`; between
    entries it interpolates. Set up on the message thread before the graph
    is built; the audio thread only reads. */
class ClipGainPlugin : public tracktion::Plugin
{
public:
    static const char* getPluginName() { return "Clip gain line"; }
    static inline const char* xmlTypeName = "bl_clip_gain";

    explicit ClipGainPlugin (tracktion::PluginCreationInfo info) : tracktion::Plugin (info) {}
    ~ClipGainPlugin() override { notifyListenersOfDeletion(); }

    /** Message thread, before playback: the table, its step and origin
        (song samples) and the song's rate. */
    void setLine (std::vector<float> gains, int64_t step, int64_t origin, double songRate);

    juce::String getName() const override           { return getPluginName(); }
    juce::String getPluginType() override            { return xmlTypeName; }
    juce::String getSelectableDescription() override { return getName(); }
    bool canBeAddedToClip() override                 { return true; }
    bool needsConstantBufferSize() override          { return false; }

    void initialise (const tracktion::PluginInitialisationInfo&) override;
    void deinitialise() override {}
    void applyToBuffer (const tracktion::PluginRenderContext&) override;

    /** Its line, in words (EditBinder::describeAll). */
    juce::String describe() const;
    /** The gain at song sample `at` (tests). */
    float gainAt (double at) const noexcept;

private:
    std::vector<float> table;
    double step = 64.0, origin = 0.0, songRate = 48000.0, deviceRate = 48000.0;
};

} // namespace bl
