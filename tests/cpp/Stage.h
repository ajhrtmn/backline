// A song in the engine on a device run by hand, and what came out of it: for
// the tests of what is heard while something plays.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include "Harness.h"
#include "RealtimeGuard.h"
#include "Recorder.h"
#include "Transport.h"

#include <random>
#include <thread>

namespace
{
constexpr double rate = 48000.0;
constexpr int block = 256;

double nowMs() { return juce::Time::getMillisecondCounterHiRes(); }

/** All of the audio on the device's own thread, to watch it. */
struct OneThread : HeadlessBehaviour
{
    int getNumberOfCPUsToUseForAudio() override { return 1; }
};

/** A minute of tone and a minute of silence: written once, for every Stage. */
struct Sounds
{
    juce::TemporaryFile tone { ".wav" }, quiet { ".wav" };
    /** What stands for the tone's stretched copies: the same sound, but
        other files, so that a clip left in the wrong one shows. */
    std::array<juce::TemporaryFile, 5> copies { juce::TemporaryFile { ".wav" }, juce::TemporaryFile { ".wav" }, juce::TemporaryFile { ".wav" },
                                                juce::TemporaryFile { ".wav" }, juce::TemporaryFile { ".wav" } };

    Sounds()
    {
        writeTone (tone.getFile(), rate, 441.0, 60.0);
        for (auto& c : copies)
            tone.getFile().copyFileTo (c.getFile());
        juce::WavAudioFormat wav;
        std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (quiet.getFile()), rate, 1, 24, {}, 0));
        juce::AudioBuffer<float> none (1, (int) rate * 60);
        none.clear();
        w->writeFromAudioSampleBuffer (none, 0, none.getNumSamples());
    }
};

/** A number from the environment. */
inline int fromEnvironment (const char* name, int usual)
{
    const auto v = juce::SystemStats::getEnvironmentVariable (name, {});
    return v.isEmpty() ? usual : v.getIntValue();
}

inline double perfSlack()
{
    const auto v = juce::SystemStats::getEnvironmentVariable ("BL_PERF_SLACK", {});
    return v.isEmpty() ? 1.0 : juce::jmax (1.0, v.getDoubleValue());
}

/** A song in the engine, on a device run by hand. */
struct Stage
{
    te::Engine engine;
    static Sounds& sounds() { static Sounds s; return s; }
    juce::TemporaryFile& tone = sounds().tone;
    juce::TemporaryFile& quiet = sounds().quiet;
    rust::Box<bl::Project> song { bl::project_new() };
    std::unique_ptr<te::Edit> edit;
    std::unique_ptr<bl::EditBinder> binder;
    juce::AudioBuffer<float> buf { 2, block };
    std::vector<float> heard;
    /** Where a test's own files are; the tone and the silence if it's empty. */
    std::function<juce::File (const juce::String&)> own;
    /** Where the song is, if it's in a folder, and what its tone and its
        silence are called there. Lines go on saying "tone" and "quiet". */
    juce::File folder;
    juce::String toneId { "tone" }, quietId { "quiet" };

    explicit Stage (std::unique_ptr<HeadlessBehaviour> behaviour = std::make_unique<HeadlessBehaviour>())
        : engine (std::make_unique<bl::EngineSettings> ("BacklineTests"), nullptr, std::move (behaviour))
    {
        bl::registerBuiltInPlugins (engine);
        engine.getPluginManager().createBuiltInType<DelayInvertPlugin>();
        edit = bl::createBindableEdit (engine);
        binder = std::make_unique<bl::EditBinder> (*edit);
        auto& dm = engine.getDeviceManager();
        // Tracktion plays a silent block, and holds the song there, when the
        // last one took too long. Here a stalled machine would do that.
        dm.setCpuLimitBeforeMuting (1.0e9);
        te::HostedAudioDeviceInterface::Parameters p;
        p.sampleRate = rate;
        p.blockSize = block;
        io().initialise (p);
        io().prepareToPlay (rate, block);
        dm.dispatchPendingUpdates();
        // Tracktion's first look at the MIDI devices stops the transport, and
        // comes seconds later by itself: have it now.
        dm.rescanMidiDeviceList();
        juce::MessageManager::getInstance()->runDispatchLoopUntil (60);
        dm.dispatchPendingUpdates();
        for (const char* line : { "click off", "countin 0", "track.add audio Tone", "clip.add Tone tone 0s 60s" })
            song->run_command (line, 0);
    }

    ~Stage()
    {
        edit->getTransport().stop (false, true);
        binder = nullptr;
        edit = nullptr;
        engine.getDeviceManager().deviceManager.closeAudioDevice();
        engine.getDeviceManager().removeHostedAudioDeviceInterface();
        leaveFolder();
    }

    /** A new song, empty, in a folder of its own. */
    void inFolder()
    {
        leaveFolder();
        folder = juce::File::createTempFile ("song");
        folder.createDirectory();
        song = bl::project_create_at (bl::toRust (path()), "Song");
        song->run_command ("track.add audio Files", 0);
        auto import = [this] (const juce::TemporaryFile& f)
        {
            return bl::toJuce (song->import_audio (song->nodes()[0].id, bl::toRust (f.getFile().getFullPathName()), 0).asset);
        };
        toneId = import (tone);
        quietId = import (quiet);
        song->run_command ("track.delete Files", 0);
    }
    juce::String path() const { return folder.getChildFile ("Song.backline").getFullPathName(); }
    /** The song closed and opened again. */
    void again()
    {
        song->close_session();
        song = bl::project_open_at (bl::toRust (path()));
    }
    void leaveFolder()
    {
        if (folder == juce::File())
            return;
        song->close_session();
        song = bl::project_new();
        folder.deleteRecursively();
        folder = juce::File();
        toneId = "tone";
        quietId = "quiet";
    }

    te::HostedAudioDeviceInterface& io()  { return engine.getDeviceManager().getHostedAudioDeviceInterface(); }
    void run (const juce::String& line)   { song->run_command (bl::toRust (line.replace (" tone ", " " + toneId + " ").replace (" quiet ", " " + quietId + " ")), 0); }
    bl::EditBinder::AssetResolver files()
    {
        return [this] (const juce::String& id)
        {
            if (own)
                return own (id);
            if (id.startsWith (toneId + "@"))
                return sounds().copies[(size_t) (id.hashCode64() & 0xffff) % sounds().copies.size()].getFile();
            return id.startsWith (toneId) ? tone.getFile() : quiet.getFile();
        };
    }
    void bind()   { binder->rebuild (*song, files()); }
    void apply()  { binder->apply (*song, files()); }
    /** What the engine still has to do on this thread, now. */
    void settle() { edit->dispatchPendingUpdatesSynchronously(); }

    /** `count` tracks of silence with `clips` clips and two plugins each. */
    void others (int count, int clips)
    {
        for (int t = 1; t <= count; ++t)
        {
            const auto name = "T" + juce::String (t);
            run ("track.add audio " + name);
            for (int c = 0; c < clips; ++c)
                run ("clip.add " + name + " quiet " + juce::String (c * 5) + "s 4s");
            run ("insert.add " + name + " compressor");
            run ("insert.add " + name + " gate");
        }
    }

    /** Playing, with the first block already out: Tracktion's timer takes a
        playhead that hasn't moved yet for one that was stopped, and here no
        device runs by itself. */
    void start()
    {
        settle();
        edit->getTransport().setPosition (te::TimePosition());
        edit->getTransport().play (false);
        sound();
    }

    /** From the top, everything new. Tracktion opens a clip's file when it's
        first played and is silent until it has, so again until the tone is
        there from the first block on (`atOnce`): every run starts alike. */
    void play (bool atOnce = true)
    {
        start();
        for (int i = 0; i < 40; ++i)
        {
            sound();
            juce::MessageManager::getInstance()->runDispatchLoopUntil (2);
        }
        for (int tries = 0; tries < 50; ++tries)
        {
            edit->getTransport().stop (false, false);
            bind();
            settle();
            sound (4);
            heard.clear();
            start();
            if (! atOnce || std::any_of (heard.begin(), heard.end(), [] (float x) { return x != 0.0f; }))
                return;
        }
        CHECK (false); // the tone never came
    }

    /** Whether something is still heard at the end. */
    bool soundsYet() const
    {
        return heard.size() > 4096 && std::any_of (heard.end() - 4096, heard.end(), [] (float x) { return std::abs (x) > 0.005f; });
    }

    /** One block through the device; what came out is kept (left). */
    void sound (int blocks = 1)
    {
        for (int i = 0; i < blocks; ++i)
        {
            buf.clear();
            juce::MidiBuffer midi;
            io().processBlock (buf, midi);
            const auto* l = buf.getReadPointer (0);
            heard.insert (heard.end(), l, l + block);
        }
    }
};

/** The biggest difference over what both have, from `from` on. */
inline float apart (const juce::AudioBuffer<float>& a, const juce::AudioBuffer<float>& b, int from = 0)
{
    float most = 0;
    for (int c = 0; c < 2; ++c)
        for (int i = from; i < juce::jmin (a.getNumSamples(), b.getNumSamples()); ++i)
            most = juce::jmax (most, std::abs (a.getSample (c, i) - b.getSample (juce::jmin (c, b.getNumChannels() - 1), i)));
    return most;
}

/** What the device plays, both sides, from the top. These blocks come far
    faster than real ones, and what the disk hasn't brought in time is silent:
    then it's played again, out loud. */
inline juce::AudioBuffer<float> played (Stage& s, double seconds, int tries = 5)
{
    s.play (false);
    s.edit->getTransport().stop (false, false);
    s.bind();
    s.settle();
    s.sound (4);
    const auto blocks = (int) (seconds * rate) / block;
    juce::AudioBuffer<float> b (2, blocks * block);
    auto& cache = s.engine.getAudioFileManager().cache;
    (void) cache.hasCacheMissed (true);
    for (int i = 0; i < blocks; ++i)
    {
        i == 0 ? s.start() : s.sound();
        for (int c = 0; c < 2; ++c)
            b.copyFrom (c, i * block, s.buf, c, 0, block);
    }
    s.edit->getTransport().stop (false, false);
    if (cache.hasCacheMissed (true) && tries > 1)
    {
        std::cout << "  the disk was too slow for this test's blocks: playing it again\n";
        juce::Thread::sleep (50);
        return played (s, seconds, tries - 1);
    }
    return b;
}

/** The song from `from` to `to` seconds, made offline in blocks this long. */
inline juce::AudioBuffer<float> made (Stage& s, int blockSize, double from, double to)
{
    s.settle();
    te::TransportControl::stopAllTransports (s.engine, false, true);
    const te::Edit::ScopedRenderStatus offTheDevice (*s.edit, true);
    juce::TemporaryFile out (".wav");
    juce::Array<te::Track*> all;
    s.edit->visitAllTracksRecursive ([&] (te::Track& t) { all.add (&t); return true; });
    te::Renderer::Parameters r (*s.edit);
    r.destFile = out.getFile();
    r.audioFormat = s.engine.getAudioFileFormatManager().getWavFormat();
    r.bitDepth = 32;
    r.sampleRateForAudio = rate;
    r.blockSizeForAudio = blockSize;
    r.time = { te::TimePosition::fromSeconds (from), te::TimePosition::fromSeconds (to) };
    r.tracksToDo = te::toBitSet (all);
    r.usePlugins = r.useMasterPlugins = true;
    r.canRenderInMono = false;
    auto task = te::render_utils::createRenderTask (r, "Test", nullptr, nullptr);
    CHECK (task != nullptr);
    while (task != nullptr && task->runJob() == juce::ThreadPoolJob::jobNeedsRunningAgain)
        ;
    juce::WavAudioFormat wav;
    std::unique_ptr<juce::AudioFormatReader> reader (wav.createReaderFor (out.getFile().createInputStream().release(), true));
    CHECK (reader != nullptr && reader->numChannels == 2);
    juce::AudioBuffer<float> b (2, reader != nullptr ? (int) reader->lengthInSamples : 0);
    if (reader != nullptr)
        reader->read (&b, 0, b.getNumSamples(), 0, true, true);
    return b;
}

inline juce::AudioBuffer<float> stretchOf (const juce::AudioBuffer<float>& b, int from, int count)
{
    juce::AudioBuffer<float> out (2, juce::jmax (0, juce::jmin (count, b.getNumSamples() - from)));
    for (int c = 0; c < 2; ++c)
        out.copyFrom (c, 0, b, c, from, out.getNumSamples());
    return out;
}

/** A place both the device's blocks and the export's begin at. Tracktion
    comes into a clip that starts within a block a part of a sample late, by
    how long its blocks are, and has caught up by the next one. */
inline juce::String even (int blocks) { return juce::String (blocks * 512 / rate, 7) + "s"; }

/** Everything the binder set, and the time plugins keep. */
juce::String everything (const Stage& s)
{
    return bl::EditBinder::describeAll (*s.edit) + "clock " + s.binder->describeClock() + "\n";
}
} // namespace
