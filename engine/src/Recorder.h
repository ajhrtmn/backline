// Backline — recording into armed tracks.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "EditBinder.h"

namespace bl
{

/** Records into the project's armed tracks.

    Tracktion does the recording: each armed track gets the first enabled
    audio input, and takes are written into the project's `Project/Recording`
    folder. When recording stops, the finished takes are handed to `onTakes`,
    and the application brings each one into the song with
    `Project::add_recorded_take` (BWF-stamped, moved into Audio Files, placed
    on the track) and rebinds; the CRDT stays the only source of truth.

    The metronome and count-in come from the song's settings, applied by
    EditBinder.
*/
class Recorder : private tracktion::TransportControl::Listener
{
public:
    Recorder (tracktion::Edit&, EditBinder&);
    ~Recorder() override;

    struct Take
    {
        juce::String nodeId;      // the track it was recorded on
        juce::File file;          // where Tracktion wrote it
        int64_t startSample = 0;  // in project samples
        juce::String date, time;  // when recording began ("yyyy-mm-dd", "hh:mm:ss")
    };

    /** Start recording. Returns an empty string when recording started, else
        why it couldn't, in words a musician can act on. Message thread only. */
    juce::String start (const Project&);

    /** Stop recording and keep the takes (they arrive through onTakes).
        During the count-in there is nothing to keep yet. */
    void stop();

    /** From `start` on, which is a moment before the engine's transport is. */
    bool isRecording() const;

    /** The song's nodes the running take is going into (empty: no take). The
        engine must not lose their tracks until it has ended. */
    std::vector<juce::String> getRecordingNodes() const;

    /** After a take: the inputs let go of the tracks, so they aren't heard
        through them any more. Nothing while recording. */
    void releaseInputs();

    /** Called on the message thread once the takes of a recording are written. */
    std::function<void (std::vector<Take>)> onTakes;

    /** Hand over finished takes now instead of in a moment: call after
        `stop` when the song is about to close, so they go into it. */
    void flush();

    /** Why recording can't start right now (empty if it can). Changes nothing. */
    juce::String whyNot (const Project&) const;

private:
    tracktion::Edit& edit;
    EditBinder& binder;
    std::map<tracktion::EditItemID, juce::String> nodeForTrack;
    bool starting = false; // recording begins with the next message
    int64_t projectRate = 48000;
    juce::String startDate, startTime;
    std::vector<Take> finished; // not yet handed over
    std::shared_ptr<bool> alive = std::make_shared<bool> (true);

    tracktion::InputDeviceInstance* firstAudioInput() const;
    void recordingStarted (tracktion::SyncPoint, std::optional<tracktion::TimeRange>) override;
    void recordingFinished (tracktion::InputDeviceInstance&, tracktion::EditItemID,
                            const juce::ReferenceCountedArray<tracktion::Clip>&) override;
};

} // namespace bl
