// Ten seconds of noise in a song in a folder, and what's heard of it: for the
// tests that look for a sample out of place.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include "Installed.h"

namespace
{
/** -120 dB. */
constexpr float nothing = 1.0e-6f;

/** Ten seconds of noise, both sides: what would show a sample out of place. */
inline juce::File noise (const juce::TemporaryFile& to, double fileRate = rate)
{
    juce::Random random (5);
    juce::AudioBuffer<float> b (2, (int) (fileRate * 10.0));
    for (int c = 0; c < 2; ++c)
        for (int i = 0; i < b.getNumSamples(); ++i)
            b.setSample (c, i, 0.5f * random.nextFloat() - 0.25f);
    juce::WavAudioFormat wav;
    std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (to.getFile()), fileRate, 2, 24, {}, 0));
    w->writeFromAudioSampleBuffer (b, 0, b.getNumSamples());
    return to.getFile();
}

inline float dbApart (const juce::AudioBuffer<float>& a, const juce::AudioBuffer<float>& b, int from = 0)
{
    CHECK (a.getNumSamples() > 0 && b.getNumSamples() > 0);
    return juce::Decibels::gainToDecibels (apart (a, b, from), -200.0f);
}

inline int clipsOn (Stage& s, const char* track)
{
    const auto song = s.song->engine_song (*bl::engine_song_blank());
    return (int) song->clips ((size_t) nodeIndex (*s.song, track)).size();
}

/** A song in a folder, so files can be converted, stretched and written:
    ten seconds of noise at 44.1 kHz on Old, at 48 kHz on New. */
struct OnDisk
{
    juce::File dir = juce::File::createTempFile ("cutting");
    Stage s;

    OnDisk()
    {
        CHECK (dir.createDirectory().wasOk());
        s.song = bl::project_create_at (bl::toRust (dir.getChildFile ("Song.backline").getFullPathName()), "Song");
        lines (s, { "click off", "countin 0", "track.add audio Old", "track.add audio New" });
        s.own = [this] (const juce::String& id)
        {
            try { return juce::File (bl::toJuce (s.song->playable_path (bl::toRust (id)))); }
            catch (const std::exception&) { return juce::File(); }
        };
        put ("Old", 44100.0);
        put ("New", rate);
    }

    ~OnDisk()
    {
        s.edit->getTransport().stop (false, true);
        s.song->close_session();
        dir.deleteRecursively();
    }

    void put (const char* track, double fileRate)
    {
        juce::TemporaryFile f (".wav");
        const auto id = s.song->nodes()[(size_t) nodeIndex (*s.song, track)].id;
        s.song->import_audio (id, bl::toRust (noise (f, fileRate).getFullPathName()), 0);
    }

    /** What's heard, once the stretched copies are all there. */
    juce::AudioBuffer<float> sound (double seconds)
    {
        for (int i = 0; i < 1200; ++i)
        {
            s.apply();
            if (s.song->copies_left() == 0)
                break;
            juce::MessageManager::getInstance()->runDispatchLoopUntil (20);
        }
        CHECK (s.song->copies_left() == 0);
        s.apply();
        return made (s, 512, 0.0, seconds);
    }
};
} // namespace
