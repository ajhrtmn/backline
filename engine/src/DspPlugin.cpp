// SPDX-License-Identifier: GPL-3.0-or-later
#include "DspPlugin.h"

namespace bl
{

void DspPlugin::setup (const juce::String& k, std::vector<float> v)
{
    kind = k;
    displayName = k.substring (0, 1).toUpperCase() + k.substring (1);
    values = std::move (v);
}

void DspPlugin::setValue (size_t index, float value)
{
    if (index < values.size())
        values[index] = value;
    if (dsp)
        (*dsp)->set_param ((uint32_t) index, value);
}

void DspPlugin::setMatching (bool m, bool d)
{
    gainMatch = m;
    deltaListen = d;
    if (dsp)
        (*dsp)->set_matching (m, d);
}

double DspPlugin::getLatencySeconds()
{
    return dsp && rate > 0 ? (double) (*dsp)->latency_samples() / rate : 0.0;
}

void DspPlugin::initialise (const tracktion::PluginInitialisationInfo& info)
{
    // Allocates: here, while the audio for it is set up, never while it plays.
    if (dsp && rate == info.sampleRate)
        return;
    rate = info.sampleRate;
    dsp.reset();
    try
    {
        dsp.emplace (dsp_new (kind.toStdString(), rate));
        for (size_t i = 0; i < values.size(); ++i)
            (*dsp)->set_param ((uint32_t) i, values[i]);
        (*dsp)->set_matching (gainMatch, deltaListen);
    }
    catch (const std::exception& e)
    {
        // An unknown kind (a newer song): it passes audio through untouched.
        log_warn (("built-in plugin \"" + kind + "\": " + e.what()).toStdString());
    }
}

void DspPlugin::reset()
{
    if (dsp)
        (*dsp)->reset_soon();
}

void DspPlugin::applyToBuffer (const tracktion::PluginRenderContext& fc)
{
    // Audio thread: the Rust processor never allocates, locks or panics.
    if (! dsp || fc.destBuffer == nullptr || fc.bufferNumSamples <= 0)
        return;
    auto& b = *fc.destBuffer;
    float* left = b.getNumChannels() > 0 ? b.getWritePointer (0, fc.bufferStartSample) : nullptr;
    float* right = b.getNumChannels() > 1 ? b.getWritePointer (1, fc.bufferStartSample) : nullptr;
    (*dsp)->rt_process (left, right, (uint32_t) fc.bufferNumSamples);
}

} // namespace bl
