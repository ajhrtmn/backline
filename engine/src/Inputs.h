// Backline — what the engine calls the audio device's inputs and outputs.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineEngine.h"

namespace bl
{

/** Tracktion makes an input of each channel, or of each fixed pair. A track
    of ours listens to any channel or any two neighbours ("3", "2-3"), so the
    engine gets one input for each of those, all there at once: choosing
    another input never opens the device again. Channels count from 0 and are
    the device's own, whichever of them are switched on in Audio Settings. */
void describeInputs (std::vector<tracktion::WaveDeviceDescription>&, juce::AudioIODevice&);
/** Pairs, and one by itself if there's one left over. */
void describeOutputs (std::vector<tracktion::WaveDeviceDescription>&, juce::AudioIODevice&);

/** "In 3", "In 3-4": as the song says it. */
juce::String inputName (int first, int channels);

/** Why a track can't listen there, in words; empty if it can. */
juce::String whyNoInput (tracktion::Engine&, const juce::String& track, int first, int channels);

} // namespace bl
