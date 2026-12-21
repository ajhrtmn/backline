// SPDX-License-Identifier: GPL-3.0-or-later
#include "MatchPlugin.h"

namespace bl
{

void MatchPlugin::setup (Role r, std::shared_ptr<MatchShared> s)
{
    role = r;
    shared = std::move (s);
}

float MatchPlugin::trimDb() const
{
    return shared && shared->matcher ? (*shared->matcher)->match_trim_db() : 0.0f;
}

void MatchPlugin::initialise (const tracktion::PluginInitialisationInfo& info)
{
    // Allocates: here, while the audio is set up, never while it plays.
    // Whichever half comes first makes the Matcher for both.
    if (! shared)
        return;
    const std::lock_guard<std::mutex> hold (shared->lifetime);
    if (shared->matcher && shared->rate == info.sampleRate)
        return;
    shared->rate = info.sampleRate;
    shared->matcher.emplace (matcher_new (info.sampleRate));
    (*shared->matcher)->set_matching (shared->gainMatch, shared->delta);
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
        (*shared->matcher)->rt_after (left, right, (uint32_t) fc.bufferNumSamples);
}

} // namespace bl
