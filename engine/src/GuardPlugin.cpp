// SPDX-License-Identifier: GPL-3.0-or-later
#include "GuardPlugin.h"

namespace bl
{

void checkStrip (const StripGuard& guard, const tracktion::PluginRenderContext& fc, double rate)
{
    if (fc.isRendering || fc.destBuffer == nullptr || fc.bufferNumSamples <= 0 || fc.destBuffer->getNumChannels() <= 0)
        return;
    auto& b = *fc.destBuffer;
    guard.rt_check (b.getWritePointer (0, fc.bufferStartSample),
                    b.getNumChannels() > 1 ? b.getWritePointer (1, fc.bufferStartSample) : nullptr,
                    (uint32_t) fc.bufferNumSamples, rate);
}

void GuardPlugin::applyToBuffer (const tracktion::PluginRenderContext& fc)
{
    if (guard)
        checkStrip (**guard, fc, rate);
}

} // namespace bl
