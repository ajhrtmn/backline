// SPDX-License-Identifier: GPL-3.0-or-later
// SeamPlugin: first on every audio track. Where the sound jumps (a new
// tempo moves the playhead, or a clip goes on in another file), the size of
// the jump is taken out and let go over a few milliseconds.
#pragma once

#include "BacklineEngine.h"

#include <array>

namespace bl
{

/** Smooths the jumps the engine itself makes in a recording, before the
    inserts hear them. Tracktion goes straight from one sample to the next
    there, which clicks. The new sound keeps its shape, so a drum right
    after the jump keeps its attack; everything else passes untouched. */
class SeamPlugin : public tracktion::Plugin
{
public:
    static const char* getPluginName() { return "Seam"; }
    static inline const char* xmlTypeName = "bl_seam";

    explicit SeamPlugin (tracktion::PluginCreationInfo info) : tracktion::Plugin (info) {}
    ~SeamPlugin() override { notifyListenersOfDeletion(); }

    /** The track's clips are being changed: smooth the next
        jump, if one comes. `midway`: a clip comes in at a place past its
        start, so a sound that starts out of silence is a jump too. Any
        thread. */
    void expectJump (bool midway) noexcept
    {
        if (midway)
            comesIn.store (true, std::memory_order_relaxed);
        expecting.store (true, std::memory_order_release);
    }

    /** Whether the track is part of what's played though nothing on it can
        sound: its plugins' delay counts for the whole song then. True if
        that's a change. Message thread. */
    bool stay (bool shouldStay) noexcept             { return std::exchange (stays, shouldStay) != shouldStay; }
    bool producesAudioWhenNoAudioInput() override    { return stays; }

    juce::String getName() const override           { return getPluginName(); }
    juce::String getPluginType() override            { return xmlTypeName; }
    juce::String getSelectableDescription() override { return getName(); }
    bool canBeAddedToClip() override                 { return false; }
    bool needsConstantBufferSize() override          { return false; }

    void initialise (const tracktion::PluginInitialisationInfo&) override;
    void deinitialise() override {}
    void applyToBuffer (const tracktion::PluginRenderContext&) override;

private:
    static constexpr int most = 8;
    struct Channel
    {
        float last = 0, step = 0; // as it came in; `step`: the largest lately
        float off = 0;            // the jump being let go of
        int left = 0;             // for so many samples more
    };
    std::atomic<bool> expecting { false }, comesIn { false };
    bool stays = false;
    // The audio thread's.
    std::array<Channel, most> heard {};
    double rate = 48000.0, next = -1.0;
    int length = 240, watch = 0;
    bool midway = false;

    void smooth (Channel&, float* x, int n, bool mayJump) const noexcept;
};

} // namespace bl
