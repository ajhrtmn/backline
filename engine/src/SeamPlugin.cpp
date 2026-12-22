// SPDX-License-Identifier: GPL-3.0-or-later
#include "SeamPlugin.h"

namespace bl
{

void SeamPlugin::initialise (const tracktion::PluginInitialisationInfo& info)
{
    // Called for every new graph, also in the middle of a jump: what was
    // heard last is kept.
    rate = info.sampleRate > 0.0 ? info.sampleRate : 48000.0;
    length = juce::jmax (1, (int) (rate * 0.005));
    for (auto& h : heard)
        h.left = juce::jmin (h.left, length);
}

void SeamPlugin::applyToBuffer (const tracktion::PluginRenderContext& fc)
{
    // Audio thread: no allocation, no locks.
    if (fc.destBuffer == nullptr || fc.bufferNumSamples <= 0 || fc.isRendering)
        return;
    if (! fc.isPlaying)
    {
        next = -1.0;
        watch = 0;
        midway = false;
        heard.fill ({});
        return;
    }
    if (expecting.exchange (false, std::memory_order_acquire))
    {
        watch = (int) (rate * 0.5);
        midway = comesIn.exchange (false, std::memory_order_relaxed) || midway;
    }
    const double at = fc.editTime.getStart().inSeconds() * rate;
    const bool moved = next >= 0.0 && std::abs (at - next) > 1.5;
    next = fc.editTime.getEnd().inSeconds() * rate;
    const int channels = juce::jmin (fc.destBuffer->getNumChannels(), most);
    for (int c = 0; c < channels; ++c)
        smooth (heard[(size_t) c], fc.destBuffer->getWritePointer (c, fc.bufferStartSample), fc.bufferNumSamples, moved || watch > 0);
    watch = juce::jmax (0, watch - fc.bufferNumSamples);
    midway = midway && watch > 0;
}

/** Jumps are in a block's first samples, and there can be two: Tracktion's
    reader plays two samples of nothing, or of the old place, before the new.
    A sound that starts out of silence isn't one, unless a clip came in
    midway: that's a drum. */
void SeamPlugin::smooth (Channel& h, float* x, int n, bool mayJump) const noexcept
{
    const auto letGo = [&h, this]
    {
        const auto part = (float) h.left-- / (float) length;
        return h.off * (0.5f - 0.5f * std::cos (juce::MathConstants<float>::pi * part));
    };
    const float most = 0.004f + 2.0f * h.step;
    mayJump = mayJump && (midway || std::abs (h.last) >= 0.001f || h.step >= 0.001f);
    float was = h.last, largest = 0.0f, off = h.left > 0 ? h.off : 0.0f;
    // What was added to the sample before, to go on from what was heard.
    if (h.left > 0)
    {
        ++h.left;
        off = letGo();
    }
    for (int i = 0; i < n; ++i)
    {
        const float in = std::isfinite (x[i]) ? x[i] : 0.0f;
        const float size = std::abs (in - was);
        if (mayJump && i < 4 && size > most)
        {
            h.off = was + off - in;
            h.left = length;
        }
        else if (i >= n - 64)
            largest = juce::jmax (largest, size);
        off = h.left > 0 ? letGo() : 0.0f;
        x[i] += off;
        was = in;
    }
    h.last = was;
    h.step = juce::jmax (largest, h.step * (1.0f - (float) juce::jmin (n, 64) / 64.0f));
}

} // namespace bl
