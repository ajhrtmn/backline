// SPDX-License-Identifier: GPL-3.0-or-later
#include "Transport.h"

namespace te = tracktion;

namespace bl
{

/** A playhead still for this long while playing means no audio is running
    (an interface unplugged without a word). */
static constexpr double stalledMs = 3000.0;

/** The engine's devices and its stopping are this close together when one
    caused the other. */
static constexpr double relatedMs = 300.0;
/** Set going again this often without the playhead moving, it won't help. */
static constexpr int mostResumes = 5;
/** Tracktion's own default, in seconds. */
static constexpr int usualMidiScan = 4;

struct Transport::DeviceWatch : juce::AudioIODeviceCallback, std::enable_shared_from_this<DeviceWatch>
{
    explicit DeviceWatch (Transport& t) : owner (&t) {}

    void audioDeviceIOCallbackWithContext (const float* const*, int, float* const* out, int channels, int samples,
                                           const juce::AudioIODeviceCallbackContext&) override
    {
        for (int i = 0; i < channels; ++i)
            if (out[i] != nullptr)
                juce::FloatVectorOperations::clear (out[i], samples);
    }
    void audioDeviceAboutToStart (juce::AudioIODevice*) override { tell(); }
    void audioDeviceStopped() override                           { tell(); }

    /** Any thread, perhaps under the device's lock: so not here and now, but
        still ahead of Tracktion's own message about the same thing. */
    void tell()
    {
        if (! listening.exchange (false))
            return;
        juce::MessageManager::callAsync ([weak = weak_from_this()]
        {
            if (auto self = weak.lock(); self != nullptr && self->owner != nullptr)
                self->owner->interrupted();
        });
    }

    std::atomic<bool> listening { false };
    Transport* owner; // message thread
};

Transport::Transport (te::Edit& e, Recorder& r) : edit (e), recorder (r)
{
    auto& dm = edit.engine.getDeviceManager();
    dm.addChangeListener (this);
    // Backline closed in the middle of a take: the setting is still held.
    if (dm.getMidiDeviceScanIntervalSeconds() == 0)
        dm.setMidiDeviceScanIntervalSeconds (usualMidiScan);
}

Transport::~Transport()
{
    releaseTake();
    edit.engine.getDeviceManager().removeChangeListener (this);
}

void Transport::changeListenerCallback (juce::ChangeBroadcaster*)
{
    devicesChangedAt = juce::Time::getMillisecondCounterHiRes();
}

void Transport::guardTake()
{
    if (watch != nullptr)
        return;
    auto& dm = edit.engine.getDeviceManager();
    midiScanSeconds = dm.getMidiDeviceScanIntervalSeconds();
    dm.setMidiDeviceScanIntervalSeconds (0);
    watch = std::make_shared<DeviceWatch> (*this);
    dm.deviceManager.addAudioCallback (watch.get());
    watch->listening = true;
}

void Transport::releaseTake()
{
    if (watch == nullptr)
        return;
    auto& dm = edit.engine.getDeviceManager();
    watch->listening = false;
    dm.deviceManager.removeAudioCallback (watch.get());
    watch->owner = nullptr;
    watch = nullptr;
    dm.setMidiDeviceScanIntervalSeconds (midiScanSeconds > 0 ? midiScanSeconds : usualMidiScan);
}

void Transport::interrupted()
{
    if (! recorder.isRecording())
        return;
    const bool gone = ! hasDevice();
    stop();
    if (onLost)
        onLost (juce::String (gone ? "The audio device went away" : "The audio device restarted")
                + ", so recording stopped. What was recorded is kept." + (gone ? " Pick a device in Settings." : ""));
}

/** The engine isn't playing though it should be. True while that's being put
    right; false once it's plain that somebody stopped it. */
bool Transport::carryOn (double now)
{
    if (! wanted || edit.getTransport().getPosition() >= te::Edit::getMaximumEditEnd())
        return wanted = false;
    if (const bool gone = ! hasDevice(); gone || resumes >= mostResumes)
    {
        wanted = false;
        if (onLost)
            onLost (juce::String (gone ? "The audio device went away" : "The audio device keeps restarting")
                    + ", so playback stopped. Pick a device in Settings.");
        return false;
    }
    if (stoppedAt == 0)
        stoppedAt = now;
    if (std::abs (stoppedAt - devicesChangedAt) > relatedMs)
    {
        // The news of a change can come a moment after the stop.
        if (now - stoppedAt <= relatedMs)
            return true;
        stoppedAt = 0;
        return wanted = false; // a control surface's stop button, say
    }
    ++resumes;
    stoppedAt = 0;
    movedAt = now;
    edit.getTransport().setPosition (te::TimePosition::fromSeconds (lastSeconds));
    edit.getTransport().play (false);
    return true;
}

bool Transport::hasDevice() const
{
    auto* d = edit.engine.getDeviceManager().deviceManager.getCurrentAudioDevice();
    return d != nullptr && d->isOpen();
}

bool Transport::isBusy() const
{
    return wanted || edit.getTransport().isPlaying() || recorder.isRecording();
}

juce::String Transport::play()
{
    if (isBusy())
        return {};
    if (! hasDevice())
        return "There's no audio device to play through. Pick one in Settings.";
    movedAt = juce::Time::getMillisecondCounterHiRes();
    lastSeconds = edit.getTransport().getPosition().inSeconds();
    wanted = true;
    resumes = 0;
    stoppedAt = 0;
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
    // Before it starts: adding the watch takes the device's lock.
    guardTake();
    auto why = recorder.start (project);
    if (why.isNotEmpty())
        releaseTake();
    else
        wanted = false; // a take that ends isn't playing on
    return why;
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
    const bool busy = isBusy();
    wanted = false;
    if (busy)
        recorder.stop(); // the same for playing: it stops the engine's transport
    releaseTake(); // after: the engine is done with the take's file
}

Transport::State Transport::poll (double songRate)
{
    State s;
    s.recording = recorder.isRecording();
    s.playing = s.recording || edit.getTransport().isPlaying();
    auto seconds = edit.getTransport().getPosition().inSeconds();
    const auto now = juce::Time::getMillisecondCounterHiRes();
    if (! s.recording)
        releaseTake();
    if (s.playing)
        stoppedAt = 0;
    else if (carryOn (now))
    {
        // For the window nothing happened: still playing, still there.
        s.playing = true;
        seconds = lastSeconds;
    }
    if (s.playing && edit.getTransport().isPlaying())
    {
        if (auto* ctx = edit.getCurrentPlaybackContext())
            seconds = ctx->getPosition().inSeconds(); // finer than the transport's own timer
        // A window that was busy itself (a slow rebuild) proves nothing
        // about the device: only count time while polling was regular.
        if (seconds != lastSeconds)
            resumes = 0;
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
