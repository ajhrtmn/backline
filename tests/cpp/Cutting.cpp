// Cuts and joins as they're heard: a clip in pieces plays as it did whole,
// and joined pieces as they did apart.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Installed.h"

namespace
{
/** -120 dB. */
constexpr float nothing = 1.0e-6f;

/** Ten seconds of noise, both sides: what would show a sample out of place. */
juce::File noise (const juce::TemporaryFile& to, double fileRate = rate)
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

float dbApart (const juce::AudioBuffer<float>& a, const juce::AudioBuffer<float>& b, int from = 0)
{
    CHECK (a.getNumSamples() > 0 && b.getNumSamples() > 0);
    return juce::Decibels::gainToDecibels (apart (a, b, from), -200.0f);
}

int clipsOn (Stage& s, const char* track)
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

void cuttingTests()
{
    run ("cuts in converted and stretched files, loops, fades and crossfades aren't heard either", []
    {
        for (const auto& how : std::vector<std::vector<const char*>> {
                 { "track.delete New" },
                 { "track.delete New", "clip.stretch Old#1 end 11.3s", "clip.trim Old#1 end 10s" },
                 { "track.delete New", "clip.trim Old#1 end 3s", "clip.loop Old#1 --to 10s", "clip.fade Old#1 in 1s" },
                 { "track.delete Old", "clip.split New#1 5s", "clip.crossfade New#1 end 2s" } })
        {
            OnDisk d;
            for (const char* l : how)
                d.s.run (l);
            const auto whole = d.sound (10.0);
            CHECK (peakOf (whole) > 0.2f);
            std::mt19937 random (4);
            for (int n = 0; n < 60; ++n)
                d.s.run ("clip.cut " + juce::String (1000 + (int) (random() % (9 * 48000 + 24000))));
            const auto cut = d.sound (10.0);
            std::cout << "  " << how.back() << ": " << dbApart (whole, cut) << " dB\n";
            CHECK (apart (whole, cut) < nothing);
        }
    });

    run ("exit test: a joined clip plays as the ones it was made from", []
    {
        for (const auto& how : std::vector<std::vector<const char*>> {
                 { "clip.trim New#1 end 4s", "clip.duplicate New#1", "clip.move New#2 4.5s", "clip.gain New#2 -5" },
                 { "clip.split New#1 3s", "clip.split New#2 6s", "clip.mute New#2 on" },
                 { "clip.split New#1 5s", "clip.crossfade New#1 end 1s", "clip.fade New#1 in 1s", "clip.fade New#2 out 1.5s" },
                 { "clip.trim New#1 end 5s", "clip.move Old#1 5s --to New", "clip.fade New#1 out 1s", "clip.line New#2 0=-6 1s=3 3s=-20" },
                 { "clip.trim New#1 end 1.3s", "clip.loop New#1 --to 4s", "clip.move Old#1 4s --to New", "clip.stretch New#2 end 12s" } })
        {
            OnDisk d;
            for (const char* l : how)
                d.s.run (l);
            const auto apartly = d.sound (13.0);
            CHECK (peakOf (apartly) > 0.2f);
            CHECK (clipsOn (d.s, "New") == 2);
            d.s.run (how[1] == std::string ("clip.split New#2 6s") ? "clip.join New#1,New#2,New#3" : "clip.join New#1");
            CHECK (clipsOn (d.s, "New") == 1);
            const auto joined = d.sound (13.0);
            std::cout << "  " << how.back() << ": " << dbApart (apartly, joined) << " dB\n";
            CHECK (apart (apartly, joined) < nothing);
        }
    });

    run ("exit test: a clip cut at 1,000 random places plays as it did whole", []
    {
        juce::TemporaryFile f (".wav");
        const auto file = noise (f);
        for (const auto& how : std::vector<std::vector<const char*>> {
                 {},
                 { "clip.fade Tone#1 in 2s --shape convex", "clip.fade Tone#1 out 3s --shape s-curve" },
                 { "clip.line Tone#1 0=-6 2s=3 5s=-20 9s=0", "clip.gain Tone#1 -2" },
                 { "clip.trim Tone#1 end 1.3s", "clip.loop Tone#1 7" } })
        {
            Stage s;
            s.own = [&] (const juce::String&) { return file; };
            lines (s, { "clip.trim Tone#1 end 10s" });
            for (const char* l : how)
                s.run (l);
            s.bind();
            const auto whole = made (s, 512, 0.0, 10.0);
            std::mt19937 random (9);
            std::set<int> places;
            while (places.size() < (size_t) fromEnvironment ("BL_CUTS", 1000))
                places.insert (1 + (int) (random() % (9 * 48000)));
            int n = 0;
            for (const int at : places)
                s.run ("clip.split Tone#" + juce::String (++n) + " " + juce::String (at));
            s.apply();
            const auto cut = made (s, 512, 0.0, 10.0);
            CHECK (peakOf (whole) > 0.2f);
            int wrong = 0, first = -1;
            for (int i = 0; i < whole.getNumSamples(); ++i)
                if (std::abs (whole.getSample (0, i) - cut.getSample (0, i)) >= nothing)
                {
                    ++wrong;
                    first = first < 0 ? i : first;
                }
            std::cout << "  " << (how.empty() ? "as it is" : how.back()) << ": " << dbApart (whole, cut) << " dB, " << wrong << " samples, first at " << first << "\n";
            CHECK (apart (whole, cut) < nothing);
        }
    });

    if (fromEnvironment ("BL_BUDGET", 0) == 0)
        return;
    run ("budget: a cut through 1,000 tracks is in the engine in time", []
    {
        juce::TemporaryFile f (".wav");
        const auto file = noise (f);
        const int tracks = (int) fromEnvironment ("BL_TRACKS", 1000);
        Stage s;
        s.own = [&] (const juce::String&) { return file; };
        std::vector<juce::String> many;
        for (int t = 0; t < tracks; ++t)
        {
            s.run ("track.add audio T" + juce::String (t));
            s.run ("clip.add T" + juce::String (t) + " tone 0s 10s");
        }
        s.bind();
        std::vector<double> took, command;
        for (int k = 0; k < 5; ++k)
        {
            const auto from = juce::Time::getMillisecondCounterHiRes();
            s.run ("clip.cut 3s");
            const auto between = juce::Time::getMillisecondCounterHiRes();
            s.apply();
            command.push_back (between - from);
            took.push_back (juce::Time::getMillisecondCounterHiRes() - from);
            s.run ("undo");
            s.apply();
        }
        std::sort (took.begin(), took.end());
        std::sort (command.begin(), command.end());
        std::cout << "  " << tracks << " tracks: " << took[2] << " ms, of which the command " << command[2] << "\n";
        CHECK (took[2] < 100.0 * fromEnvironment ("BL_PERF_SLACK", 1.0));
    });
}
