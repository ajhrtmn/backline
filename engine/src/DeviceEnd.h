// SPDX-License-Identifier: GPL-3.0-or-later
// DeviceEnd: what everything you hear goes through last, right at the device:
// the guard for ears and speakers, the listening level and the test tone
// (bl-dsp guard.rs, bl-bridge guard.rs). The song, the click, previews and
// Compare are all in it. Nothing that's rendered is, and no meter sees it.
#pragma once

#include "EditBinder.h"

namespace bl
{

/** Put it on this engine's device. `ears` is the binder's. */
void guardDevice (tracktion::Engine&, const Ears& ears);

/** As often as the song's clock is looked at: if a guard shut, the track that
    did it is muted, and this says so in words. `muted`: the song changed.
    With nothing shut it costs one number read. */
BridgeBlame followGuard (Project&, const EditBinder&, int64_t nowMs);

/** Whether an open microphone would howl through the speakers in use. */
bool wouldHowl (tracktion::Engine&);

} // namespace bl
