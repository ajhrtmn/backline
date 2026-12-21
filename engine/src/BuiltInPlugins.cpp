// SPDX-License-Identifier: GPL-3.0-or-later
#include "BuiltInPlugins.h"
#include "ClipGainPlugin.h"
#include "DspPlugin.h"
#include "InstrumentPlugin.h"
#include "MatchPlugin.h"
#include "MeterPlugin.h"
#include "MonoPlugin.h"
#include "PreviewPlugin.h"

namespace bl
{

void registerBuiltInPlugins (tracktion::Engine& engine)
{
    engine.getPluginManager().createBuiltInType<MonoPlugin>();
    engine.getPluginManager().createBuiltInType<MeterPlugin>();
    engine.getPluginManager().createBuiltInType<PreviewPlugin>();
    engine.getPluginManager().createBuiltInType<DspPlugin>();
    engine.getPluginManager().createBuiltInType<InstrumentPlugin>();
    engine.getPluginManager().createBuiltInType<MatchPlugin>();
    engine.getPluginManager().createBuiltInType<ClipGainPlugin>();
   #if TRACKTION_AIR_WINDOWS
    // Airwindows' effects (MIT): Tracktion wraps them but leaves the
    // registering to the host.
    engine.getPluginManager().initialiseAirWindows();
   #endif
}

} // namespace bl
