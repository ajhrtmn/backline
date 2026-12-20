// SPDX-License-Identifier: GPL-3.0-or-later
#include "MonoPlugin.h"

namespace bl
{

void MonoPlugin::applyToBuffer (const tracktion::PluginRenderContext& fc)
{
    // Audio thread: no allocation, no locks; a mono buffer is already mono.
    if (fc.destBuffer == nullptr || fc.destBuffer->getNumChannels() < 2)
        return;
    auto* l = fc.destBuffer->getWritePointer (0, fc.bufferStartSample);
    auto* r = fc.destBuffer->getWritePointer (1, fc.bufferStartSample);
    for (int i = 0; i < fc.bufferNumSamples; ++i)
    {
        const float m = 0.5f * (l[i] + r[i]);
        l[i] = m;
        r[i] = m;
    }
}

} // namespace bl
