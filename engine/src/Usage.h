// How hard this computer is working (plan §2q): the audio load, dropouts,
// and Backline's memory against the computer's. The bars in the transport
// bar show these.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineEngine.h"
#include <tracktion_engine/tracktion_engine.h>

#include <optional>

namespace bl
{

/** The audio load while the song plays, ten times a second. The engine keeps
    count of all of it already: this only reads. Message thread. */
class LoadReader
{
public:
    explicit LoadReader (tracktion::DeviceManager& d) : devices (d) {}

    struct Reading
    {
        /** Of the time there is for each block: evened out, and in the
            hardest one since the last reading. */
        float load = 0, worst = 0;
        /** Since Backline started, in songs that were playing. */
        juce::uint64 dropouts = 0;
        bool playing = false;
    };

    /** A new reading when one is due: ten a second while the song plays, one
        more when it stops, and none while it's stopped. */
    std::optional<Reading> read (bool playing, double nowMs);

private:
    void countDropouts();

    tracktion::DeviceManager& devices;
    double lastAt = 0;
    bool wasPlaying = false;
    juce::uint64 dropouts = 0;
    /** What was counted at the last reading, and by whom. */
    int counted = 0;
    bool byDriver = false;
};

/** Backline's memory as the system charges it, and the computer's. */
struct MemoryReading
{
    juce::uint64 used = 0, total = 0;
    /** The computer has little left, whoever has it. */
    bool isShort = false;
};

/** Read it now: a few system calls, or two small files. */
MemoryReading readMemory();

/** Reads the memory once a second on a thread of its own. */
class MemoryWatch : private juce::Thread
{
public:
    MemoryWatch() : juce::Thread ("Backline memory watch") {}
    ~MemoryWatch() override { stopThread (-1); }

    /** Reads while on; off, its thread sleeps. */
    void watch (bool on);
    /** The newest reading, if there was one since the last call. */
    std::optional<MemoryReading> take();

private:
    void run() override;

    std::atomic<bool> wanted { false };
    juce::CriticalSection lock;
    std::optional<MemoryReading> newest;
};

} // namespace bl
