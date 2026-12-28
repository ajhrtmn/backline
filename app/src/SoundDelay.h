// Backline — how late the sound is heard.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <juce_audio_devices/juce_audio_devices.h>
#include <atomic>

namespace bl
{

/** How long sound waits once Backline has handed it over.

    A sound card's driver says so itself, and JUCE passes it on. A sound server
    between them (PulseAudio, PipeWire, and what carries sound out of WSL)
    holds more than that and JUCE can't see it, so it's measured: about a second
    of silence is played beside the song, once for each device, and the server
    asked how long the last of it will take.

    The way out of WSL can't be asked: its server said anything from 233 to
    618 ms while sounds took 250 to 270 (blips played there and timed as
    Windows played them, Dec 28, 2026). So there it's that. */
class SoundDelay : private juce::Thread
{
public:
    SoundDelay();
    ~SoundDelay() override;

    /** The device in use now (null: none). From the message thread, as often
        as you like: it measures only when it's another one. */
    void follow (juce::AudioIODevice*);

    struct Found
    {
        double outputMs = 0;  // from the engine to the ear's side
        double heldMs = 0;    // how much of it the system adds
        juce::String by;      // who holds it; empty if it's all the device's own
    };
    Found get (juce::AudioIODevice&) const;

private:
    void run() override;

    juce::String device, server;
    int rate = 0, block = 0;
    std::atomic<double> measured { -1.0 };
    const bool wsl;
};

} // namespace bl
