// SPDX-License-Identifier: GPL-3.0-or-later
#include "MatchPlugin.h"

namespace bl
{

void MatchPlugin::setup (Role r, std::shared_ptr<MatchShared> s)
{
    role = r;
    shared = std::move (s);
}

void MatchShared::set (const BridgeInsert& ins)
{
    const std::lock_guard<std::mutex> hold (lifetime);
    mix = ins.mix;
    gainMatch = ins.gain_match;
    delta = ins.delta;
    if (matcher)
    {
        (*matcher)->set_mix (mix);
        (*matcher)->set_matching (gainMatch, delta);
    }
}

void MatchShared::setBypassed (bool b)
{
    const std::lock_guard<std::mutex> hold (lifetime);
    bypassed = b;
    if (matcher)
        (*matcher)->set_bypass (b);
}

bool MatchShared::isIdle() const
{
    return ! gainMatch && ! delta && mix >= 100.0f && lanes->describe().empty();
}

void MatchShared::prepare (double sampleRate, int blockSize)
{
    // Allocates: here, while the audio is set up, never while it plays.
    // Whichever half comes first makes the Matcher for both; the second, set
    // up after the plugin, knows how late that really is.
    const std::lock_guard<std::mutex> hold (lifetime);
    const auto seconds = plugin != nullptr ? plugin->getLatencySeconds() : 0.0;
    const auto frames = std::isfinite (seconds) ? juce::jlimit (0.0, 4.0e9, std::round (seconds * sampleRate)) : 0.0;
    const auto late = (uint32_t) frames;
    if (matcher && juce::approximatelyEqual (rate, sampleRate) && blockSize <= block)
    {
        (*matcher)->set_late (late);
        return;
    }
    rate = sampleRate;
    block = juce::jmax (1, blockSize);
    matcher.emplace (matcher_new (rate, late, (uint32_t) block));
    (*matcher)->set_mix (mix);
    (*matcher)->set_matching (gainMatch, delta);
    (*matcher)->set_bypass (bypassed);
    (*matcher)->set_lanes (*lanes);
    if (std::exchange (joins, false))
        (*matcher)->joins();
}

juce::String MatchPlugin::describe() const
{
    juce::String out (role == Role::tap ? "tap" : "trim");
    if (shared)
    {
        if (shared->mix < 100.0f)
            out << " blend " << juce::String (shared->mix, 2);
        out << (shared->gainMatch ? " matched" : "") << (shared->delta ? " delta" : "") << toJuce (shared->lanes->describe());
    }
    return out;
}

float MatchPlugin::trimDb() const
{
    return shared && shared->matcher ? (*shared->matcher)->match_trim_db() : 0.0f;
}

void MatchPlugin::initialise (const tracktion::PluginInitialisationInfo& info)
{
    if (shared)
        shared->prepare (info.sampleRate, info.blockSizeSamples);
}

void MatchPlugin::initialiseWithoutStopping (const tracktion::PluginInitialisationInfo& info)
{
    initialise (info);
}

void MatchPlugin::reset()
{
    if (shared && shared->matcher)
        (*shared->matcher)->reset_soon();
}

void MatchPlugin::applyToBuffer (const tracktion::PluginRenderContext& fc)
{
    // Audio thread: no allocation, locks or logging.
    if (! shared || ! shared->matcher || fc.destBuffer == nullptr || fc.bufferNumSamples <= 0)
        return;
    auto& b = *fc.destBuffer;
    if (b.getNumChannels() < 1)
        return;
    float* left = b.getWritePointer (0, fc.bufferStartSample);
    float* right = b.getNumChannels() > 1 ? b.getWritePointer (1, fc.bufferStartSample) : nullptr;
    if (role == Role::tap)
        (*shared->matcher)->rt_before (left, right, (uint32_t) fc.bufferNumSamples);
    else
    {
        // A lane is read where the song is, stopped or not.
        (*shared->matcher)->rt_place ((int64_t) std::llround (fc.editTime.getStart().inSeconds() * shared->rate), fc.isPlaying || fc.isRendering);
        (*shared->matcher)->rt_after (left, right, (uint32_t) fc.bufferNumSamples);
    }
}

} // namespace bl
