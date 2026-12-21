// SPDX-License-Identifier: GPL-3.0-or-later
// BuiltInPlugins: Backline's own engine plugins, registered once per Engine.
#pragma once

#include "BacklineEngine.h"

namespace bl
{

/** Call once right after making a tracktion::Engine. Without it the binder
    can't place Backline's own plugins (mono) and leaves them out. */
void registerBuiltInPlugins (tracktion::Engine&);

/** What every Backline engine is made with. Tracktion's own limits are lower
    than the song's (4 plugins on the master, 400 tracks), and it drops what
    goes over without a word; the song model already sets the real ones. */
struct EngineBehaviour : tracktion::EngineBehaviour
{
    tracktion::EditLimits getEditLimits() override
    {
        tracktion::EditLimits l;
        l.maxNumTracks = 100000;
        l.maxClipsInTrack = 1000000;
        l.maxPluginsOnClip = 64;
        l.maxPluginsOnTrack = 256;
        l.maxNumMasterPlugins = 256;
        return l;
    }
};

} // namespace bl
