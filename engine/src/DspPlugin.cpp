// SPDX-License-Identifier: GPL-3.0-or-later
#include "DspPlugin.h"

namespace bl
{

void DspPlugin::setup (const juce::String& k, std::vector<float> v)
{
    kind = k;
    displayName = k.substring (0, 1).toUpperCase() + k.substring (1);
    values = std::move (v);
    // Its delay before it's set up to play (low latency mode asks then):
    // a probe at 48 kHz with these values. Message thread; may allocate.
    try
    {
        auto probe = dsp_new (kind.toStdString(), 48000.0);
        for (size_t i = 0; i < values.size(); ++i)
            probe->set_param ((uint32_t) i, values[i]);
        expectedLatency = (double) probe->latency_samples() / 48000.0;
    }
    catch (...)
    {
        expectedLatency = 0;
    }
}

void DspPlugin::setValue (size_t index, float value)
{
    if (index < values.size())
        values[index] = value;
    if (dsp)
        (*dsp)->set_param ((uint32_t) index, value);
}

juce::String describeModulators (const std::vector<BridgeModulator>& modulators)
{
    juce::String out;
    for (const auto& m : modulators)
    {
        out << " ~" << toJuce (m.kind);
        for (auto v : m.values)  out << " " << juce::String (v, 4);
        for (size_t k = 0; k < m.targets.size() && k < m.depths.size(); ++k)
            out << " " << (int) m.targets[k] << "*" << juce::String (m.depths[k], 4);
    }
    return out;
}

juce::String DspPlugin::describe() const
{
    juce::String out (kind);
    for (auto v : values)
        out << " " << juce::String (v, 4);
    if (mix < 100.0f)
        out << " blend " << juce::String (mix, 2);
    out << (gainMatch ? " matched" : "") << (deltaListen ? " delta" : "") << (leftOut ? " left out" : "") << describeModulators (modulators) << toJuce (lanes->describe());
    return out;
}

void DspPlugin::setModulators (std::vector<BridgeModulator> m)
{
    modulators = std::move (m);
}

void DspPlugin::setMix (float percent)
{
    mix = percent;
    if (dsp)
        (*dsp)->set_mix (mix);
}

void DspPlugin::setMatching (bool m, bool d)
{
    gainMatch = m;
    deltaListen = d;
    if (dsp)
        (*dsp)->set_matching (m, d);
}

void DspPlugin::setBypassed (bool b)
{
    bypassed = b;
    if (dsp)
        (*dsp)->set_bypass (b);
}

double DspPlugin::getLatencySeconds()
{
    return dsp && rate > 0 ? (double) (*dsp)->latency_samples() / rate : expectedLatency;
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
        (*dsp)->set_mix (mix);
        (*dsp)->set_matching (gainMatch, deltaListen);
        (*dsp)->set_bypass (bypassed);
        if (clock)
            (*dsp)->set_clock (**clock);
        (*dsp)->set_lanes (*lanes);
        for (const auto& m : modulators)
        {
            try { (*dsp)->add_modulator (m); }
            catch (const std::exception& e)
            {
                // From a newer song: its settings stay where they're set.
                log_warn (("modulator on \"" + kind + "\": " + e.what()).toStdString());
            }
        }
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

void DspPlugin::getChannelNames (juce::StringArray* ins, juce::StringArray* outs)
{
    tracktion::Plugin::getChannelNames (ins, outs);
    if (ins != nullptr && isKeyable())
    {
        while (ins->size() < 2)
            ins->add (ins->isEmpty() ? "Left" : "Right");
        ins->add ("Key left");
        ins->add ("Key right");
    }
}

void DspPlugin::applyToBuffer (const tracktion::PluginRenderContext& fc)
{
    // Audio thread: the Rust processor never allocates, locks or panics.
    if (! dsp || fc.destBuffer == nullptr || fc.bufferNumSamples <= 0)
        return;
    // Modulators keep time with the song; stopped, they run on freely, and
    // lanes hold what they say where it stands.
    (*dsp)->rt_place ((int64_t) std::llround (fc.editTime.getStart().inSeconds() * rate), fc.isPlaying || fc.isRendering);
    auto& b = *fc.destBuffer;
    const int chans = b.getNumChannels();
    float* left = chans > 0 ? b.getWritePointer (0, fc.bufferStartSample) : nullptr;
    float* right = chans > 1 ? b.getWritePointer (1, fc.bufferStartSample) : nullptr;
    // A sidechain arrives on channels 3 and 4 (Tracktion sums it in when
    // the plugin has a source); it is listened to, never passed on.
    lastChannels.store (chans, std::memory_order_relaxed);
    keyedNow.store (chans > 2 && getSidechainSourceID().isValid(), std::memory_order_relaxed);
    if (chans > 2 && getSidechainSourceID().isValid())
    {
        const float* keyLeft = b.getReadPointer (2, fc.bufferStartSample);
        const float* keyRight = chans > 3 ? b.getReadPointer (3, fc.bufferStartSample) : nullptr;
        (*dsp)->rt_process_keyed (left, right, keyLeft, keyRight, (uint32_t) fc.bufferNumSamples);
    }
    else
    {
        (*dsp)->rt_process (left, right, (uint32_t) fc.bufferNumSamples);
    }
    for (int c = 2; c < chans; ++c)
        b.clear (c, fc.bufferStartSample, fc.bufferNumSamples);
}

} // namespace bl
