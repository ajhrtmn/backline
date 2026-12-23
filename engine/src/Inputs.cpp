// SPDX-License-Identifier: GPL-3.0-or-later
#include "Inputs.h"

namespace te = tracktion;

namespace bl
{

/** The device's channels that are switched on, in order. A block has only
    those, one after the other. */
static std::vector<int> switchedOn (const juce::BigInteger& active, int channels)
{
    std::vector<int> on;
    for (int c = 0; c < channels; ++c)
        if (active[c])
            on.push_back (c);
    return on;
}

static juce::String channelsNamed (const char* what, int first, int channels)
{
    juce::String s (what);
    s << " " << first + 1;
    if (channels > 1)
        s << "-" << first + channels;
    return s;
}

juce::String inputName (int first, int channels)
{
    return channelsNamed ("In", first, channels);
}

void describeInputs (std::vector<te::WaveDeviceDescription>& all, juce::AudioIODevice& device)
{
    const auto on = switchedOn (device.getActiveInputChannels(), device.getInputChannelNames().size());
    for (size_t i = 0; i < on.size(); ++i)
    {
        all.emplace_back (inputName (on[i], 1), (int) i, -1, true);
        if (i + 1 < on.size() && on[i + 1] == on[i] + 1)
            all.emplace_back (inputName (on[i], 2), (int) i, (int) i + 1, true);
    }
}

void describeOutputs (std::vector<te::WaveDeviceDescription>& all, juce::AudioIODevice& device)
{
    const auto on = switchedOn (device.getActiveOutputChannels(), device.getOutputChannelNames().size());
    for (size_t i = 0; i < on.size(); i += 2)
    {
        const bool pair = i + 1 < on.size();
        auto name = channelsNamed ("Out", on[i], 1);
        if (pair)
            name << "-" << on[i + 1] + 1;
        all.emplace_back (name, (int) i, pair ? (int) i + 1 : -1, true);
    }
}

juce::String whyNoInput (te::Engine& engine, const juce::String& track, int first, int channels)
{
    auto* device = engine.getDeviceManager().deviceManager.getCurrentAudioDevice();
    const auto there = device != nullptr ? device->getInputChannelNames().size() : 0;
    if (there == 0)
        return "There's no audio input to record from. Pick one in File > Audio Settings.";
    const auto listens = "\"" + track + "\" listens to " + inputName (first, channels);
    if (first + channels > there)
        return listens + ", and this device has " + (there == 1 ? juce::String ("one input") : juce::String (there) + " inputs") + ". Pick another in the inspector.";
    for (int c = first; c < first + channels; ++c)
        if (! device->getActiveInputChannels()[c])
            return listens + ", which is switched off in File > Audio Settings.";
    return {};
}

} // namespace bl
