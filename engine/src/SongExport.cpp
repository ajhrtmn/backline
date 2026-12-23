// SPDX-License-Identifier: GPL-3.0-or-later
#include "SongExport.h"
#include "BuiltInPlugins.h"

namespace te = tracktion;

namespace bl
{

/** What the engine is asked while a graph is made, for this one only. */
struct ForThisGraph
{
    explicit ForThisGraph (te::Engine& e) : behaviour (dynamic_cast<EngineBehaviour*> (&e.getEngineBehaviour()))
    {
        if (behaviour == nullptr)
            return;
        leaves = behaviour->bypassedLeaveGraph;
        cores = behaviour->fewerCores;
        // Half of them: the song may play meanwhile.
        behaviour->fewerCores = juce::jmax (1, behaviour->getNumberOfCPUsToUseForAudio() / 2);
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

SongExport::SongExport (te::Engine& engine, const Project& project, const EditBinder::AssetResolver& resolve, rust::Box<Export> file)
    : out (std::move (file))
{
    const ForThisGraph just (engine);
    const auto rate = juce::jlimit (8000.0, 768000.0, (double) project.sample_rate());
    edit = createBindableEdit (engine);
    binder = std::make_unique<EditBinder> (*edit);
    // Low latency mode, the click and the browser's preview are the window's.
    binder->buildApart (project, [&] (const juce::String& id)
    {
        const auto f = resolve (id);
        // The renderer waits for a file it can't open, and would for ever.
        if (f.existsAsFile() && te::AudioFile (engine, f).isValid())
            return f;
        missing.insert (id);
        return juce::File();
    });
    for (size_t i = 0; i < binder->getSong().nodes().size() && problem.isEmpty(); ++i)
        if (binder->getSong().rough (i))
            problem = "Its clips are still being stretched. Try again in a moment.";
    if (problem.isNotEmpty())
    {
        done = true;
        return;
    }
    offTheDevice = std::make_unique<te::Edit::ScopedRenderStatus> (*edit, false);

    songEnd = te::toSamples (edit->getLength(), rate);
    mostTail = (int64_t) (tailSeconds * rate);
    quietTail = (int64_t) (quietSeconds * rate);
    te::Renderer::Parameters r (*edit);
    r.sampleRateForAudio = rate;
    r.blockSizeForAudio = 512;
    r.audioFormat = engine.getAudioFileFormatManager().getWavFormat(); // unused: no file of its own
    r.bitDepth = 24;
    r.tracksToDo = te::toBitSet (te::getAllTracks (*edit));
    r.usePlugins = true;
    r.useMasterPlugins = true;
    r.canRenderInMono = false;
    // Longer than it gets: `addBlock` says when it's over, so that this
    // thread, and never the other, takes the graph down again.
    r.time = { te::TimePosition(), edit->getLength() + te::TimeDuration::fromSeconds (tailSeconds + 10.0) };
    task = te::render_utils::createRenderTask (r, "Export", nullptr, this);
    if (task == nullptr || songEnd <= 0)
    {
        problem = "There's nothing in the song to export yet.";
        done = true;
        return;
    }
    // The first turn makes the player, which has to happen here.
    task->runJob();
    if (task->errorMessage.isNotEmpty())
    {
        problem = "The song couldn't be exported: " + task->errorMessage + ".";
        done = true;
        return;
    }
    thread = std::thread ([this] { work(); });
}

SongExport::~SongExport()
{
    stop = true;
    if (thread.joinable())
        thread.join();
    task = nullptr;
    offTheDevice = nullptr;
    binder = nullptr;
    edit = nullptr;
}

float SongExport::getProgress() const
{
    return songEnd > 0 ? juce::jlimit (0.0f, 1.0f, (float) ((double) frames / (double) songEnd)) : 0.0f;
}

/** Its own thread. */
void SongExport::work()
{
    juce::Thread::setCurrentThreadName ("Export");
    auto last = frames.load();
    auto moved = juce::Time::getMillisecondCounter();
    while (! stop && ! whole && problem.isEmpty())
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
            problem = "The song couldn't be exported: something in it can't be read.";
        if (! more && ! whole && problem.isEmpty())
            problem = "The song couldn't be exported" + (task->errorMessage.isNotEmpty() ? ": " + task->errorMessage : juce::String()) + ".";
    }
    done = true;
}

void SongExport::addBlock (juce::int64, const juce::AudioBuffer<float>& b, int offset, int count)
{
    if (whole || count <= 0 || b.getNumChannels() < 1)
        return;
    try
    {
        const auto n = (size_t) count;
        const auto side = [&] (int c) { return rust::Slice<const float> (b.getReadPointer (juce::jmin (c, b.getNumChannels() - 1), offset), n); };
        (*out)->add (side (0), side (1));
        const auto past = (frames += count) - songEnd;
        whole = past >= mostTail || (past >= 0 && (int64_t) (*out)->quiet_for() >= quietTail);
    }
    catch (const std::exception& e) { problem = juce::String::fromUTF8 (e.what()); }
}

SongExport::Result SongExport::finish()
{
    if (thread.joinable())
        thread.join();
    task = nullptr;
    if (problem.isEmpty() && whole && out.has_value())
    {
        try { return { toJuce (finish_export (std::move (*std::exchange (out, std::nullopt)), (uint64_t) songEnd, (uint32_t) missing.size())), false }; }
        catch (const std::exception& e) { problem = juce::String::fromUTF8 (e.what()); }
    }
    out.reset();
    return { problem.isNotEmpty() ? problem : juce::String ("The export was stopped."), true };
}

} // namespace bl
