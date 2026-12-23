// SPDX-License-Identifier: GPL-3.0-or-later
#include "Cycle.h"
#include <tracktion_graph/tracktion_graph.h>

namespace te = tracktion;

namespace bl
{

/** Tracktion doesn't record in a loop shorter than two seconds. */
static constexpr auto longEnough = te::TimeDuration::fromSeconds (2.5);

Cycle::Cycle (te::Edit& e) : edit (e) {}

double Cycle::deviceRate() const
{
    auto* ctx = edit.getCurrentPlaybackContext();
    const auto rate = ctx != nullptr ? ctx->getSampleRate() : edit.engine.getDeviceManager().getSampleRate();
    return rate > 0.0 ? rate : 44100.0;
}

juce::Range<int64_t> Cycle::samples (te::TimeRange r) const
{
    return te::toSamples (r, deviceRate());
}

te::graph::PlayHead* Cycle::playHead() const
{
    auto* ctx = edit.getCurrentPlaybackContext();
    return ctx != nullptr ? ctx->getNodePlayHead() : nullptr;
}

void Cycle::set (int64_t from, int64_t to, double songRate)
{
    auto& t = edit.getTransport();
    const auto place = [&] (int64_t s) { return te::TimePosition::fromSeconds (songRate > 0.0 ? (double) s / songRate : 0.0); };
    const te::TimeRange range { place (from), place (juce::jmax (from, to)) };
    if (range == t.getLoopRange() || t.isRecording())
        return;
    const bool playing = t.isPlaying();
    leave();
    t.setLoopRange (range);
    if (auto* ph = playHead(); playing && ph != nullptr)
        enter (te::TimePosition::fromSamples (ph->getPosition(), deviceRate()));
}

bool Cycle::isSet() const
{
    const auto block = juce::jmax (1, edit.engine.getDeviceManager().getBlockSize());
    return samples (edit.getTransport().getLoopRange()).getLength() >= juce::jmax ((int64_t) block, (int64_t) 64);
}

te::TimePosition Cycle::startFor (te::TimePosition at) const
{
    const auto range = edit.getTransport().getLoopRange();
    return isSet() && at >= range.getEnd() ? range.getStart() : at;
}

void Cycle::enter (te::TimePosition at)
{
    auto& t = edit.getTransport();
    auto* ctx = edit.getCurrentPlaybackContext();
    auto* ph = playHead();
    if (ph == nullptr || ! isSet())
        return;
    const auto range = samples (t.getLoopRange());
    {
        // No block comes between these, so none plays half of it.
        const juce::ScopedLock sl (edit.engine.getDeviceManager().deviceManager.getAudioCallbackLock());
        auto from = ph->getPosition();
        if (ctx->getPendingPositionChange())
        {
            // The next block goes there, but looks first whether the cycle
            // has begun: not before it's there.
            from = te::toSamples (at, deviceRate());
            if (from < range.getStart())
                from -= 2 * (int64_t) edit.engine.getDeviceManager().getBlockSize();
        }
        if (from >= range.getEnd())
            return;
        ph->setLoopRange (true, range, false);
        // From before it: straight on until it starts. This also ends a
        // roll-in left from before, if the playhead is in the cycle.
        ph->setRollInToLoop (from);
        ph->setReferenceSampleRange (ph->getReferenceSampleRange());
    }
    t.looping = true; // Tracktion's timer sets the playhead's from this
}

void Cycle::leave()
{
    held = false;
    auto& t = edit.getTransport();
    if (! t.looping || t.isRecording()) // changing it would stop a recording
        return;
    t.looping = false;
    if (auto* ph = playHead())
    {
        const juce::ScopedLock sl (edit.engine.getDeviceManager().deviceManager.getAudioCallbackLock());
        ph->setLoopRange (false, {});
    }
}

void Cycle::record (te::TimeRange cycle, te::TimePosition start)
{
    auto& t = edit.getTransport();
    const auto range = samples (cycle);
    heldFrom = range.getStart();
    heldTo = range.getEnd();
    held = true;
    t.setLoopRange ({ start, juce::jmax (cycle.getEnd(), start + longEnough) });
    t.looping = true;
    t.record (false, true);
    t.setLoopRange (cycle);
}

void Cycle::rt_hold (te::graph::PlayHead& ph) const noexcept
{
    if (! held.load (std::memory_order_acquire) || ! ph.isLooping())
        return;
    const juce::Range<int64_t> range { heldFrom.load(), heldTo.load() };
    if (ph.getLoopRange() == range)
        return;
    if (ph.getPosition() < range.getStart())
        ph.setRollInToLoop (ph.getPosition());
    ph.setLoopRange (true, range, false);
}

} // namespace bl
