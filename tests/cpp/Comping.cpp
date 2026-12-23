// Comps (M6 piece 6, ADR-0013): pieces of takes joined on a track, heard on
// the device, and listening to one take alone.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Stage.h"

namespace
{
constexpr int takes = 8, joinLength = 480;
/** Tracktion plays every file this many samples late. */
constexpr int fileDelay = 2;

/** What take `k` holds at a time in seconds: six partials of its own, about
    as loud all the way, like nothing in the other takes. */
double takeAt (int k, double t)
{
    double x = 0;
    for (int j = 0; j < 6; ++j)
    {
        const double f = 230.0 + 390.0 * j + 41.0 * k + 17.0 * ((j * k) % 5);
        x += std::sin (juce::MathConstants<double>::twoPi * (f * t + 0.137 * j * j + 0.31 * k * j));
    }
    return 0.05 * x;
}

/** The same sung: syllables, each take's its own, from quiet to loud. */
double sungAt (int k, double t)
{
    const double s = std::sin (juce::MathConstants<double>::pi * ((3.1 + 0.23 * k) * t + 0.19 * k));
    return (0.15 + 0.85 * s * s) * takeAt (k, t);
}

using Sound = double (*) (int, double);

/** The takes as files at one rate, written once. */
struct TakeFiles
{
    explicit TakeFiles (double fileRate, double seconds, Sound sound = takeAt)
    {
        juce::WavAudioFormat wav;
        for (int k = 0; k < takes; ++k)
        {
            auto* f = files.add (new juce::TemporaryFile (".wav"));
            std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (f->getFile()), fileRate, 1, 24, {}, 0));
            juce::AudioBuffer<float> a (1, (int) (fileRate * seconds));
            for (int i = 0; i < a.getNumSamples(); ++i)
                a.setSample (0, i, (float) sound (k, i / fileRate));
            w->writeFromAudioSampleBuffer (a, 0, a.getNumSamples());
        }
    }
    juce::OwnedArray<juce::TemporaryFile> files;
};

/** A track "Vox" with eight takes of `seconds`, the first playing. Files
    `t1` to `t8`; one that isn't there has no file. */
void giveTakes (Stage& s, const TakeFiles& from, int seconds)
{
    s.own = [&from] (const juce::String& id)
    {
        const int k = id.substring (1).getIntValue();
        return id.startsWithChar ('t') && k >= 1 && k <= from.files.size() ? from.files[k - 1]->getFile() : juce::File();
    };
    s.song = bl::project_new();
    for (const char* l : { "click off", "countin 0", "track.add audio Vox" })
        s.run (l);
    for (int k = 1; k <= takes; ++k)
    {
        s.run ("clip.add Vox t" + juce::String (k) + " 0s " + juce::String (seconds) + "s");
        s.run ("comp.keep Vox \"T" + juce::String (k) + "\"");
        s.run ("clip.delete Vox#1");
    }
    s.run ("comp.promote Vox T1");
}

/** The same in a song folder, the files brought in as the app does: one at
    another rate plays from a copy at the song's. */
struct InAFolder
{
    InAFolder (Stage& stage, const TakeFiles& from) : s (stage)
    {
        s.song = bl::project_create_at (bl::toRust (dir.getFullPathName()), "Comp");
        s.own = [this] (const juce::String& id) { return juce::File (bl::toJuce (s.song->playable_path (bl::toRust (id)))); };
        for (const char* l : { "click off", "countin 0", "track.add audio Vox" })
            s.run (l);
        for (int k = 0; k < from.files.size(); ++k)
        {
            s.song->import_audio (s.song->nodes()[(size_t) nodeIndex (*s.song, "Vox")].id, bl::toRust (from.files[k]->getFile().getFullPathName()), 0);
            s.run ("comp.keep Vox \"T" + juce::String (k + 1) + "\"");
            s.run ("clip.delete Vox#1");
        }
        s.run ("comp.promote Vox T1");
    }
    ~InAFolder()
    {
        s.song = bl::project_new();
        dir.deleteRecursively();
    }
    Stage& s;
    juce::File dir = juce::File::createTempFile ("comp");
};

struct Piece { int64_t from, to; int take; };

/** `count` pieces up to `end`, each from another take than the one before. */
std::vector<Piece> anyPieces (int count, int64_t end, uint32_t seed)
{
    std::mt19937 random (seed);
    std::vector<Piece> out;
    const auto each = end / count;
    int64_t from = 0;
    int take = 0;
    for (int i = 0; i < count; ++i)
    {
        const auto to = i + 1 == count ? end : each * (i + 1) + (int64_t) (random() % (uint32_t) (each / 2)) - each / 4;
        out.push_back ({ from, to, take });
        from = to;
        take = (take + 1 + (int) (random() % (takes - 1))) % takes;
    }
    return out;
}

/** Put them on the track, in any order. */
void comp (Stage& s, std::vector<Piece> pieces, uint32_t seed)
{
    std::mt19937 random (seed);
    std::shuffle (pieces.begin(), pieces.end(), random);
    for (const auto& p : pieces)
        s.run ("comp.promote Vox T" + juce::String (p.take + 1) + " --from " + juce::String (p.from) + " --to " + juce::String (p.to));
}

/** What the comp should sound like: each join ten milliseconds of equal
    power about its place. */
std::vector<double> ideal (const std::vector<Piece>& pieces, int length, Sound sound)
{
    std::vector<double> out ((size_t) length, 0.0);
    constexpr int half = joinLength / 2;
    for (size_t p = 0; p < pieces.size(); ++p)
    {
        const auto from = p == 0 ? pieces[p].from : pieces[p].from - half;
        const auto to = p + 1 == pieces.size() ? pieces[p].to : pieces[p].to + half;
        for (auto i = from; i < juce::jmin (to, (int64_t) length); ++i)
        {
            double g = 1.0;
            if (p > 0 && i < from + joinLength)
                g *= std::sin (juce::MathConstants<double>::halfPi * ((double) (i - from) + 0.5) / joinLength);
            if (p + 1 < pieces.size() && i >= to - joinLength)
                g *= std::sin (juce::MathConstants<double>::halfPi * ((double) (to - i) - 0.5) / joinLength);
            out[(size_t) i] += g * sound (pieces[p].take, (double) (i - fileDelay) / rate);
        }
    }
    return out;
}

double levelOf (const float* x, int64_t from, int64_t to)
{
    double sum = 0;
    for (auto i = from; i < to; ++i)
        sum += (double) x[i] * x[i];
    return std::sqrt (sum / (double) (to - from));
}
} // namespace

static void fiftyPieces (double fileRate, Sound sound)
{
    constexpr int seconds = 13;
    const TakeFiles files (fileRate, seconds, sound);
    Stage s;
    const InAFolder folder (s, files);
    const auto pieces = anyPieces (50, 12 * (int64_t) rate, 6);
    comp (s, pieces, 7);
    const auto heard = played (s, 12.0);
    CHECK (s.binder->getNumBoundClips() >= 50);
    const auto* x = heard.getReadPointer (0);
    const int length = heard.getNumSamples();
    const auto want = ideal (pieces, length, sound);

    // The biggest step any of the takes has, at the song's rate.
    double most = 0;
    for (int k = 0; k < takes; ++k)
        for (int i = 1; i < length; ++i)
            most = juce::jmax (most, std::abs (sound (k, i / rate) - sound (k, (i - 1) / rate)));

    double step = 0, perfect = 0, lowest = 100, highest = -100, offJoin = 0, offElse = 0;
    for (size_t p = 1; p < pieces.size(); ++p)
    {
        const auto from = pieces[p].from - joinLength / 2, to = from + joinLength;
        for (auto i = from - 1; i < to + 512; ++i)
        {
            const auto k = (size_t) i;
            step = juce::jmax (step, (double) std::abs (x[i + 1] - x[i]));
            perfect = juce::jmax (perfect, std::abs (want[k + 1] - want[k]));
            offJoin = juce::jmax (offJoin, std::abs (x[i] - want[k]));
        }
        for (auto i = to + 512; i < pieces[p].to - joinLength && i < length; ++i)
            offElse = juce::jmax (offElse, std::abs (x[i] - want[(size_t) i]));
        const auto around = std::sqrt (0.5 * (std::pow (levelOf (x, from - 2400, from), 2) + std::pow (levelOf (x, to, to + 2400), 2)));
        const auto db = 20.0 * std::log10 (levelOf (x, from, to) / around);
        lowest = juce::jmin (lowest, db);
        highest = juce::jmax (highest, db);
    }
    const bool steady = sound == takeAt;
    std::cout << "  " << (steady ? "steady" : "sung") << " takes at " << fileRate << ": biggest step at a join " << step << " (the takes have " << most
              << ", a perfect crossfade " << perfect << ")";
    if (steady)
        std::cout << ", level " << lowest << " to " << highest << " dB";
    std::cout << "; off from perfect: " << offJoin << " at the joins, " << offElse << " between them\n";
    CHECK (step > 0);
    // Two steady sounds at full level may add up to 1.4 times a step in a
    // crossfade with no click at all, so those are held to a perfect one:
    // that hears a far smaller click. What's sung is held to the takes.
    CHECK (steady ? step <= perfect * 1.01 : step <= most);
    CHECK (offJoin < 0.002);
    if (steady) // or the syllables would be measured
        CHECK (lowest > -3.0 && highest < 3.0);
}

static void joins()
{
    run ("a comp of 50 pieces from 8 takes has no click and keeps its level at every join", []
    {
        for (const auto sound : { takeAt, sungAt })
            for (const double fileRate : { rate, 44100.0 })
                fiftyPieces (fileRate, sound);
    });
}

static void listening()
{
    run ("listening plays one take in place of the comp, an export doesn't have it, and going back changes nothing", []
    {
        const TakeFiles files (rate, 4);
        Stage s;
        giveTakes (s, files, 4);
        s.run ("comp.promote Vox T2 --from 49152 --to 98304");
        const auto comped = played (s, 3.0);
        CHECK (! s.song->stop_listening());
        const auto onTrack = s.song->engine_song_kept (*bl::engine_song_blank());
        s.song->listen (s.song->nodes()[0].id, "T5");
        const auto alone = played (s, 3.0);
        float off = 0;
        for (int i = 4096; i < alone.getNumSamples(); ++i)
            off = juce::jmax (off, std::abs (alone.getSample (0, i) - (float) takeAt (4, (i - fileDelay) / rate)));
        std::cout << "  the take alone is " << off << " from its file\n";
        CHECK (off < 1.0e-4f);
        // What a file gets is the track's own.
        const auto kept = s.song->engine_song_kept (*bl::engine_song_blank());
        CHECK (bl::engine_plan (*onTrack, *kept).steps.empty() && ! bl::engine_plan (*onTrack, *kept).full);
        CHECK (s.song->stop_listening());
        CHECK (apart (played (s, 3.0), comped, 4096) == 0.0f);
    });

    run ("a take whose file is gone is silent where it plays, and the rest of the comp goes on", []
    {
        const TakeFiles files (rate, 4);
        Stage s;
        giveTakes (s, files, 4);
        s.run ("clip.add Vox t99 0s 4s"); // no such file
        s.run ("comp.keep Vox Lost");
        s.run ("undo");
        s.run ("undo");
        s.run ("comp.promote Vox T3 --from 48000 --to 96000");
        const auto good = s.own;
        s.own = [good] (const juce::String& id) { return id == "t3" ? juce::File() : good (id); };
        const auto heard = played (s, 3.0);
        const auto* x = heard.getReadPointer (0);
        CHECK (levelOf (x, 10000, 47000) > 0.05);
        CHECK (levelOf (x, 49000, 95000) < 1.0e-6);
        CHECK (levelOf (x, 97000, 140000) > 0.05);
    });
}

static void howFast()
{
    run ("budget: a promoted stretch is in the engine in under 8 ms, with 20 takes on each of 64 tracks", []
    {
        Stage s;
        s.run ("track.delete Tone");
        for (int t = 1; t <= 64; ++t)
        {
            const auto n = "T" + juce::String (t);
            s.run ("track.add audio " + n);
            s.run ("clip.add " + n + " tone 0s 40s");
            // Each its own level, or two side by side would be one clip.
            for (int k = 0; k < 20; ++k)
            {
                s.run ("clip.gain " + n + "#1 -" + juce::String (k));
                s.run ("comp.keep " + n);
            }
        }
        s.bind();
        s.settle();
        std::vector<double> ms;
        for (int i = 0; i < 40; ++i)
        {
            const auto line = "comp.promote T" + juce::String (1 + i % 8) + " #" + juce::String (1 + i % 20) + " --from " + juce::String (i * 24000) + " --to " + juce::String (i * 24000 + 20000);
            const auto t0 = nowMs();
            s.run (line);
            s.apply();
            ms.push_back (nowMs() - t0);
        }
        CHECK (s.binder->getNumBoundClips() > 64 + 30);
        std::sort (ms.begin(), ms.end());
        const auto v = juce::SystemStats::getEnvironmentVariable ("BL_PERF_SLACK", {});
        std::cout << "  " << ms[20] << " ms typical, " << ms[39] << " at worst\n";
        CHECK (ms[20] < 8.0 * (v.isEmpty() ? 1.0 : juce::jmax (1.0, v.getDoubleValue())));
    });
}

void compingTests()
{
    joins();
    howFast();
    listening();
}
