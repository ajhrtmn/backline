// SPDX-License-Identifier: GPL-3.0-or-later
#include "MeterPlugin.h"

namespace bl
{

void MeterPlugin::setTap (std::shared_ptr<MeterTap> t, uint32_t s, bool tp)
{
    tap = std::move (t);
    slot = s;
    truePeak = tp;
}

void MeterPlugin::initialise (const tracktion::PluginInitialisationInfo& info)
{
    // Allocates the meter: done here, while the audio for it is set up.
    if (tap != nullptr)
        tap->bank->prepare_slot (slot, info.sampleRate, 2, truePeak);
}

void MeterPlugin::applyToBuffer (const tracktion::PluginRenderContext& fc)
{
    // Audio thread: read only, no allocation (bl-meters never allocates here).
    if (tap == nullptr || fc.destBuffer == nullptr || fc.bufferNumSamples <= 0)
        return;
    const auto& b = *fc.destBuffer;
    const float* left = b.getNumChannels() > 0 ? b.getReadPointer (0, fc.bufferStartSample) : nullptr;
    const float* right = b.getNumChannels() > 1 ? b.getReadPointer (1, fc.bufferStartSample) : nullptr;
    tap->bank->rt_meter (slot, left, right, (uint32_t) fc.bufferNumSamples);
}

} // namespace bl
