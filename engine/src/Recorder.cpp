// SPDX-License-Identifier: GPL-3.0-or-later
#include "Recorder.h"
#include <tracktion_graph/tracktion_graph.h>

namespace te = tracktion;

namespace bl
{

/** Most channels of one input. */
static constexpr size_t mostChannels = 64;

/** On the input, a block at a time: into the capture with where the song is. */
struct Recorder::Ear : te::InputDeviceInstance::Consumer
{
    Ear (rust::Box<Capture> c, te::Edit& e, te::EditPlaybackContext& ctx, te::InputDeviceInstance& in, const Cycle& cy, int64_t lateBy)
        : capture (std::move (c)), edit (e), context (ctx), input (in), cycle (cy), late (lateBy)
    {
        for (const auto& n : (*capture)->nodes())
            nodes.push_back (toJuce (n));
        input.addConsumer (this);
    }

    ~Ear() override { detach(); }

    /** Take it off the input, if that's still there. */
    void detach()
    {
        if (std::exchange (attached, false))
            if (auto* now = edit.getCurrentPlaybackContext(); now == &context && now->getAllInputs().contains (&input))
                input.removeConsumer (this);
    }

    /** Audio thread, before the block is played. */
    void acceptInputBuffer (choc::buffer::ChannelArrayView<float> in) override
    {
        auto* ph = context.getNodePlayHead();
        const auto sync = context.getSyncPoint();
        if (ph == nullptr || ! sync)
            return;
        cycle.rt_hold (*ph);
        std::array<const float*, mostChannels> channels {};
        const auto count = juce::jmin ((size_t) in.getNumChannels(), channels.size());
        for (size_t i = 0; i < count; ++i)
            channels[i] = in.getChannel ((choc::buffer::ChannelCount) i).data.data;
        EnginePlace was {};
        was.clock = sync->referenceSamplePosition;
        was.position = te::toSamples (sync->time, context.getSampleRate());
        was.beats = sync->monotonicBeat.v.inBeats();
        if (ph->isLooping())
        {
            const auto r = ph->getLoopRange();
            was.cycle_from = r.getStart();
            was.cycle_to = r.getEnd();
        }
        (*capture)->rt_capture (channels.data(), (uint32_t) count, in.getNumFrames(), was);
    }

    std::optional<rust::Box<Capture>> capture;
    te::Edit& edit;
    te::EditPlaybackContext& context; // these two can be gone: see detach
    te::InputDeviceInstance& input;
    const Cycle& cycle;
    const int64_t late;
    std::vector<juce::String> nodes;
    bool attached = true;
};

Recorder::Recorder (te::Edit& e, EditBinder& b) : edit (e), binder (b)
{
    edit.getTransport().addListener (this);
    hearInputs();
}

void Recorder::hearInputs()
{
    // A change stops the song, so before it plays.
    for (auto& in : edit.engine.getDeviceManager().getWaveInputDevices())
        in->setMonitorMode (te::InputDevice::MonitorMode::on);
}

Recorder::~Recorder()
{
    edit.getTransport().removeListener (this);
}

te::InputDeviceInstance* Recorder::firstAudioInput() const
{
    auto* ctx = edit.getCurrentPlaybackContext();
    if (ctx == nullptr)
        return nullptr;
    for (auto* in : ctx->getAllInputs())
        if (in->getInputDevice().getDeviceType() == te::InputDevice::waveDevice && in->getInputDevice().isEnabled())
            return in;
    return nullptr;
}

juce::String Recorder::whyNot (const Project& project) const
{
    if (! project.is_on_disk())
        return "Save the project first, so the takes have a folder to go in.";
    if (edit.getCurrentPlaybackContext() != nullptr && firstAudioInput() == nullptr)
        return "There's no audio input to record from. Pick one in File > Audio Settings.";
    return {};
}

int64_t Recorder::lateness() const
{
    auto* ctx = edit.getCurrentPlaybackContext();
    auto* in = firstAudioInput();
    auto* wave = in != nullptr ? dynamic_cast<te::WaveInputDevice*> (&in->getInputDevice()) : nullptr;
    if (ctx == nullptr || wave == nullptr)
        return 0;
    // The device's own delays, the user's correction, and the plugins'.
    const auto device = te::TimeDuration::fromSeconds (edit.engine.getDeviceManager().getRecordAdjustmentMs() / 1000.0);
    // Every file is heard two samples late, too: Tracktion's reader. What was
    // played along to it goes where the file has it.
    return te::toSamples (device + wave->getRecordAdjustment(), ctx->getSampleRate()) + ctx->getLatencySamples()
           + juce::roundToInt (juce::LagrangeInterpolator::getBaseLatency());
}

te::TimeDuration Recorder::getLateness() const
{
    auto* ctx = edit.getCurrentPlaybackContext();
    if (ear == nullptr || ctx == nullptr)
        return {};
    return te::TimeDuration::fromSamples (juce::jmax ((int64_t) 0, ear->late), ctx->getSampleRate());
}

int64_t Recorder::toDevice (const Project& project, int64_t s) const
{
    // As the cycle's ends are worked out, to the sample.
    auto* ctx = edit.getCurrentPlaybackContext();
    if (s < 0 || ctx == nullptr)
        return s;
    return te::toSamples (te::TimePosition::fromSeconds ((double) s / (double) project.sample_rate()), ctx->getSampleRate());
}

juce::String Recorder::listenTo (const Project& project, const rust::Vec<rust::String>& nodes)
{
    if (auto why = whyNot (project); why.isNotEmpty())
        return why;
    edit.getTransport().ensureContextAllocated();
    auto* ctx = edit.getCurrentPlaybackContext();
    auto* input = firstAudioInput();
    auto* wave = input != nullptr ? dynamic_cast<te::WaveInputDevice*> (&input->getInputDevice()) : nullptr;
    if (ctx == nullptr || wave == nullptr)
        return "There's no audio input to record from. Pick one in File > Audio Settings.";
    const auto now = juce::Time::getCurrentTime();
    auto* device = edit.engine.getDeviceManager().deviceManager.getCurrentAudioDevice();
    BridgeListening how;
    how.rate = (uint32_t) juce::roundToInt (ctx->getSampleRate());
    how.channels = (uint32_t) juce::jlimit ((size_t) 1, mostChannels, wave->getChannels().size());
    how.latency = lateness();
    how.input_latency = device != nullptr ? juce::jmax (0, device->getInputLatencyInSamples()) : 0;
    how.date = now.formatted ("%Y-%m-%d").toStdString();
    how.time = now.formatted ("%H:%M:%S").toStdString();
    try
    {
        const auto late = how.latency;
        ear = std::make_unique<Ear> (project.start_capture (nodes, std::move (how)), edit, *ctx, *input, binder.getCycle(), late);
    }
    catch (const std::exception& e) { return juce::String::fromUTF8 (e.what()); }
    return {};
}

juce::String Recorder::openInputs (const std::vector<juce::String>& nodes)
{
    auto* input = firstAudioInput();
    if (input == nullptr)
        return "There's no audio input to record from. Pick one in File > Audio Settings.";
    // They aren't armed in Tracktion, which would record them too.
    for (auto target : input->getTargets())
        (void) input->removeTarget (target, nullptr);
    for (const auto& id : nodes)
        if (auto* track = dynamic_cast<te::AudioTrack*> (binder.trackForNodeId (id)))
            if (auto res = input->setTarget (track->itemID, false, nullptr); ! res)
                return "Couldn't route the input to \"" + track->getName() + "\": " + res.error();
    return {};
}

juce::String Recorder::start (const Project& project, const rust::Vec<rust::String>& nodes, const BridgeRecordPlan& plan)
{
    if (isRecording())
        return {};
    finish();
    if (auto why = whyNot (project); why.isNotEmpty())
        return why;
    hearInputs();
    edit.getTransport().ensureContextAllocated();
    std::vector<juce::String> ids;
    for (const auto& n : nodes)
        ids.push_back (toJuce (n));
    if (auto why = openInputs (ids); why.isNotEmpty())
        return why;
    // The graph with the inputs in it, now: its delay is part of the plan.
    edit.dispatchPendingUpdatesSynchronously();
    if (auto why = listenTo (project, nodes); why.isNotEmpty())
    {
        releaseInputs();
        return why;
    }
    (*ear->capture)->record (toDevice (project, plan.from), toDevice (project, plan.to));
    state = State::recording;

    auto& t = edit.getTransport();
    const auto place = [&] (int64_t s) { return te::TimePosition::fromSeconds ((double) s / (double) project.sample_rate()); };
    const auto counting = edit.getCountInMode();
    if (! plan.count_in)
        edit.setCountInMode (te::Edit::CountIn::none);
    binder.getCycle().leave();
    if (plan.cycle_to > plan.cycle_from)
        binder.getCycle().record ({ place (plan.cycle_from), place (plan.cycle_to) }, place (plan.start));
    else
    {
        t.setPosition (place (plan.start));
        t.record (false, true);
    }
    if (! plan.count_in)
        edit.setCountInMode (counting);
    if (! t.isRecording())
    {
        finish();
        return "The audio device didn't start recording. Look at it in Settings.";
    }
    return {};
}

void Recorder::listen (const Project& project, const rust::Vec<rust::String>& nodes)
{
    if (state != State::idle || nodes.empty())
        return;
    if (listenTo (project, nodes).isEmpty())
        state = State::listening;
}

juce::String Recorder::punchIn (const Project& project, const rust::Vec<rust::String>& nodes)
{
    if (isRecording())
        return {};
    std::vector<juce::String> ids;
    for (const auto& n : nodes)
        ids.push_back (toJuce (n));
    // Something else was armed since, or the sound now comes later than what
    // it's listening with: from here on, then.
    const bool ready = ear != nullptr && ear->nodes == ids && ear->late == lateness() && (*ear->capture)->problem().empty();
    if (! ready)
    {
        finish();
        if (auto why = listenTo (project, nodes); why.isNotEmpty())
            return why;
    }
    const auto window = project.punch_window();
    (*ear->capture)->punch_in (toDevice (project, window[0]), toDevice (project, window[1]));
    state = State::punchedIn;
    if (auto why = openInputs (ids); why.isNotEmpty())
    {
        finish();
        return why;
    }
    return {};
}

void Recorder::punchOut (const Project& project)
{
    if (state != State::punchedIn || ear == nullptr)
        return;
    (*ear->capture)->punch_out();
    rust::Vec<rust::String> nodes = (*ear->capture)->nodes();
    finish();
    releaseInputs();
    // And ready for the next one.
    if (edit.getTransport().isPlaying())
        listen (project, nodes);
}

void Recorder::finish()
{
    state = State::idle;
    if (ear == nullptr)
        return;
    (*ear->capture)->stop();
    ending.push_back (std::move (ear)); // what was played is still to be heard
}

juce::String Recorder::poll()
{
    for (size_t i = 0; i < ending.size();)
    {
        if (! (*ending[i]->capture)->is_done())
        {
            ++i;
            continue;
        }
        // Taken first: onRecorded may come back here.
        auto done = std::move (ending[i]);
        ending.erase (ending.begin() + (std::ptrdiff_t) i);
        done->detach();
        auto capture = std::move (*done->capture);
        if (onRecorded)
            onRecorded (std::move (capture));
    }
    return ear != nullptr && isRecording() ? toJuce ((*ear->capture)->problem()) : juce::String();
}

void Recorder::flush()
{
    finish();
    // The rest of the input comes with the next blocks; `add_capture` waits
    // for the disk after that.
    for (auto until = juce::Time::getMillisecondCounterHiRes() + 2000.0; ! ending.empty() && juce::Time::getMillisecondCounterHiRes() < until;)
    {
        poll();
        if (! ending.empty())
            juce::Thread::sleep (2);
    }
}

std::vector<juce::String> Recorder::getRecordingNodes() const
{
    return isRecording() && ear != nullptr ? ear->nodes : std::vector<juce::String>();
}

void Recorder::releaseInputs()
{
    auto* ctx = edit.getCurrentPlaybackContext();
    if (isRecording() || ctx == nullptr)
        return;
    for (auto* in : ctx->getAllInputs())
        if (in->getInputDevice().getDeviceType() == te::InputDevice::waveDevice)
            for (auto target : in->getTargets())
                (void) in->removeTarget (target, nullptr);
}

void Recorder::playbackContextChanged()
{
    // The input it listened on has gone: that's the end of it.
    if (ear != nullptr && edit.getCurrentPlaybackContext() != &ear->context)
        finish();
}

} // namespace bl
