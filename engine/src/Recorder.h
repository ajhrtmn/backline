// Backline — recording what's played, take by take.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "EditBinder.h"
#include "Usage.h"

namespace bl
{

/** Hands the audio input to the recorder (bl-record, ADR-0013) and tells it
    where the song is. Each track gets its own input (Inputs.h) and one file,
    however often the song goes round or is punched in and out; which
    part of it goes where is worked out from the engine's own sample count.
    Tracktion doesn't record: it only counts in and clicks.

    While a song with something armed plays, the recorder listens, so a punch
    by hand has everything from the moment the key went down. What nobody
    punched into is thrown away.

    Finished recordings go to `onRecorded` once they're on the disk, and the
    application brings them into the song with `Project::add_capture`.

    Message thread only. */
class Recorder : private tracktion::TransportControl::Listener
{
public:
    Recorder (tracktion::Edit&, EditBinder&);
    ~Recorder() override;

    /** Record from a stop: the plan says from where, and round what. Empty
        when it's going, else why not, in words a musician can act on. */
    juce::String start (const Project&, const rust::Vec<rust::String>& nodes, const BridgeRecordPlan&, const rust::Vec<rust::String>& notes = {});

    /** The song plays: listen, for a punch by hand onto these. A recorder
        that can't (no folder, no input) says nothing until it's asked to. */
    void listen (const Project&, const rust::Vec<rust::String>& nodes);
    /** Punch in or out by hand while the song plays. */
    juce::String punchIn (const Project&, const rust::Vec<rust::String>& nodes, const rust::Vec<rust::String>& notes = {});
    void punchOut (const Project&);

    /** The song has changed: whether each track is heard while it records
        may have, too. Changes only the inputs that differ. */
    void followMonitors (const Project&);

    /** The recording, or the listening, ends here. The song plays on. */
    void finish();

    /** Call regularly: hands over what's on the disk, and gives why a
        recording can't go on (the disk is full), or "". */
    juce::String poll();
    /** Hand over everything now, waiting for the disk: before the song
        closes. The last of the input has this long to come. */
    void flush (int inputMs = 2000);

    bool isRecording() const   { return state == State::recording || state == State::punchedIn; }
    bool isPunchedIn() const   { return state == State::punchedIn; }
    Cycle& getCycle() const    { return binder.getCycle(); }
    /** How long after a place has been played it's still being heard back:
        a recording that ends there needs this much more. */
    tracktion::TimeDuration getLateness() const;

    /** What to say about the recording now, the most urgent first; nothing
        while there's none. Ten times a second is often enough. */
    rust::Vec<BridgeWord> words (const AroundWatch::Reading&) const;

    /** The song's nodes being recorded (empty: none). The engine must not
        lose their tracks until it has ended. Those that only record notes
        (the window writes them down) are among them. */
    std::vector<juce::String> getRecordingNodes() const;
    /** Those that only record notes. */
    const std::vector<juce::String>& getNoteNodes() const { return playedOn; }
    /** What to draw: the recording under way, or the last one that isn't in
        the song yet. Null: neither. */
    const Capture* getShown() const;

    /** The inputs let go of the tracks, so they aren't heard through them
        any more. Nothing while recording. */
    void releaseInputs();

    std::function<void (rust::Box<Capture>)> onRecorded;

    /** What's played into armed tracks is kept in memory for so many minutes
        (0: not at all), recorded or not. Call it when the song or that
        changes, and now and then: it only does what's needed. */
    void remember (const Project&, int minutes);
    /** The last of it that isn't in the song yet, on its way there: it comes
        through `onRecorded`. It goes back to where it was played, or here if
        the song stood still. Empty, or why not, in words. */
    juce::String captureKept (const Project&, int64_t songSample);
    /** Seconds and bytes held. */
    std::pair<double, uint64_t> getKept() const;
    /** Something was played along with the song, and not recorded. */
    bool hasPlayedAlong() const;

    /** Nobody hears themselves while this is on, whatever their track says:
        an open microphone beside the speakers. */
    void hushInputs (bool on)   { hushed = on; }

    /** Why recording can't start right now (empty if it can). Changes nothing. */
    juce::String whyNot (const Project&, const rust::Vec<rust::String>& nodes) const;

private:
    enum class State { idle, listening, recording, punchedIn };
    struct Inlet;
    struct Ear;
    struct Memory;
    /** Tracks, and the device's channels each of them hears. */
    struct Who
    {
        std::vector<juce::String> nodes;
        std::vector<BridgeHears> hears;
        bool operator== (const Who& o) const   { return nodes == o.nodes && hears == o.hears; }
    };

    tracktion::Edit& edit;
    EditBinder& binder;
    State state = State::idle;
    std::vector<juce::String> playedOn;       // instrument tracks: their notes are the window's
    void playsOn (const rust::Vec<rust::String>&);
    bool hushed = false;
    DropoutCount late;
    std::unique_ptr<Ear> ear;                 // the one that's listening
    std::optional<rust::Box<KeptSound>> kept; // and what only remembers
    std::unique_ptr<Memory> memory;           // on the inputs for it; goes before it
    std::vector<rust::Box<Capture>> giving;   // from memory to the disk
    Who keptWho;
    uint32_t keptRate = 0, keptChannels = 0;
    void forget();
    void restMemory();
    void handOver (size_t ended);
    std::vector<std::unique_ptr<Ear>> ending; // stopped, and not all on the disk yet
    std::vector<bool> heard;                  // which of the ear's tracks are, through their inputs

    tracktion::InputDeviceInstance* inputFor (const BridgeHears&) const;
    /** Throws, in words, if one of them has no input. */
    static Who whoIs (const Project&, const rust::Vec<rust::String>& nodes);
    juce::String listenTo (const Project&, const rust::Vec<rust::String>& nodes);
    /** An input is heard through the tracks it's given. It's given them only
        while they're recorded, and only those whose monitor is on. */
    void hearInputs();
    std::vector<bool> monitoredOf (const Project&, const std::vector<juce::String>& nodes) const;
    juce::String openInputs (const Project&, const Who&);
    juce::String openInput (const Who&, size_t which);
    int64_t lateness() const;
    std::vector<std::pair<tracktion::InputDeviceInstance*, BridgeHears>> inputsOf (const Who&, tracktion::EditPlaybackContext&) const;
    /** As the engine hears now, but for the channels. */
    BridgeListening listening (tracktion::EditPlaybackContext&) const;
    int64_t toDevice (const Project&, int64_t songSample) const;
    void playbackContextChanged() override;
};

} // namespace bl
