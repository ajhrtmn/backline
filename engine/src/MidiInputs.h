// SPDX-License-Identifier: GPL-3.0-or-later
// MidiInputs: this computer's MIDI input devices (M4). Lists them, switches
// them on and off (Tracktion keeps that per computer, never in the song,
// since collaborators' devices differ), and routes every switched-on input
// to the one instrument track live MIDI should play: the selected track,
// when it listens to MIDI. Message thread only.
#pragma once
#include "BacklineEngine.h"
#include <atomic>
#include <utility>
#include <vector>

namespace bl
{

class MidiInputs : private juce::ChangeListener
{
public:
    explicit MidiInputs (tracktion::Engine&);
    ~MidiInputs() override;

    /** Physical MIDI inputs, in the engine's order: name and whether on. */
    std::vector<std::pair<juce::String, bool>> list() const;

    /** Switch input `device` (1-based; 0 = all) on or off. */
    void apply (int device, bool on);

    /** Send every switched-on input to `track` only (nullptr: to none),
        audible without arming. Call again after an edit (routes don't
        survive their track); it changes nothing when nothing did. */
    void route (tracktion::Edit&, tracktion::Track* track);

    /** A key that went down, or up with velocity 0, and when
        (`Time::getMillisecondCounterHiRes`). */
    struct Key { uint8_t pitch = 0, velocity = 0; double at = 0; };
    /** What was played on the switched-on inputs since the last time. */
    std::vector<Key> takeKeys();
    /** Any thread: an input has this. */
    void hear (const juce::MidiMessage&);

    /** True once after the device list or a switch changed. */
    bool takeChanged() { return changed.exchange (false); }

private:
    tracktion::Engine& engine;
    std::atomic<bool> changed { true };
    void changeListenerCallback (juce::ChangeBroadcaster*) override { changed = true; listen(); }

    struct Listening;
    std::vector<std::unique_ptr<Listening>> listening; // to each device there is
    void listen();
    juce::CriticalSection lock; // the devices' threads and ours, never the audio's
    std::vector<Key> keys;
    std::vector<std::shared_ptr<tracktion::MidiInputDevice>> physical() const;
};

} // namespace bl
