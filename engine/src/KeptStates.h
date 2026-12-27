// Installed plugins' settings between the engine and the song's folder
// (ADR-0006): the engine has the plugins, the project has the files.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include "EditBinder.h"

namespace bl
{
/** Reads a kept state from the project's folder. The project has to outlive it. */
EditBinder::StateLoader stateLoaderFor (const Project&);

/** Keeps every installed plugin's settings with the song, when it has a
    folder. A plugin whose own settings couldn't be loaded is left out: what
    it has now are its defaults, and the song would forget the real ones.
    True if any were kept. */
bool keepPluginStates (Project&, EditBinder&);
} // namespace bl
