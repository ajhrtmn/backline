// SPDX-License-Identifier: GPL-3.0-or-later
#include "SongRender.h"
#include "BuiltInPlugins.h"
#if JUCE_LINUX
 #include <pthread.h>
 #include <sched.h>
#elif JUCE_WINDOWS
 #ifndef NOMINMAX
  #define NOMINMAX
 #endif
 #include <windows.h>
#endif

namespace te = tracktion;

namespace bl
{

/** What the engine is asked while a graph is made, for this one only. */
struct ForThisGraph
{
    ForThisGraph (te::Engine& e, bool alone) : behaviour (dynamic_cast<EngineBehaviour*> (&e.getEngineBehaviour()))
    {
        if (behaviour == nullptr)
            return;
        leaves = behaviour->bypassedLeaveGraph;
        cores = behaviour->fewerCores;
        // Half of them: the song may play meanwhile.
        behaviour->fewerCores = alone ? 1 : juce::jmax (1, behaviour->getNumberOfCPUsToUseForAudio() / 2);
    }
    ~ForThisGraph()
    {
        if (behaviour == nullptr)
            return;
        behaviour->bypassedLeaveGraph = leaves;
        behaviour->fewerCores = cores;
    }
    EngineBehaviour* const behaviour;
    bool leaves = false;
    int cores = 0;
};

/** What Tracktion renders at a time. */
static constexpr int blockSize = 512;

SongRender::SongRender (te::Engine& engine, rust::Box<EngineSong> song, const From& from, Taker& t, const Stretch& stretch)
    : taker (t), part (stretch)
{
    const ForThisGraph just (engine, part.giveWay);
    const auto rate = juce::jlimit (8000.0, 768000.0, part.rate > 0 ? part.rate : (double) song->sample_rate());
    edit = createBindableEdit (engine);
    binder = std::make_unique<EditBinder> (*edit);
    // A plugin that finds none plays as it does fresh from the shop.
    binder->setStateLoader (from.states);
    binder->keepEngineEffectStates = from.engineEffectsToo;
    // Low latency mode, the click and the browser's preview are the window's.
    binder->buildApart (std::move (song), [&] (const juce::String& id)
    {
        const auto f = from.files (id);
        // The renderer waits for a file it can't open, and would for ever.
        if (f.existsAsFile() && te::AudioFile (engine, f).isValid())
            return f;
        missing.insert (id);
        return juce::File();
    });
    for (size_t i = 0; i < binder->getSong().nodes().size() && problem.isEmpty(); ++i)
        if (binder->getSong().rough (i))
            problem = "its clips are still being stretched, so try again in a moment";
    if (problem.isNotEmpty())
    {
        done = true;
        return;
    }
    taker.lacks (getNumMissing(), binder->getNumMissingPlugins());
    offTheDevice = std::make_unique<te::Edit::ScopedRenderStatus> (*edit, false);

    songEnd = te::toSamples (edit->getLength(), rate);
    mostTail = (int64_t) (tailSeconds * rate);
    quietTail = (int64_t) (quietSeconds * rate);
    te::Renderer::Parameters r (*edit);
    r.sampleRateForAudio = rate;
    r.blockSizeForAudio = blockSize;
    r.audioFormat = engine.getAudioFileFormatManager().getWavFormat(); // unused: no file of its own
    r.bitDepth = 24;
    r.tracksToDo = te::toBitSet (te::getAllTracks (*edit));
    r.usePlugins = true;
    r.useMasterPlugins = true;
    r.canRenderInMono = false;
    // Longer than it gets: `addBlock` says when it's over, so that this
    // thread, and never the other, takes the graph down again.
    const auto begin = te::TimePosition::fromSeconds ((double) part.from / rate);
    r.time = { begin, std::max (begin, te::toPosition (edit->getLength())) + te::TimeDuration::fromSeconds (tailSeconds + 10.0) };
    task = te::render_utils::createRenderTask (r, "Render", nullptr, this);
    if (task == nullptr || songEnd <= 0)
    {
        empty = true;
        done = true;
        return;
    }
    // The first turn makes the player, which has to happen here.
    task->runJob();
    if (task->errorMessage.isNotEmpty())
    {
        problem = task->errorMessage;
        done = true;
        return;
    }
    thread = std::thread ([this] { work(); });
}

SongRender::~SongRender()
{
    stop = true;
    if (thread.joinable())
        thread.join();
    task = nullptr;
    offTheDevice = nullptr;
    binder = nullptr;
    edit = nullptr;
}

float SongRender::getProgress() const
{
    const auto all = part.most > 0 ? part.most : songEnd - part.from;
    return all > 0 ? juce::jlimit (0.0f, 1.0f, (float) ((double) frames / (double) all)) : 0.0f;
}

void SongRender::letOthersFirst()
{
    // On a Mac and on Windows what plays is real-time or raised, and goes first
    // anyway. Here it may be neither: then whoever plays mustn't wait for this
    // thread's turn to end.
   #if JUCE_LINUX
    sched_param none {};
    pthread_setschedparam (pthread_self(), SCHED_IDLE, &none);
   #elif JUCE_WINDOWS
    SetThreadPriority (GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
   #endif
}

/** Its own thread. */
void SongRender::work()
{
    juce::Thread::setCurrentThreadName ("Render");
    if (part.giveWay)
        letOthersFirst();
    auto last = frames.load();
    auto moved = juce::Time::getMillisecondCounter();
    while (going())
    {
        if (paused)
        {
            juce::Thread::sleep (20);
            moved = juce::Time::getMillisecondCounter();
            continue;
        }
        const bool more = task->runJob() == juce::ThreadPoolJob::jobNeedsRunningAgain;
        if (const auto now = frames.load(); now != last)
        {
            last = now;
            moved = juce::Time::getMillisecondCounter();
        }
        else if (juce::Time::getMillisecondCounter() - moved > 15000)
            problem = "something in it can't be read";
        if (! more && going())
            problem = task->errorMessage.isNotEmpty() ? task->errorMessage : juce::String ("it stopped before the end");
    }
    if (whole && ! stop && refusal.isEmpty())
    {
        try { taker.over(); }
        catch (const std::exception& e) { refusal = juce::String::fromUTF8 (e.what()); }
    }
    done = true;
}

void SongRender::addBlock (juce::int64, const juce::AudioBuffer<float>& b, int offset, int count)
{
    if (whole || refusal.isNotEmpty() || count <= 0 || b.getNumChannels() < 1)
        return;
    try
    {
        // The song's plugins make it late, and Tracktion leaves that much out
        // of the first block, but hands over the block's beginning in place of
        // its end (NodeRenderContext::writeAudioBlock forgets the view's
        // offset): the end is right behind it. Exporting.cpp has a test that
        // fails once they've mended it.
        const auto left = frames == 0 ? juce::jmax (0, blockSize - count) : 0;
        if (part.most > 0)
            count = (int) juce::jmin ((int64_t) count, part.most - frames);
        const auto n = (size_t) count;
        const auto side = [&] (int c) { return rust::Slice<const float> (b.getReadPointer (juce::jmin (c, b.getNumChannels() - 1)) + offset + left, n); };
        taker.add (side (0), side (1));
        const auto done = frames += count;
        const auto past = part.from + done - songEnd;
        whole = (part.most > 0 && done >= part.most) || past >= mostTail || (past >= 0 && (int64_t) taker.quietFor() >= quietTail);
    }
    catch (const std::exception& e) { refusal = juce::String::fromUTF8 (e.what()); }
}

} // namespace bl
