// Backline — playing a stretch of the song round and round.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineEngine.h"

namespace bl
{

/** The song's cycle, on Tracktion's playhead.

    The range itself is kept in the transport's loop points. Tracktion's
    `looping` is on only while the playhead really goes round: it plays into
    the cycle from before it, on past it when it starts after it, and records
    into one shorter than the two seconds Tracktion asks for.

    Message thread only, but for `rt_hold`. */
class Cycle
{
public:
    explicit Cycle (tracktion::Edit&);

    /** What the song cycles over, in its samples (nothing: both 0). While
        it plays, the playhead goes round this from now on. */
    void set (int64_t from, int64_t to, double songRate);

    /** Set, and long enough for the device's blocks. */
    bool isSet() const;
    /** Whether playing starts at the cycle's start: from past its end. */
    tracktion::TimePosition startFor (tracktion::TimePosition) const;

    /** The transport has just been set going from `at`, or moved there. */
    void enter (tracktion::TimePosition at);
    /** Straight on from here, and before the playhead is moved. */
    void leave();

    /** Start recording from a stop, going round `cycle` from `start`, which
        is at its start or before it. `cycle` is held while Tracktion is
        given the longer one it wants. */
    void record (tracktion::TimeRange cycle, tracktion::TimePosition start);

    /** Audio thread, before each block's playing: see `record`. */
    void rt_hold (tracktion::graph::PlayHead&) const noexcept;

private:
    tracktion::Edit& edit;
    std::atomic<bool> held { false };
    std::atomic<int64_t> heldFrom { 0 }, heldTo { 0 };

    double deviceRate() const;
    juce::Range<int64_t> samples (tracktion::TimeRange) const;
    tracktion::graph::PlayHead* playHead() const;
};

} // namespace bl
