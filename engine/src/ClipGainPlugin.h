// SPDX-License-Identifier: GPL-3.0-or-later
// ClipGainPlugin: a clip's gain line, heard. Tracktion's clip gain is one
// number, so a clip with a line gets this on its own plugin list: a table
// of gains (made by the bridge from bl-model's line) read at the edit time.
// A clip cut where it fades has a part of a fade, which Tracktion can't
// play either: that's here too.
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

    /** A part of a fade: its curve from `from` to `to` (0 is silent, 1 full)
        over the song samples from `start` to `end`, louder towards the end
        or, `out`, towards the start. */
    struct Fade
    {
        double start = 0.0, end = 0.0, from = 0.0, to = 1.0;
        tracktion::AudioFadeCurve::Type shape = tracktion::AudioFadeCurve::linear;
        bool out = false;
        float gainAt (double at) const noexcept;
    };
    /** Message thread, before playback. */
    void setFade (const Fade&);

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
    juce::String fadesInWords() const;

    std::vector<float> table;
    /** The fade-in's part and the fade-out's; none has no length. */
    std::array<Fade, 2> fades;
    double step = 64.0, origin = 0.0, songRate = 48000.0, deviceRate = 48000.0;
};

} // namespace bl
