// SPDX-License-Identifier: GPL-3.0-or-later
#include "BuiltInPlugins.h"
#include "MonoPlugin.h"

namespace bl
{

void registerBuiltInPlugins (tracktion::Engine& engine)
{
    engine.getPluginManager().createBuiltInType<MonoPlugin>();
}

} // namespace bl
