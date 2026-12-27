// SPDX-License-Identifier: GPL-3.0-or-later
#include "PreviewPlugin.h"

namespace bl
{

void PreviewPlugin::initialise (const tracktion::PluginInitialisationInfo& info)
{
    rate = info.sampleRate;
    // A render sets plugins up at its own rate; only what's heard counts.
    if (deck != nullptr && ! edit.isRendering())
        deck->deck->prepare (rate);
}

void PreviewPlugin::applyToBuffer (const tracktion::PluginRenderContext& fc)
{
    // Audio thread: no allocation, locks or logging; the Rust side never
    // frees here either.
    if (deck == nullptr || fc.isRendering || fc.destBuffer == nullptr || fc.bufferNumSamples <= 0)
        return;
    const auto start = fc.editTime.getStart().inSeconds();
    deck->hands->rt_stamp (fc.isPlaying ? start : -1.0, fc.editTime.getLength().inSeconds());
    auto& b = *fc.destBuffer;
    float* left = b.getNumChannels() > 0 ? b.getWritePointer (0, fc.bufferStartSample) : nullptr;
    float* right = b.getNumChannels() > 1 ? b.getWritePointer (1, fc.bufferStartSample) : nullptr;
    const auto song = fc.isPlaying ? juce::jmax<int64_t> (0, std::llround (start * rate))
                                   : int64_t (-1);
    // The time is the sound's own, with the song's delay taken off already
    // (PluginNode's automationAdjustmentTime): below 0 until it's come through.
    deck->hearing->rt_hear (left, right, (uint32_t) fc.bufferNumSamples, std::llround (start * rate), fc.isPlaying);
    deck->deck->rt_preview (left, right, (uint32_t) fc.bufferNumSamples, song);
}

} // namespace bl
