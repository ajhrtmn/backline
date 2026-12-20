// SPDX-License-Identifier: GPL-3.0-or-later
// BuiltInPlugins: Backline's own engine plugins, registered once per Engine.
#pragma once

#include "BacklineEngine.h"

namespace bl
{

/** Call once right after making a tracktion::Engine. Without it the binder
    can't place Backline's own plugins (mono) and leaves them out. */
void registerBuiltInPlugins (tracktion::Engine&);

} // namespace bl
