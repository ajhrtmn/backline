// Clips that follow the song's tempo, in the engine (M6 piece 4): real
// recordings in a project on disk, stretched by the real stretcher, and what
// comes out of the device.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Rendering.h"
#include "Stage.h"

#include "SeamPlugin.h"

namespace
{
/** A WAV of whatever `at` gives for each sample. */
template <typename At>
void writeSound (const juce::File& f, double seconds, At at)
{
    juce::WavAudioFormat wav;
    std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (f), rate, 1, 24, {}, 0));
    juce::AudioBuffer<float> b (1, (int) (seconds * rate));
    for (int i = 0; i < b.getNumSamples(); ++i)
        b.setSample (0, i, at (i));
    w->writeFromAudioSampleBuffer (b, 0, b.getNumSamples());
}

/** A click on every second. */
float click (int i)
{
    const float t = (float) (i % (int) rate) / (float) rate;
    return t > 0.03f ? 0.0f : 0.8f * std::exp (-t * 200.0f) * std::cos (t * 1000.0f * juce::MathConstants<float>::twoPi);
}

float hum (int i)
{
    return 0.5f * std::sin ((float) std::fmod (i * 330.0 / rate, 1.0) * juce::MathConstants<float>::twoPi);
}

/** A song on disk in the engine, followed as the app does. */
struct Followed
{
    juce::File dir = juce::File::createTempFile ("following");
    Stage s;
    uint64_t seen = 0;
    bool waiting = false;
    int applied = 0, longestWait = 0;

    Followed()
    {
        CHECK (dir.createDirectory().wasOk());
        s.song = bl::project_create_at (bl::toRust (dir.getChildFile ("Song.backline").getFullPathName()), "Song");
        for (const char* l : { "click off", "countin 0" })
            s.run (l);
    }

    ~Followed()
    {
        s.edit->getTransport().stop (false, true);
        s.song->close_session();
        dir.deleteRecursively();
    }

    bl::EditBinder::AssetResolver files()
    {
        return [this] (const juce::String& id)
        {
            try { return juce::File (bl::toJuce (s.song->playable_path (bl::toRust (id)))); }
            catch (const std::exception&) { return juce::File(); }
        };
    }

    template <typename At>
    juce::String put (const juce::String& name, double seconds, At at)
    {
        const auto f = dir.getChildFile (name + ".wav");
        writeSound (f, seconds, at);
        s.run ("track.add audio " + name);
        const auto node = s.song->nodes()[(size_t) nodeIndex (*s.song, name.toRawUTF8())].id;
        s.song->import_audio (node, bl::toRust (f.getFullPathName()), 0);
        return bl::toJuce (node);
    }

    bool apply (bool mayWait = false)
    {
        ++applied;
        return waiting = s.binder->apply (*s.song, files(), {}, mayWait);
    }

    /** The good copies, all of them, in the engine. */
    void finish()
    {
        for (int i = 0; i < 1200; ++i)
        {
            apply();
            s.song->copies_playhead (0, false);
            if (s.song->copies_left() == 0)
            {
                apply();
                return s.settle();
            }
            juce::MessageManager::getInstance()->runDispatchLoopUntil (50);
        }
        CHECK (false); // never done
    }

    /** From the top, with the files open. */
    void listen (double seconds)
    {
        for (int turn = 0; turn < 2; ++turn)
        {
            s.edit->getTransport().stop (false, false);
            s.heard.clear();
            s.start();
            s.sound ((int) (seconds * rate) / block);
        }
    }

    /** Finer than the transport's own, which moves with the message loop. */
    te::TimePosition position()
    {
        auto* ctx = s.edit->getCurrentPlaybackContext();
        return ctx != nullptr ? ctx->getPosition() : te::TimePosition();
    }

    /** As the device would ask for it, a block at a time on time, with what
        the app does sixty times a second (followCopies) in between. */
    void playOn (double seconds)
    {
        const auto blocks = (int) (seconds * rate) / block;
        const auto began = nowMs();
        for (int i = 0; i < blocks; ++i)
        {
            s.sound();
            if (i % 3 == 0)
            {
                s.song->copies_playhead ((int64_t) (position().inSeconds() * rate), true);
                const auto version = s.song->copies_version();
                const auto over = s.binder->getSong().hands_over();
                if (std::exchange (seen, version) != version || (over >= 0 && position().inSeconds() * rate > (double) over + rate / 2.0))
                    apply (waiting);
                s.settle();
            }
            const auto early = began + (i + 1) * block * 1000.0 / rate - nowMs();
            if (early > 1.0)
                std::this_thread::sleep_for (std::chrono::microseconds ((int) (early * 1000.0)));
        }
    }
};

/** Where the click near `at` begins: over a third of its loudest. */
int64_t onsetNear (const std::vector<float>& x, double at)
{
    const auto from = (size_t) juce::jmax (0.0, at - 2400.0), to = juce::jmin (x.size(), (size_t) (at + 2400.0));
    size_t best = from;
    for (auto i = from; i < to; ++i)
        if (std::abs (x[i]) > std::abs (x[best]))
            best = i;
    const auto loud = std::abs (x[best]);
    best = from;
    while (std::abs (x[best]) <= loud / 3.0f && best + 1 < to)
        ++best;
    return (int64_t) best;
}

/** The longest run of 5 ms windows quieter than `level`, in ms. */
double longestQuiet (const std::vector<float>& x, size_t from, float level)
{
    int run = 0, most = 0;
    for (size_t i = from; i + 240 <= x.size(); i += 240)
    {
        float top = 0;
        for (size_t k = 0; k < 240; ++k)
            top = juce::jmax (top, std::abs (x[i + k]));
        run = top < level ? run + 1 : 0;
        most = juce::jmax (most, run);
    }
    return most * 5.0;
}
} // namespace

static void theGrid()
{
    run ("a click recorded at 60 BPM is heard on the grid at 130, and all along a ramp", []
    {
        for (const bool ramp : { false, true })
        {
            Followed f;
            f.s.run ("song.tempo 60");
            f.put ("Click", 24.0, click);
            if (ramp)
            {
                f.s.run ("tempo.add 2.1 60 --ramp");
                f.s.run ("tempo.add 5.1 130");
            }
            else
                f.s.run ("song.tempo 130");
            f.finish();
            f.listen (ramp ? 19.0 : 10.9);
            double worst = 0;
            int beats = 0;
            for (int k = 0; k < 24; ++k)
            {
                const auto at = f.s.edit->tempoSequence.toTime (te::BeatPosition::fromBeats ((double) k)).inSeconds() * rate;
                if (at + 2400 > (double) f.s.heard.size())
                    break;
                const auto p = onsetNear (f.s.heard, at);
                CHECK (std::abs (f.s.heard[(size_t) p]) > 0.15f);
                worst = juce::jmax (worst, std::abs ((double) p - at));
                ++beats;
            }
            std::cout << "  " << (ramp ? "ramp" : "130 BPM") << ": " << beats << " beats, the worst " << worst / 48.0 << " ms off\n";
            CHECK (beats >= 20 && worst < 48.0);
        }
    });
}

/** The hum's own largest step is 0.0216. SeamPlugin leaves a step of up to
    0.004 and twice that alone, and one it lets go of comes to 0.028: so
    0.0472 at most, as 40,000 made-up jumps through its formula do. */
static constexpr float stepless = 0.048f;

static void whilePlaying()
{
    run ("a new tempo while playing: the music never stops, and ends on the good copy", []
    {
        Followed f;
        const auto node = f.put ("Hum", 40.0, hum);
        f.finish();
        f.listen (0.5);
        const auto* track = f.s.binder->trackForNodeId (node);
        CHECK (track != nullptr);
        f.playOn (1.0);
        double beatWas = 0;
        const auto beat = [&] { return f.s.edit->tempoSequence.toBeats (f.position()).inBeats(); };
        for (const char* l : { "song.tempo 100", "song.tempo 133", "tempo.add 1.3 90 --ramp" })
        {
            const auto from = f.s.heard.size();
            beatWas = beat();
            f.s.run (l);
            const auto asked = nowMs();
            f.apply (true);
            double waited = 0;
            while (f.waiting && nowMs() - asked < 3000.0)
                f.playOn (0.02);
            waited = nowMs() - asked;
            CHECK (! f.waiting);
            f.playOn (1.5);
            const auto quiet = longestQuiet (f.s.heard, from, 0.2f);
            float step = 0;
            for (size_t i = from + 1; i < f.s.heard.size(); ++i)
                step = juce::jmax (step, std::abs (f.s.heard[i] - f.s.heard[i - 1]));
            std::cout << "  " << l << ": in after " << (int) waited << " ms, quiet for " << quiet << " ms, largest step " << step
                      << ", from beat " << beatWas << " to " << beat() << "\n";
            CHECK (quiet <= 10.0);
            CHECK (step < stepless);
        }
        CHECK (f.s.binder->trackForNodeId (node) == track);
        const auto from = f.s.heard.size();
        const auto row = (size_t) nodeIndex (*f.s.song, "Hum");
        for (int i = 0; i < 400 && (f.s.song->copies_left() > 0 || f.s.binder->getSong().rough (row) || f.s.binder->getSong().hands_over() >= 0); ++i)
            f.playOn (0.05);
        f.playOn (0.3);
        float step = 0;
        for (auto i = from + 1; i < f.s.heard.size(); ++i)
            step = juce::jmax (step, std::abs (f.s.heard[i] - f.s.heard[i - 1]));
        CHECK (step < stepless); // the good copy fades in, and takes over
        std::cout << "  up to the good copy: largest step " << step << "\n";
        for (auto i = from + 1; step >= stepless && i < f.s.heard.size(); ++i)
            if (std::abs (f.s.heard[i] - f.s.heard[i - 1]) >= stepless)
            {
                std::cout << "  " << i - from << " samples on, " << i % 256 << " into a block:";
                for (auto k = i - 5; k < juce::jmin (i + 6, f.s.heard.size()); ++k)
                    std::cout << " " << f.s.heard[k];
                std::cout << "\n";
            }
        CHECK (f.s.song->copies_left() == 0);
        const auto have = everything (f.s);
        CHECK (! have.contains ("Quick"));
        Stage fresh;
        fresh.binder->rebuild (*f.s.song, f.files());
        const auto want = everything (fresh);
        CHECK (have == want);
        if (have != want)
            std::cerr << have << "\n---\n" << want << "\n";
    });
}

static void rendered()
{
    run ("a freeze never uses a quick copy: it waits until the good one is there", []
    {
        Followed f;
        f.put ("Hum", 30.0, hum);
        f.finish();
        f.s.run ("song.tempo 100");
        f.apply();
        const auto was = f.s.song->copies_left();
        // The song plays quick copies meanwhile, and asks for its own again.
        bl::SongPrint p (f.s.engine, f.s.song->start_printing (jobFor (*f.s.song, "Hum", true)), { f.files(), bl::stateLoaderFor (*f.s.song) });
        bool early = false;
        CHECK (waitFor ([&]
        {
            const bool done = p.follow (*f.s.song);
            early |= p.getProgress() > 0.0f && f.s.binder->getSong().rough (0) && f.s.song->copies_left() > 0;
            return done;
        }));
        CHECK (was > 0 && ! early);
        const auto r = p.finish (*f.s.song, 1);
        std::cout << "  " << r.said << "\n";
        CHECK (! r.failed);
        CHECK (f.s.song->clips()[0].length > 35 * (int64_t) rate);
        const auto frozen = mixOf (f.s.engine, *f.s.song, f.files());
        CHECK (std::abs (frozen.getMagnitude (0, 5 * (int) rate, 30 * (int) rate) - 0.5f) < 0.05f);
    });

    run ("a deleted cache is made again, and the song says nothing wrong", []
    {
        Followed f;
        f.put ("Hum", 6.0, hum);
        f.s.run ("song.tempo 100");
        f.finish();
        const auto cache = f.dir.getChildFile ("Song.backline/Project/Cache/Stretched");
        CHECK (cache.getNumberOfChildFiles (juce::File::findFiles) == 1);
        CHECK (cache.deleteRecursively());
        f.s.run ("song.tempo 90");
        f.finish();
        CHECK (cache.getNumberOfChildFiles (juce::File::findFiles) >= 1);
        CHECK (f.s.song->copies_problems().empty());
        f.listen (1.0);
        CHECK (f.s.soundsYet());
    });
}

static void smoothed()
{
    run ("a jump in the sound is smoothed, a drum right after it keeps its attack, and the rest isn't touched", []
    {
        for (const int size : { 1, 16, 64, 256, 1024 })
        {
            Stage s;
            te::Plugin::Ptr plugin = s.edit->getPluginCache().createNewPlugin (bl::SeamPlugin::xmlTypeName, {});
            auto* seam = dynamic_cast<bl::SeamPlugin*> (plugin.get());
            CHECK (seam != nullptr);
            seam->initialise ({ te::TimePosition(), rate, size });
            // `first` from the song's start, then `then` from a minute in.
            const auto play = [&] (auto first, auto then, bool jumps, bool swaps, bool midway = false)
            {
                std::vector<float> out;
                juce::AudioBuffer<float> b (2, size);
                const int half = 4096;
                for (int at = 0; at < 2 * half; at += size)
                {
                    const bool after = at >= half;
                    for (int i = 0; i < size; ++i)
                        for (int c = 0; c < 2; ++c)
                            b.setSample (c, i, after ? then (at - half + i) : first (at + i));
                    if (swaps && at == half)
                        seam->expectJump (midway);
                    const double from = (after && jumps ? 60.0 : 0.0) + at / rate;
                    seam->applyToBuffer ({ &b, juce::AudioChannelSet::stereo(), 0, size, nullptr, 0.0,
                                           { te::TimePosition::fromSeconds (from), te::TimeDuration::fromSeconds (size / rate) },
                                           true, false, false, false });
                    for (int i = 0; i < size; ++i)
                        out.push_back (b.getSample (1, i));
                }
                juce::AudioBuffer<float> none (2, size);
                seam->applyToBuffer ({ &none, juce::AudioChannelSet::stereo(), 0, size, nullptr, 0.0, {}, false, false, false, false });
                return out;
            };
            const auto largest = [] (const std::vector<float>& x)
            {
                float most = 0;
                for (size_t i = 1; i < x.size(); ++i)
                    most = juce::jmax (most, std::abs (x[i] - x[i - 1]));
                return most;
            };
            const auto upsideDown = [] (int i) { return -0.4f + hum (i); };
            const auto silence = [] (int) { return 0.0f; };
            const auto drum = [] (int i) { return i < 2 ? 0.0f : 0.8f * std::exp (-(float) i / 2000.0f) * std::sin ((float) i * 0.2f); };
            const auto loud = [] (int i) { return i % 40 < 20 ? 0.9f : -0.9f; };
            for (const bool jumps : { true, false })
                CHECK (largest (play (hum, upsideDown, jumps, ! jumps)) < 0.03f);
            // A clip that comes in late, past its start, out of silence.
            const auto middle = [] (int i) { return i < 2 ? 0.0f : hum (i + 40); };
            CHECK (largest (play (silence, middle, false, true, false)) > 0.4f);
            CHECK (largest (play (silence, middle, false, true, true)) < 0.03f);
            const auto x = play (silence, drum, true, true);
            float worst = 0;
            for (int i = 0; i < 4000; ++i)
                worst = juce::jmax (worst, std::abs (x[(size_t) (4096 + i)] - drum (i)));
            CHECK (juce::exactlyEqual (worst, 0.0f));
            // The same sound going on, and jumps nobody announced: as they are.
            const auto y = play (loud, loud, false, false);
            for (int i = 0; i < 4096; ++i)
                worst = i == 0 ? 0.0f : juce::jmax (worst, std::abs (y[(size_t) i] - loud (i)));
            CHECK (juce::exactlyEqual (worst, 0.0f));
        }
    });
}

void followingTests()
{
    smoothed();
    theGrid();
    whilePlaying();
    rendered();
}
