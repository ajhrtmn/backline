// Backline — play, stop, record and the playhead, for whichever window asks.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "Recorder.h"

namespace bl
{

/** The song's transport. It refuses in words what the engine would do
    silently or not at all (play with no audio device, move the playhead
    while recording), and notices a device that goes away while playing.
    Positions are song samples. Message thread only. */
class Transport
{
public:
    Transport (tracktion::Edit&, Recorder&);

    struct State
    {
        int64_t position = 0;
        bool playing = false, recording = false;
        bool operator== (const State& o) const { return position == o.position && playing == o.playing && recording == o.recording; }
        bool operator!= (const State& o) const { return ! operator== (o); }
    };

    /** Each returns an empty string when done, else why not. */
    juce::String play();
    juce::String record (const Project&);
    /** Move the playhead: before the start is the start, and past the
        longest song there can be is its end. */
    juce::String moveTo (int64_t sample, double songRate);

    /** Stop playing, or stop recording and keep the takes. */
    void stop();

    /** Where things are now. Call it regularly (each tick of a timer): it's
        also how a device that went away is noticed, through `onLost`. */
    State poll (double songRate);

    /** Playback stopped by itself: why, in words. */
    std::function<void (const juce::String&)> onLost;

    bool isBusy() const;

private:
    tracktion::Edit& edit;
    Recorder& recorder;
    /** When the playhead last moved while playing, and where it was. */
    double movedAt = 0, lastPoll = 0, lastSeconds = 0;

    bool hasDevice() const;
};

} // namespace bl
