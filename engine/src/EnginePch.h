// SPDX-License-Identifier: GPL-3.0-or-later
// EnginePch: the big, rarely changing headers (JUCE, Tracktion), compiled
// once per target as a precompiled header. Not the Rust bridge header: it
// changes with the bridge and would rebuild the PCH every time.
#pragma once

#include <juce_core/juce_core.h>
#include <juce_events/juce_events.h>
#include <juce_audio_devices/juce_audio_devices.h>
#include <juce_gui_basics/juce_gui_basics.h>
#include <juce_opengl/juce_opengl.h>
#include <tracktion_engine/tracktion_engine.h>
