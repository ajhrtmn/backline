// Backline — play, stop, record and the playhead, for whichever window asks.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "Recorder.h"

namespace bl
{

/** The song's transport. It refuses in words what the engine would do
    silently or not at all (play with no audio device, move the playhead
    while recording), and notices a device that goes away while playing.

    When the list of devices changes (a keyboard plugged in, an interface set
    up again), Tracktion rebuilds its connections: that stops the song without
    a word, and deletes a take being recorded. So playing carries on from
    where it was; and while recording, the look for new MIDI devices waits,
    and an audio device that stops or restarts ends the take, kept, before
    Tracktion gets to it.

    Positions are song samples. Message thread only. */
class Transport : private juce::ChangeListener
{
public:
    Transport (tracktion::Edit&, Recorder&);
    ~Transport() override;

    struct State
    {
        int64_t position = 0;
        bool playing = false, recording = false;
        /** Punched in while playing: Record ends that, and the song plays on. */
        bool byHand = false;
        /** The stretch being recorded, in song samples; `recordTo` is -1 for no end. */
        int64_t recordFrom = 0, recordTo = -1;
        /** Before it: counting in. */
        bool countingIn = false;
        bool operator== (const State& o) const { return position == o.position && playing == o.playing && recording == o.recording && byHand == o.byHand && recordFrom == o.recordFrom && recordTo == o.recordTo && countingIn == o.countingIn; }
        bool operator!= (const State& o) const { return ! operator== (o); }
    };

    /** Each returns an empty string when done, else why not.
        `play` listens on what Record would record now, for a punch by hand;
        `record` starts there, or while playing punches in, and out again.
        `onto` is which tracks (`Project::record_onto`), `notes` those whose
        notes the window writes down. */
    juce::String play (const Project&, const rust::Vec<rust::String>& onto = {});
    juce::String record (const Project&, const rust::Vec<rust::String>& onto, const rust::Vec<rust::String>& notes = {});
    /** Move the playhead: before the start is the start, and past the
        longest song there can be is its end. */
    juce::String moveTo (int64_t sample, double songRate);

    /** Stop playing, or stop recording and keep the takes. */
    void stop();
    /** The recording ends, and the song plays on. */
    void punchOut (const Project&);

    /** Where things are now. Call it regularly (each tick of a timer): it's
        also how a device that went away is noticed, through `onLost`. */
    State poll (double songRate);

    /** Playback or recording stopped by itself: why, in words. */
    std::function<void (const juce::String&)> onLost;
    /** The device doesn't answer any more; it's about to be started again. */
    std::function<void()> onStalled;
    /** Milliseconds, the computer's sleep among them; a test has its own. */
    std::function<double()> clock;

    bool isBusy() const;

private:
    tracktion::Edit& edit;
    Recorder& recorder;
    Cycle& cycle;
    /** When the playhead last moved while playing, and where it was. */
    double movedAt = 0, lastPoll = 0, lastSeconds = 0;

    /** Where a recording punches out, and where it stops, by itself (seconds
        into the song; never: none). */
    /** From where to where the recording goes, in song samples. */
    std::pair<int64_t, int64_t> recorded { 0, -1 };
    std::optional<double> recordTo, stopAt;
    /** Where a count-in leads: stopped before that, the playhead is there. */
    std::optional<double> countedTo;

    /** Playing was asked for and nobody has stopped it since. */
    bool wanted = false;
    /** When the engine stopped by itself, when its devices last changed, and
        how often it has been set going again since it last ran properly. */
    double stoppedAt = 0, devicesChangedAt = -1.0e9;
    int resumes = 0;
    /** The device was started again, and the playhead hasn't moved since. */
    bool restarted = false;
    double restartedAt = -1.0e9;
    /** By `clock`, and what the device had played, at the last poll. */
    double lastClock = 0, lastStream = 0;

    /** Hears the audio device stop or restart, only while recording: an
        extra callback costs the audio thread a little. */
    struct DeviceWatch;
    std::shared_ptr<DeviceWatch> watch;
    int midiScanSeconds = 0;

    bool hasDevice() const;
    bool restartDevice();
    bool slept() const;
    void goFrom (tracktion::TimePosition);
    void endRecording();
    bool carryOn (double now);
    void guardTake();
    void releaseTake();
    void interrupted();
    void changeListenerCallback (juce::ChangeBroadcaster*) override;
};

} // namespace bl
