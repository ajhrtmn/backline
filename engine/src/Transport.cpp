// SPDX-License-Identifier: GPL-3.0-or-later
#include "Transport.h"

namespace te = tracktion;

namespace bl
{

/** A playhead still for this long while playing means no audio is running
    (an interface unplugged without a word). */
static constexpr double stalledMs = 3000.0;

Transport::Transport (te::Edit& e, Recorder& r) : edit (e), recorder (r) {}

bool Transport::hasDevice() const
{
    auto* d = edit.engine.getDeviceManager().deviceManager.getCurrentAudioDevice();
    return d != nullptr && d->isOpen();
}

bool Transport::isBusy() const
{
    return edit.getTransport().isPlaying() || recorder.isRecording();
}

juce::String Transport::play()
{
    if (isBusy())
        return {};
    if (! hasDevice())
        return "There's no audio device to play through. Pick one in Settings.";
    movedAt = juce::Time::getMillisecondCounterHiRes();
    edit.getTransport().play (false);
    return {};
}

juce::String Transport::record (const Project& project)
{
    if (recorder.isRecording())
        return {};
    // What the song is missing first: it's quicker to put right.
    if (auto why = recorder.whyNot (project); why.isNotEmpty())
        return why;
    if (! hasDevice())
        return "There's no audio device to record from. Pick one in Settings.";
    movedAt = juce::Time::getMillisecondCounterHiRes();
    return recorder.start (project);
}

juce::String Transport::moveTo (int64_t sample, double songRate)
{
    if (recorder.isRecording())
        return "Stop recording first, then move the playhead.";
    if (! (songRate > 0.0))
        return {};
    const auto end = te::Edit::getMaximumEditEnd().inSeconds();
    const auto to = juce::jlimit (0.0, end, (double) sample / songRate);
    edit.getTransport().setPosition (te::TimePosition::fromSeconds (to));
    lastSeconds = to;
    movedAt = juce::Time::getMillisecondCounterHiRes();
    return {};
}

void Transport::stop()
{
    if (isBusy())
        recorder.stop(); // the same for playing: it stops the engine's transport
}

Transport::State Transport::poll (double songRate)
{
    State s;
    s.recording = recorder.isRecording();
    s.playing = s.recording || edit.getTransport().isPlaying();
    auto seconds = edit.getTransport().getPosition().inSeconds();
    const auto now = juce::Time::getMillisecondCounterHiRes();
    if (s.playing)
    {
        if (auto* ctx = edit.getCurrentPlaybackContext())
            seconds = ctx->getPosition().inSeconds(); // finer than the transport's own timer
        // A window that was busy itself (a slow rebuild) proves nothing
        // about the device: only count time while polling was regular.
        if (seconds != lastSeconds || now - lastPoll > 500.0)
            movedAt = now;
        const bool gone = ! hasDevice();
        if (gone || now - movedAt > stalledMs)
        {
            const bool was = s.recording;
            stop();
            s.playing = s.recording = false;
            if (onLost)
                onLost (juce::String (gone ? "The audio device went away" : "The audio device stopped answering")
                        + (was ? ", so recording stopped. What was recorded is kept." : ", so playback stopped.")
                        + " Pick a device in Settings.");
        }
    }
    lastPoll = now;
    lastSeconds = seconds;
    // Before the start (a count-in) shows as the start.
    s.position = (int64_t) std::llround (juce::jmax (0.0, seconds) * juce::jmax (0.0, songRate));
    return s;
}

} // namespace bl
