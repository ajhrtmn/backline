// SPDX-License-Identifier: GPL-3.0-or-later
#include "Recorder.h"
#include "Inputs.h"
#include <tracktion_graph/tracktion_graph.h>

namespace te = tracktion;

namespace bl
{

/** On the inputs, a block at a time, with where the song is. The engine hands
    over one input after the other; when the last one has come, the block is
    whole. Whoever makes one attaches it when it's ready, and detaches it
    before anything it hands to goes. */
struct Recorder::Inlet
{
    /** One of the inputs, and what it brought last. */
    struct In : te::InputDeviceInstance::Consumer
    {
        In (Inlet& e, te::InputDeviceInstance& i, BridgeHears h, size_t to) : ear (e), input (i), hears (h), first (to) {}

        /** Audio thread, before the block is played. */
        void acceptInputBuffer (choc::buffer::ChannelArrayView<float> in) override
        {
            const auto sync = ear.context.getSyncPoint();
            if (! sync)
                return;
            // Good until the input's next block.
            for (size_t c = 0; c < block.size(); ++c)
                block[c] = c < in.getNumChannels() ? in.getChannel ((choc::buffer::ChannelCount) c).data.data : nullptr;
            clock = sync->referenceSamplePosition;
            if (last)
                ear.rt_take (*sync, in.getNumFrames());
        }

        Inlet& ear;
        te::InputDeviceInstance& input;
        const BridgeHears hears;
        const size_t first; // of its channels among those handed on
        std::array<const float*, 2> block {};
        int64_t clock = std::numeric_limits<int64_t>::min();
        bool last = false;
    };

    using Inputs = std::vector<std::pair<te::InputDeviceInstance*, BridgeHears>>;

    /** `inputs`: each once, in the engine's order. Their channels are handed
        on side by side, or, of `deviceChannels`, each in its own place. */
    Inlet (te::Edit& e, te::EditPlaybackContext& ctx, const Inputs& inputs, const Cycle& cy, size_t deviceChannels = 0)
        : edit (e), context (ctx), cycle (cy)
    {
        channels.resize (deviceChannels, nullptr);
        for (const auto& [input, hears] : inputs)
        {
            const auto first = deviceChannels > 0 ? (size_t) hears.first : channels.size();
            ins.push_back (std::make_unique<In> (*this, *input, hears, first));
            channels.resize (juce::jmax (channels.size(), first + hears.channels), nullptr);
        }
    }

    virtual ~Inlet() { jassert (! attached); }

    /** Audio thread: a whole block. */
    virtual void rt_hand (uint32_t frames, const EnginePlace& was) = 0;

    void attach()
    {
        if (ins.empty() || attached)
            return;
        // The last one last: nothing is taken before all the others are there.
        ins.back()->last = true;
        for (auto& in : ins)
            in->input.addConsumer (in.get());
        attached = true;
    }

    /** Take it off the inputs that are still there. */
    void detach()
    {
        if (! std::exchange (attached, false))
            return;
        if (auto* now = edit.getCurrentPlaybackContext(); now == &context)
        {
            const auto there = now->getAllInputs();
            for (auto in = ins.rbegin(); in != ins.rend(); ++in)
                if (there.contains (&(*in)->input))
                    (*in)->input.removeConsumer (in->get());
        }
    }

    /** Audio thread: all inputs have brought this block. */
    void rt_take (const te::SyncPoint& sync, uint32_t frames)
    {
        auto* ph = context.getNodePlayHead();
        if (ph == nullptr)
            return;
        cycle.rt_hold (*ph);
        for (const auto& in : ins)
        {
            // Put on the inputs in the middle of a block: from the next one.
            const bool came = in->clock == sync.referenceSamplePosition;
            if (! came && ! begun)
                return;
            for (uint32_t i = 0; i < in->hears.channels && in->first + i < channels.size(); ++i)
                channels[in->first + i] = came && i < in->block.size() ? in->block[i] : nullptr;
        }
        begun = true;
        EnginePlace was {};
        was.clock = sync.referenceSamplePosition;
        was.position = te::toSamples (sync.time, context.getSampleRate());
        was.beats = sync.monotonicBeat.v.inBeats();
        if (ph->isLooping())
        {
            const auto r = ph->getLoopRange();
            was.cycle_from = r.getStart();
            was.cycle_to = r.getEnd();
        }
        rt_hand (frames, was);
    }

    te::Edit& edit;
    te::EditPlaybackContext& context; // it and the inputs can be gone: see detach
    const Cycle& cycle;
    std::vector<std::unique_ptr<In>> ins;
    std::vector<const float*> channels; // audio thread
    bool begun = false;                 // audio thread
    bool attached = false;
};

/** Into a capture: what's recorded. */
struct Recorder::Ear : Inlet
{
    Ear (rust::Box<Capture> c, te::Edit& e, te::EditPlaybackContext& ctx, const Inputs& inputs, Who w, const Cycle& cy, int64_t lateBy)
        : Inlet (e, ctx, inputs, cy), capture (std::move (c)), late (lateBy), who (std::move (w)) { attach(); }
    ~Ear() override { detach(); }

    void rt_hand (uint32_t frames, const EnginePlace& was) override
    {
        (*capture)->rt_capture (channels.data(), (uint32_t) channels.size(), frames, was);
    }

    std::optional<rust::Box<Capture>> capture;
    const int64_t late;
    const Who who;
};

/** Into memory: what's played into armed tracks, recorded or not. */
struct Recorder::Memory : Inlet
{
    Memory (const KeptSound& k, te::Edit& e, te::EditPlaybackContext& ctx, const Inputs& inputs, const Cycle& cy, size_t deviceChannels)
        : Inlet (e, ctx, inputs, cy, deviceChannels), kept (k) { attach(); }
    ~Memory() override { detach(); }

    void rt_hand (uint32_t frames, const EnginePlace& was) override
    {
        kept.rt_keep (channels.data(), (uint32_t) channels.size(), frames, was);
    }

    const KeptSound& kept;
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

te::InputDeviceInstance* Recorder::inputFor (const BridgeHears& hears) const
{
    auto* ctx = edit.getCurrentPlaybackContext();
    if (ctx == nullptr)
        return nullptr;
    const auto name = inputName ((int) hears.first, (int) hears.channels);
    for (auto* in : ctx->getAllInputs())
        if (auto& d = in->getInputDevice(); d.getDeviceType() == te::InputDevice::waveDevice && d.isEnabled() && d.getName() == name)
            return in;
    return nullptr;
}

Recorder::Who Recorder::whoIs (const Project& project, const rust::Vec<rust::String>& nodes)
{
    Who who;
    for (const auto& n : nodes)
        who.nodes.push_back (toJuce (n));
    for (const auto& h : project.inputs_of (nodes))
        who.hears.push_back (h);
    return who;
}

juce::String Recorder::whyNot (const Project& project, const rust::Vec<rust::String>& nodes) const
{
    if (! project.is_on_disk())
        return "Save the project first, so the takes have a folder to go in.";
    try
    {
        const auto who = whoIs (project, nodes);
        if (edit.engine.getDeviceManager().deviceManager.getCurrentAudioDevice() == nullptr)
            return {}; // that's said better elsewhere
        const auto all = project.nodes();
        for (size_t i = 0; i < who.nodes.size(); ++i)
        {
            const auto n = std::find_if (all.begin(), all.end(), [&] (const auto& x) { return toJuce (x.id) == who.nodes[i]; });
            if (auto why = whyNoInput (edit.engine, n != all.end() ? toJuce (n->name) : juce::String(), (int) who.hears[i].first, (int) who.hears[i].channels); why.isNotEmpty())
                return why;
        }
    }
    catch (const std::exception& e) { return juce::String::fromUTF8 (e.what()); }
    return {};
}

int64_t Recorder::lateness() const
{
    auto* ctx = edit.getCurrentPlaybackContext();
    const auto& waves = edit.engine.getDeviceManager().getWaveInputDevices();
    if (ctx == nullptr || waves.empty())
        return 0;
    // The device's own delays, the user's correction (the same for every
    // input), and the plugins'.
    const auto device = te::TimeDuration::fromSeconds (edit.engine.getDeviceManager().getRecordAdjustmentMs() / 1000.0);
    return te::toSamples (device + waves.front()->getRecordAdjustment(), ctx->getSampleRate()) + ctx->getLatencySamples();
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
    if (auto why = whyNot (project, nodes); why.isNotEmpty())
        return why;
    edit.getTransport().ensureContextAllocated();
    auto* ctx = edit.getCurrentPlaybackContext();
    if (ctx == nullptr)
        return "There's no audio device to record from. Pick one in Settings.";
    try
    {
        auto who = whoIs (project, nodes);
        const auto inputs = inputsOf (who, *ctx);
        auto how = listening (*ctx);
        for (const auto& x : inputs)
            how.channels += x.second.channels;
        for (const auto& h : who.hears)
        {
            uint32_t first = 0;
            auto x = inputs.begin();
            for (; x != inputs.end() && ! (x->second == h); ++x)
                first += x->second.channels;
            if (x == inputs.end())
                return "The audio inputs are changing. Try again in a moment.";
            how.hears.push_back ({ first, h.channels });
        }
        const auto late = how.latency;
        ear = std::make_unique<Ear> (project.start_capture (nodes, std::move (how)), edit, *ctx, inputs, std::move (who), binder.getCycle(), late);
    }
    catch (const std::exception& e) { return juce::String::fromUTF8 (e.what()); }
    return {};
}

std::vector<std::pair<te::InputDeviceInstance*, BridgeHears>> Recorder::inputsOf (const Who& who, te::EditPlaybackContext& ctx) const
{
    // Each input once, however many tracks hear it, as the engine has them.
    std::vector<std::pair<te::InputDeviceInstance*, BridgeHears>> inputs;
    for (auto* in : ctx.getAllInputs())
        for (const auto& h : who.hears)
            if (in == inputFor (h) && (inputs.empty() || inputs.back().first != in))
                inputs.emplace_back (in, h);
    const auto& waves = edit.engine.getDeviceManager().getWaveInputDevices();
    const auto place = [&] (const auto& x)
    {
        return std::distance (waves.begin(), std::find_if (waves.begin(), waves.end(), [&] (const auto& w) { return w == &x.first->getInputDevice(); }));
    };
    std::sort (inputs.begin(), inputs.end(), [&] (const auto& a, const auto& b) { return place (a) < place (b); });
    return inputs;
}

BridgeListening Recorder::listening (te::EditPlaybackContext& ctx) const
{
    const auto now = juce::Time::getCurrentTime();
    auto* device = edit.engine.getDeviceManager().deviceManager.getCurrentAudioDevice();
    BridgeListening how {};
    how.rate = (uint32_t) juce::roundToInt (ctx.getSampleRate());
    how.latency = lateness();
    how.input_latency = device != nullptr ? juce::jmax (0, device->getInputLatencyInSamples()) : 0;
    how.date = now.formatted ("%Y-%m-%d").toStdString();
    how.time = now.formatted ("%H:%M:%S").toStdString();
    return how;
}

void Recorder::remember (const Project& project, int minutes)
{
    Who who;
    try
    {
        // One without an input has nothing to be remembered.
        const auto armed = minutes > 0 ? project.armed_for_sound() : rust::Vec<rust::String>();
        who = whoIs (project, armed);
    }
    catch (const std::exception&) {}
    auto* device = edit.engine.getDeviceManager().deviceManager.getCurrentAudioDevice();
    if (who.nodes.empty() || device == nullptr)
    {
        forget();
        return;
    }
    hearInputs();
    edit.getTransport().ensureContextAllocated();
    auto* ctx = edit.getCurrentPlaybackContext();
    if (ctx == nullptr)
        return forget();
    const auto rate = (uint32_t) juce::roundToInt (ctx->getSampleRate());
    const auto channels = (uint32_t) device->getActiveInputChannels().countNumberOfSetBits();
    const auto inputs = inputsOf (who, *ctx);
    if (inputs.empty() || channels == 0)
        return forget();
    try
    {
        if (! kept || keptRate != rate || keptChannels != channels)
        {
            forget();
            kept.emplace (keep_sound (rate, channels));
            keptRate = rate;
            keptChannels = channels;
        }
        std::vector<uint32_t> armed;
        for (const auto& h : who.hears)
            for (uint32_t i = 0; i < h.channels; ++i)
                armed.push_back (h.first + i);
        // An eighth of the computer's memory at most, however long that is.
        const auto most = (uint64_t) juce::jmax (512, juce::SystemStats::getMemorySizeInMegabytes()) * 1024 * 1024 / 8;
        (*kept)->keep (rust::Slice<const uint32_t> (armed.data(), armed.size()), lateness(), (uint32_t) minutes * 60, most);
        keptWho = who;
        const bool there = memory != nullptr && &memory->context == ctx && memory->attached
                        && std::equal (inputs.begin(), inputs.end(), memory->ins.begin(), memory->ins.end(),
                                       [] (const auto& a, const auto& b) { return a.first == &b->input && a.second == b->hears; });
        if (! there)
        {
            const bool was = std::exchange (memory, nullptr) != nullptr;
            if (was)
                (*kept)->cut();
            if (! isRecording())
                memory = std::make_unique<Memory> (**kept, edit, *ctx, inputs, binder.getCycle(), channels);
        }
    }
    catch (const std::exception& e)
    {
        log_info (toRust ("keeping what's played: " + juce::String::fromUTF8 (e.what())));
        forget();
    }
}

void Recorder::forget()
{
    memory.reset();
    kept.reset();
    keptWho = {};
}

juce::String Recorder::captureKept (const Project& project, int64_t songSample)
{
    if (isRecording())
        return "It's being recorded already.";
    auto* ctx = edit.getCurrentPlaybackContext();
    if (! kept || ctx == nullptr)
        return "Arm an audio track and play something first.";
    if (! project.is_on_disk())
        return "Save the project first, so the takes have a folder to go in. What you played is kept until then.";
    rust::Vec<rust::String> nodes;
    for (const auto& n : keptWho.nodes)
        nodes.push_back (rust::String (n.toStdString()));
    try
    {
        auto how = listening (*ctx);
        how.channels = keptChannels;
        for (const auto& h : keptWho.hears)
            how.hears.push_back (h);
        giving.push_back (project.capture_kept (**kept, nodes, toDevice (project, songSample), std::move (how)));
    }
    catch (const std::exception& e) { return juce::String::fromUTF8 (e.what()); }
    return {};
}

std::pair<double, uint64_t> Recorder::getKept() const
{
    return kept ? std::make_pair ((*kept)->seconds(), (*kept)->bytes()) : std::make_pair (0.0, (uint64_t) 0);
}

bool Recorder::hasPlayedAlong() const
{
    if (! kept)
        return false;
    std::vector<uint32_t> armed;
    for (const auto& h : keptWho.hears)
        for (uint32_t i = 0; i < h.channels; ++i)
            armed.push_back (h.first + i);
    return (*kept)->has_played_along (rust::Slice<const uint32_t> (armed.data(), armed.size()));
}

juce::String Recorder::openInput (const Who& who, size_t i)
{
    auto* track = dynamic_cast<te::AudioTrack*> (binder.trackForNodeId (who.nodes[i]));
    if (track == nullptr)
        return {};
    auto* input = inputFor (who.hears[i]);
    if (input == nullptr)
        return "The audio inputs are changing. Try again in a moment.";
    if (auto res = input->setTarget (track->itemID, false, nullptr); ! res)
        return "Couldn't route the input to \"" + track->getName() + "\": " + res.error();
    return {};
}

std::vector<bool> Recorder::monitoredOf (const Project& project, const std::vector<juce::String>& nodes) const
{
    if (hushed)
        return std::vector<bool> (nodes.size(), false);
    rust::Vec<rust::String> ids;
    for (const auto& n : nodes)
        ids.push_back (rust::String (n.toStdString()));
    const auto on = project.monitored (ids);
    return { on.begin(), on.end() };
}

void Recorder::followMonitors (const Project& project)
{
    if (! isRecording() || ear == nullptr)
        return;
    const auto& who = ear->who;
    const auto wanted = monitoredOf (project, who.nodes);
    for (size_t i = 0; i < who.nodes.size() && i < wanted.size() && i < heard.size(); ++i)
    {
        if (wanted[i] == heard[i])
            continue;
        heard[i] = wanted[i];
        if (wanted[i])
            (void) openInput (who, i);
        else if (auto* track = binder.trackForNodeId (who.nodes[i]))
            if (auto* input = inputFor (who.hears[i]))
            {
                (void) input->removeTarget (track->itemID, nullptr);
                // Tracktion does so by itself only for an input's last track.
                edit.restartPlayback();
            }
    }
}

juce::String Recorder::openInputs (const Project& project, const Who& who)
{
    auto* ctx = edit.getCurrentPlaybackContext();
    if (ctx == nullptr)
        return "There's no audio device to record from. Pick one in Settings.";
    // They aren't armed in Tracktion, which would record them too.
    for (auto* in : ctx->getAllInputs())
        if (in->getInputDevice().getDeviceType() == te::InputDevice::waveDevice)
            for (auto target : in->getTargets())
                (void) in->removeTarget (target, nullptr);
    heard = monitoredOf (project, who.nodes);
    for (size_t i = 0; i < who.nodes.size() && i < heard.size(); ++i)
        if (heard[i])
            if (auto why = openInput (who, i); why.isNotEmpty())
                return why;
    return {};
}

void Recorder::playsOn (const rust::Vec<rust::String>& notes)
{
    playedOn.clear();
    for (const auto& n : notes)
        playedOn.push_back (toJuce (n));
}

juce::String Recorder::start (const Project& project, const rust::Vec<rust::String>& nodes, const BridgeRecordPlan& plan, const rust::Vec<rust::String>& notes)
{
    if (isRecording())
        return {};
    finish();
    // With only notes to record there's no input to open and no file to make.
    const bool sound = ! nodes.empty();
    if (auto why = sound ? whyNot (project, nodes) : juce::String(); why.isNotEmpty())
        return why;
    if (sound)
        hearInputs();
    edit.getTransport().ensureContextAllocated();
    const auto who = whoIs (project, nodes);
    binder.keepRecorded (who.nodes);
    if (auto why = openInputs (project, who); why.isNotEmpty())
        return why;
    // The graph with the inputs in it, now: its delay is part of the plan.
    edit.dispatchPendingUpdatesSynchronously();
    if (auto why = sound ? listenTo (project, nodes) : juce::String(); why.isNotEmpty())
    {
        releaseInputs();
        return why;
    }
    if (ear != nullptr)
        (*ear->capture)->record (toDevice (project, plan.from), toDevice (project, plan.to));
    restMemory();
    playsOn (notes);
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
    std::vector<juce::String> ids;
    for (const auto& n : nodes)
        ids.push_back (toJuce (n));
    binder.keepRecorded (ids);
    if (listenTo (project, nodes).isEmpty())
        state = State::listening;
}

juce::String Recorder::punchIn (const Project& project, const rust::Vec<rust::String>& nodes, const rust::Vec<rust::String>& notes)
{
    if (isRecording())
        return {};
    if (nodes.empty())
    {
        finish();
        playsOn (notes);
        state = State::punchedIn;
        return {};
    }
    if (auto why = whyNot (project, nodes); why.isNotEmpty())
        return why;
    const auto who = whoIs (project, nodes);
    // Something else was armed or chosen since, or the sound now comes later than what
    // it's listening with: from here on, then.
    const bool ready = ear != nullptr && ear->who == who && ear->late == lateness() && (*ear->capture)->problem().empty();
    if (! ready)
    {
        finish();
        if (auto why = listenTo (project, nodes); why.isNotEmpty())
            return why;
    }
    const auto window = project.punch_window();
    (*ear->capture)->punch_in (toDevice (project, window[0]), toDevice (project, window[1]));
    restMemory();
    playsOn (notes);
    state = State::punchedIn;
    if (auto why = openInputs (project, who); why.isNotEmpty())
    {
        finish();
        return why;
    }
    return {};
}

void Recorder::punchOut (const Project& project)
{
    if (state != State::punchedIn)
        return;
    if (ear == nullptr)
        return finish();
    (*ear->capture)->punch_out();
    rust::Vec<rust::String> nodes = (*ear->capture)->nodes();
    finish();
    releaseInputs();
    // And ready for the next one.
    if (edit.getTransport().isPlaying())
        listen (project, nodes);
}

void Recorder::restMemory()
{
    // What's recorded is on the disk: not here as well.
    if (std::exchange (memory, nullptr) != nullptr && kept)
        (*kept)->cut();
}

void Recorder::finish()
{
    state = State::idle;
    playedOn.clear();
    if (ear == nullptr)
        return;
    (*ear->capture)->stop();
    ending.push_back (std::move (ear)); // what was played is still to be heard
}

juce::String Recorder::poll()
{
    for (size_t i = 0; i < giving.size();)
    {
        if (! giving[i]->is_done())
        {
            ++i;
            continue;
        }
        // Taken first: onRecorded may come back here.
        auto done = std::move (giving[i]);
        giving.erase (giving.begin() + (std::ptrdiff_t) i);
        if (onRecorded)
            onRecorded (std::move (done));
    }
    for (size_t i = 0; i < ending.size();)
    {
        if (! (*ending[i]->capture)->is_done())
        {
            ++i;
            continue;
        }
        handOver (i);
    }
    // Counted all the time, so that what was late before isn't this take's.
    const auto dropped = late.more (edit.engine.getDeviceManager().deviceManager);
    if (ear == nullptr || ! isRecording())
        return {};
    if (dropped > 0)
        (*ear->capture)->dropout();
    return toJuce ((*ear->capture)->problem());
}

void Recorder::handOver (size_t i)
{
    // Taken first: onRecorded may come back here.
    auto done = std::move (ending[i]);
    ending.erase (ending.begin() + (std::ptrdiff_t) i);
    done->detach();
    auto capture = std::move (*done->capture);
    if (onRecorded)
        onRecorded (std::move (capture));
}

void Recorder::flush (int inputMs)
{
    finish();
    // The rest of the input comes with the next blocks.
    for (auto until = juce::Time::getMillisecondCounterHiRes() + inputMs; ! ending.empty() && juce::Time::getMillisecondCounterHiRes() < until;)
    {
        poll();
        if (! ending.empty())
            juce::Thread::sleep (2);
    }
    while (! giving.empty())
    {
        auto done = std::move (giving.front());
        giving.erase (giving.begin());
        if (onRecorded)
            onRecorded (std::move (done)); // waits for the disk
    }
    // A slow disk isn't done by now. `add_capture` waits for it, however long
    // it takes: left here, a take would miss its song, or get into the next.
    while (! ending.empty())
        handOver (0);
}

rust::Vec<BridgeWord> Recorder::words (const AroundWatch::Reading& around) const
{
    if (ear == nullptr || ! isRecording())
        return {};
    auto& devices = edit.engine.getDeviceManager().deviceManager;
    BridgeAround a;
    a.free = around.free;
    // ASIO goes past the system, and past what it allows.
    a.refused = around.refused && devices.getCurrentAudioDeviceType() != "ASIO";
    a.device = devices.getAudioDeviceSetup().inputDeviceName.toStdString();
    return (*ear->capture)->words (a);
}

const Capture* Recorder::getShown() const
{
    const auto* shown = isRecording() ? ear.get() : ending.empty() ? nullptr : ending.back().get();
    return shown != nullptr && shown->capture ? &**shown->capture : nullptr;
}

std::vector<juce::String> Recorder::getRecordingNodes() const
{
    if (! isRecording())
        return {};
    auto all = ear != nullptr ? ear->who.nodes : std::vector<juce::String>();
    all.insert (all.end(), playedOn.begin(), playedOn.end());
    return all;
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
    // `remember` comes back for the new one: what's held stays.
    if (memory != nullptr && edit.getCurrentPlaybackContext() != &memory->context)
    {
        memory.reset();
        if (kept)
            (*kept)->cut();
    }
    // The input it listened on has gone: that's the end of it.
    if (ear != nullptr && edit.getCurrentPlaybackContext() != &ear->context)
        finish();
}

} // namespace bl
