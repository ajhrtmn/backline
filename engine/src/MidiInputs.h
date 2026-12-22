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

    /** True once after the device list or a switch changed. */
    bool takeChanged() { return changed.exchange (false); }

private:
    tracktion::Engine& engine;
    std::atomic<bool> changed { true };
    void changeListenerCallback (juce::ChangeBroadcaster*) override { changed = true; }
    std::vector<std::shared_ptr<tracktion::MidiInputDevice>> physical() const;
};

} // namespace bl
