// A song in a folder of its own, with an engine to render it: for the tests of
// what a whole song sounds like after something was done to it.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include "Rendering.h"
#include "Stage.h"

namespace
{
/** -120 dB: M6's exit test. */
[[maybe_unused]] constexpr float nothing = 1.0e-6f;

inline juce::String db (float x) { return juce::String (juce::Decibels::gainToDecibels (x, -200.0f), 1) + " dB"; }

/** A song in a folder, with the engine to render it. */
struct Song
{
    juce::File dir = juce::File::createTempFile ("song");
    te::Engine engine { std::make_unique<bl::EngineSettings> ("BacklineTests"), nullptr, std::make_unique<HeadlessBehaviour>() };
    rust::Box<bl::Project> song;

    explicit Song (std::initializer_list<const char*> lines = {}) : song (made())
    {
        bl::registerBuiltInPlugins (engine);
        for (const char* l : lines)
            run (l);
    }
    ~Song()
    {
        song->close_session();
        dir.deleteRecursively();
    }
    rust::Box<bl::Project> made()
    {
        dir.createDirectory();
        return bl::project_create_at (bl::toRust (dir.getChildFile ("Song.backline").getFullPathName()), "Song");
    }

    void run (const juce::String& line)
    {
        song->run_command (bl::toRust (line), 0);
    }
    bool can (const juce::String& line)
    {
        try { run (line); return true; }
        catch (const std::exception&) { return false; }
    }
    juce::String id (const juce::String& name) { return bl::toJuce (song->nodes()[(size_t) nodeIndex (*song, name.toRawUTF8())].id); }

    /** A track that plays `seconds` of a sound of its own from `at`. */
    void track (const juce::String& name, double seconds, double at = 0, double fileRate = rate)
    {
        const auto f = dir.getChildFile (name + ".wav");
        juce::WavAudioFormat wav;
        juce::Random random (name.hashCode());
        {
            std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (f), fileRate, 2, 24, {}, 0));
            juce::AudioBuffer<float> b (2, (int) (seconds * fileRate));
            const auto hz = 80.0 + random.nextInt (900);
            for (int c = 0; c < 2; ++c)
                for (int i = 0; i < b.getNumSamples(); ++i)
                    b.setSample (c, i, 0.15f * (float) std::sin (i * hz * juce::MathConstants<double>::twoPi / fileRate) + 0.05f * (random.nextFloat() - 0.5f));
            w->writeFromAudioSampleBuffer (b, 0, b.getNumSamples());
        }
        if (nodeIndex (*song, name.toRawUTF8()) < 0)
            run ("track.add audio " + name);
        song->import_audio (bl::toRust (id (name)), bl::toRust (f.getFullPathName()), (int64_t) (at * rate));
    }

    juce::AudioBuffer<float> mix() { return mixOf (engine, *song, filesOf (song)); }
    bl::SongPrint::Result bounce (const juce::String& name) { return print (engine, song, jobFor (*song, name, false)); }
    bl::SongPrint::Result freeze (const juce::String& name) { return print (engine, song, jobFor (*song, name, true)); }
    bl::BridgePrintJob range (const juce::String& name, double from, double to)
    {
        auto j = jobFor (*song, name, false);
        j.range = true;
        j.from = (int64_t) (from * rate);
        j.to = (int64_t) (to * rate);
        return j;
    }
    /** Files left over from prints. */
    int leftOver() const
    {
        return dir.getChildFile ("Song.backline").getNumberOfChildFiles (juce::File::findFiles, "print-*")
               + dir.getChildFile ("Song.backline").findChildFiles (juce::File::findFiles, true, "print-*").size();
    }
};
} // namespace
