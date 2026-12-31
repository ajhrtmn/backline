// SPDX-License-Identifier: GPL-3.0-or-later
#include "Transport.h"

#if JUCE_WINDOWS
 #ifndef NOMINMAX
  #define NOMINMAX
 #endif
 #include <windows.h>
#else
 #include <ctime>
#endif

namespace te = tracktion;

namespace bl
{

/** A playhead still for this long while playing means no audio is running
    (an interface unplugged without a word). */
static constexpr double stalledMs = 3000.0;

/** The engine's devices and its stopping are this close together when one
    caused the other. */
static constexpr double relatedMs = 300.0;
/** A device we started again stops the engine a moment later, and no news of
    a change comes with it. */
static constexpr double settlesMs = 2000.0;
/** Set going again this often without the playhead moving, it won't help. */
static constexpr int mostResumes = 5;
/** Tracktion's own default, in seconds. */
static constexpr int usualMidiScan = 4;
/** `DeviceKeeper` sees to it. */
static constexpr auto usedAgain = " It's used again as soon as it's back, or pick another in Settings.";

/** JUCE's own clocks stand still while a Mac or Linux sleeps, and the time of
    day jumps when somebody sets it. */
static double clockWithSleep()
{
   #if JUCE_WINDOWS
    return (double) GetTickCount64();
   #else
    timespec t {};
    #if JUCE_LINUX
     clock_gettime (CLOCK_BOOTTIME, &t);
    #else
     clock_gettime (CLOCK_MONOTONIC, &t);
    #endif
    return (double) t.tv_sec * 1000.0 + (double) t.tv_nsec / 1.0e6;
   #endif
}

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

Transport::Transport (te::Edit& e, Recorder& r) : edit (e), recorder (r), cycle (r.getCycle())
{
    clock = clockWithSleep;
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
    const bool gone = ! hasDevice(), asleep = slept();
    stop();
    if (onLost)
        onLost (juce::String (asleep ? "The computer went to sleep" : gone ? "The audio device went away" : "The audio device restarted")
                + ", so recording stopped. What was recorded is kept." + (gone ? usedAgain : ""));
}

/** Since the last poll: time went by, and next to none of it was heard. */
bool Transport::slept() const
{
    // By the device's own blocks: round a cycle the playhead can be anywhere.
    const auto heard = edit.engine.getDeviceManager().getCurrentStreamTime() - lastStream;
    return lastClock > 0 && has_slept (clock() - lastClock, heard * 1000.0);
}

/** A device that doesn't answer often does when it's opened again: a Mac's
    sound server that restarted, a driver that got stuck. */
bool Transport::restartDevice()
{
    if (std::exchange (restarted, true))
        return false;
    if (onStalled)
        onStalled();
    auto& devices = edit.engine.getDeviceManager().deviceManager;
    if (devices.getCurrentAudioDevice() == nullptr)
        return false;
    log_warn ("the audio device stopped answering: starting it again");
    devices.closeAudioDevice();
    devices.restartLastAudioDevice();
    restartedAt = juce::Time::getMillisecondCounterHiRes();
    return hasDevice();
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
                    + ", so playback stopped." + (gone ? usedAgain : " Pick another in Settings."));
        return false;
    }
    if (stoppedAt == 0)
        stoppedAt = now;
    if (std::abs (stoppedAt - devicesChangedAt) > relatedMs && stoppedAt - restartedAt > settlesMs)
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
    goFrom (te::TimePosition::fromSeconds (lastSeconds));
    return true;
}

/** Playing from here, into the cycle or round it. */
void Transport::goFrom (te::TimePosition at)
{
    auto& t = edit.getTransport();
    cycle.leave();
    at = cycle.startFor (at);
    if (t.getPosition() != at)
        t.setPosition (at);
    t.play (false);
    if (t.isPlaying())
        cycle.enter (at);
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

juce::String Transport::play (const Project& project, const rust::Vec<rust::String>& onto)
{
    if (isBusy())
        return {};
    if (! hasDevice())
        return "There's no audio device to play through. Pick one in Settings.";
    movedAt = juce::Time::getMillisecondCounterHiRes();
    lastSeconds = edit.getTransport().getPosition().inSeconds();
    wanted = true;
    resumes = 0;
    restarted = false;
    stoppedAt = 0;
    recorder.listen (project, onto);
    goFrom (edit.getTransport().getPosition());
    return {};
}

juce::String Transport::record (const Project& project, const rust::Vec<rust::String>& onto, const rust::Vec<rust::String>& notes)
{
    if (recorder.isRecording())
    {
        if (recorder.isPunchedIn())
            punchOut (project);
        return {};
    }
    // What the song is missing first: it's quicker to put right.
    if (auto why = onto.empty() ? juce::String() : recorder.whyNot (project, onto); why.isNotEmpty())
        return why;
    if (! hasDevice())
        return "There's no audio device to record from. Pick one in Settings.";
    movedAt = juce::Time::getMillisecondCounterHiRes();
    if (edit.getTransport().isPlaying())
    {
        // Now, before anything else.
        auto why = recorder.punchIn (project, onto, notes);
        const auto window = project.punch_window();
        recorded = { window[0], window[1] };
        if (why.isEmpty())
            guardTake();
        return why;
    }
    BridgeRecordPlan plan;
    const auto songRate = (double) project.sample_rate();
    const auto rates = songRate / juce::jmax (1.0, edit.engine.getDeviceManager().getSampleRate());
    try
    {
        const auto at = std::llround (edit.getTransport().getPosition().inSeconds() * songRate);
        plan = project.plan_recording (at, (int64_t) std::ceil (edit.engine.getDeviceManager().getBlockSize() * rates));
    }
    catch (const std::exception& e) { return juce::String::fromUTF8 (e.what()); }
    // Before it starts: adding the watch takes the device's lock.
    guardTake();
    recorded = { plan.from, plan.to };
    auto why = recorder.start (project, onto, plan, notes);
    if (why.isNotEmpty())
    {
        releaseTake();
        return why;
    }
    wanted = false; // a recording that ends isn't playing on
    recordTo.reset();
    stopAt.reset();
    countedTo.reset();
    if (plan.count_in)
        countedTo = (double) plan.start / songRate;
    // Round a cycle it goes on until it's stopped.
    if (plan.to >= 0 && plan.cycle_to <= plan.cycle_from)
        recordTo = (double) plan.to / songRate;
    if (plan.stop >= 0)
        stopAt = (double) plan.stop / songRate;
    return {};
}

/** The recording ends and the song plays on, as if Play had been pressed. */
void Transport::endRecording()
{
    recordTo.reset();
    stopAt.reset();
    recorder.finish();
    releaseTake();
    wanted = edit.getTransport().isPlaying();
    // Only Tracktion's flag: it recorded nothing.
    edit.getTransport().stopRecording (false);
}

void Transport::punchOut (const Project& project)
{
    recorder.punchOut (project);
    releaseTake();
}

juce::String Transport::moveTo (int64_t sample, double songRate)
{
    if (recorder.isRecording())
        return "Stop recording first, then move the playhead.";
    if (! (songRate > 0.0))
        return {};
    const auto end = te::Edit::getMaximumEditEnd().inSeconds();
    const auto to = juce::jlimit (0.0, end, (double) sample / songRate);
    const auto at = te::TimePosition::fromSeconds (to);
    // A place outside the cycle is one, too: into it from before, and past it.
    cycle.leave();
    edit.getTransport().setPosition (at);
    if (edit.getTransport().isPlaying())
        cycle.enter (at);
    lastSeconds = to;
    movedAt = juce::Time::getMillisecondCounterHiRes();
    return {};
}

void Transport::stop()
{
    const bool busy = isBusy();
    wanted = false;
    recordTo.reset();
    stopAt.reset();
    const auto start = std::exchange (countedTo, {});
    recorder.finish();
    if (busy)
        edit.getTransport().stop (false, false);
    cycle.leave();
    if (const auto t = te::TimePosition::fromSeconds (start.value_or (0.0)); start && edit.getTransport().getPosition() < t)
        edit.getTransport().setPosition (t);
    releaseTake();
}

Transport::State Transport::poll (double songRate)
{
    State s;
    const auto trouble = recorder.poll();
    if (trouble.isNotEmpty())
    {
        stop();
        if (onLost)
            onLost (trouble + ", so recording stopped. What was recorded is kept.");
    }
    s.recording = recorder.isRecording();
    s.playing = s.recording || edit.getTransport().isPlaying();
    auto seconds = edit.getTransport().getPosition().inSeconds();
    const auto now = juce::Time::getMillisecondCounterHiRes();
    if (s.recording && ! edit.getTransport().isPlaying())
    {
        // Stopped by something else: a control surface, the song's far end.
        stop();
        s.recording = s.playing = false;
    }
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
        {
            resumes = 0;
            restarted = false;
        }
        if (seconds != lastSeconds || now - lastPoll > 500.0)
            movedAt = now;
        const bool gone = ! hasDevice(), asleep = slept(), stuck = ! gone && ! asleep && now - movedAt > stalledMs;
        if (stuck && ! s.recording && restartDevice())
        {
            // From where it stood still.
            movedAt = now;
            seconds = lastSeconds;
            goFrom (te::TimePosition::fromSeconds (seconds));
        }
        else if (gone || asleep || stuck)
        {
            const bool was = s.recording;
            stop();
            s.playing = s.recording = false;
            // For the next take.
            const bool works = stuck && was && restartDevice();
            if (onLost)
                onLost (juce::String (asleep ? "The computer went to sleep" : gone ? "The audio device went away" : "The audio device stopped answering")
                        + (was ? ", so recording stopped. What was recorded is kept." : ", so playback stopped.")
                        + (asleep ? "" : gone ? usedAgain : works ? " It was started again." : " Unplug it and plug it in again, or pick another in Settings."));
        }
    }
    if (s.playing && stopAt && seconds >= *stopAt)
    {
        stop();
        s.playing = s.recording = false;
    }
    // Played to the end of the punch range, and heard back.
    else if (s.playing && recordTo && ! stopAt && seconds >= *recordTo + recorder.getLateness().inSeconds())
    {
        endRecording();
        s.recording = false;
    }
    s.byHand = recorder.isPunchedIn();
    lastPoll = now;
    lastClock = clock();
    lastStream = edit.engine.getDeviceManager().getCurrentStreamTime();
    lastSeconds = seconds;
    // Before the start (a count-in) shows as the start.
    s.position = (int64_t) std::llround (juce::jmax (0.0, seconds) * juce::jmax (0.0, songRate));
    if (s.recording)
    {
        std::tie (s.recordFrom, s.recordTo) = recorded;
        s.countingIn = seconds * songRate < (double) s.recordFrom;
    }
    return s;
}

} // namespace bl
