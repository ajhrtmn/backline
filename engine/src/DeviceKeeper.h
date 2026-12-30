// Backline — keeps to the audio device that was chosen (alpha piece 5).
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineEngine.h"

namespace bl
{

/** An interface that's unplugged is used again when it's back, and one that
    another program set to another rate is asked back to its own. When and
    what is said is a rule (bl-record device.rs); this looks at the devices
    and opens the one it's told to. In the meantime JUCE plays through
    whatever else there is. Message thread. */
class DeviceKeeper
{
public:
    /** `announced`: the system says when devices come and go. Linux's ALSA
        doesn't, so while one is missed the list is read again. */
    explicit DeviceKeeper (juce::AudioDeviceManager&, bool announced = usuallyAnnounced);

    /** Somebody chose what's open now. */
    void chosen();

    /** After any change, and regularly (then it costs next to nothing).
        `busy`: the song plays or records, so nothing is opened. Gives what
        to say, or "". */
    juce::String look (bool busy, double nowMs, bool changed);

    /** The open device doesn't answer, and may be gone without a word. */
    void doubt();

   #if JUCE_LINUX
    static constexpr bool usuallyAnnounced = false;
   #else
    static constexpr bool usuallyAnnounced = true;
   #endif

private:
    juce::AudioDeviceManager& devices;
    const bool announced;
    rust::Box<Keeper> rule { keeper_new() };
    juce::String driver;
    juce::AudioDeviceManager::AudioDeviceSetup setup;
    double lookedAt = 0, scannedAt = 0;
    bool closed = false; // by us: no news of it comes

    juce::AudioIODeviceType* type() const;
    BridgeDevice open() const;
    static BridgeDevice described (const juce::String& driver, const juce::AudioDeviceManager::AudioDeviceSetup&);
};

} // namespace bl
