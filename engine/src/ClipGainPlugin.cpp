// SPDX-License-Identifier: GPL-3.0-or-later
#include "ClipGainPlugin.h"

namespace bl
{

void ClipGainPlugin::setLine (std::vector<float> gains, int64_t s, int64_t o, double rate)
{
    table = std::move (gains);
    for (auto& g : table)
        g = std::isfinite (g) ? juce::jlimit (0.0f, 16.0f, g) : 0.0f;
    step = (double) std::max<int64_t> (1, s);
    origin = (double) o;
    songRate = rate > 0.0 ? rate : 48000.0;
}

void ClipGainPlugin::setFade (const Fade& f)
{
    fades[f.out ? 1 : 0] = f;
}

float ClipGainPlugin::Fade::gainAt (double at) const noexcept
{
    // As Tracktion's own: the first sample is at the curve's very start.
    const double along = juce::jlimit (0.0, 1.0, (at - start) / (end - start));
    return tracktion::AudioFadeCurve::alphaToGainForType (shape, (float) (from + (to - from) * (out ? 1.0 - along : along)));
}

void ClipGainPlugin::initialise (const tracktion::PluginInitialisationInfo& info)
{
    deviceRate = info.sampleRate > 0.0 ? info.sampleRate : 48000.0;
}

juce::String ClipGainPlugin::fadesInWords() const
{
    juce::String s;
    for (const auto& f : fades)
        if (f.end > f.start)
            s << (f.out ? " out " : " in ") << (int) f.shape << " " << f.start << ".." << f.end << " part " << f.from << ".." << f.to;
    return s;
}

juce::String ClipGainPlugin::describe() const
{
    double sum = 0;
    for (size_t k = 0; k < table.size(); ++k)
        sum += (double) table[k] * (double) (k % 97 + 1);
    return juce::String ((int) table.size()) + " from " + juce::String (origin, 1) + " by " + juce::String (step, 1)
         + " sum " + juce::String (sum, 3) + fadesInWords();
}

float ClipGainPlugin::gainAt (double at) const noexcept
{
    if (table.empty())
        return 1.0f;
    const double pos = juce::jlimit (0.0, (double) (table.size() - 1), (at - origin) / step);
    const auto k = (size_t) pos;
    const auto next = std::min (k + 1, table.size() - 1);
    const auto f = (float) (pos - (double) k);
    return table[k] + (table[next] - table[k]) * f;
}

void ClipGainPlugin::applyToBuffer (const tracktion::PluginRenderContext& fc)
{
    // Audio thread: reads what was set only; no allocation, no locks.
    if (fc.destBuffer == nullptr)
        return;
    const double first = fc.editTime.getStart().inSeconds() * songRate;
    const double perSample = songRate / deviceRate;
    const int channels = fc.destBuffer->getNumChannels();
    for (int i = 0; i < fc.bufferNumSamples; ++i)
    {
        const double at = first + i * perSample;
        float g = gainAt (at);
        for (const auto& f : fades)
            if (f.end > f.start && at > f.start - 0.5 && at < f.end - 0.5)
                g *= f.gainAt (at);
        for (int c = 0; c < channels; ++c)
            fc.destBuffer->getWritePointer (c, fc.bufferStartSample)[i] *= g;
    }
}

} // namespace bl
