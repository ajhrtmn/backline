// The song's tempo map in the engine (ADR-0011): the reference song in
// tests/golden/reference_song.txt, worked out by its own script, against
// what is really heard.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Stage.h"

namespace
{
/** One line of the reference song. */
struct Row
{
    bool beat, first;
    int ticks;
    int64_t sample;
};

std::vector<Row> reference()
{
    std::vector<Row> rows;
    for (const auto& line : juce::StringArray::fromLines (goldenDir().getChildFile ("reference_song.txt").loadFileAsString()))
    {
        const auto cell = juce::StringArray::fromTokens (line, "|", {});
        if (! line.startsWithChar ('#') && cell.size() == 4)
            rows.push_back ({ line.startsWith ("beat"), cell[0].trim().endsWith (".1"), cell[1].getIntValue(), cell[2].getLargeIntValue() });
    }
    CHECK (rows.size() > 300);
    return rows;
}

/** A tick in Tracktion's beats: the meter's own, so an eighth in 7/8. */
double engineBeat (int ticks)
{
    const int seven = 4 * 3840, three = seven + 4 * 7 * 480;
    return juce::jmin (ticks, seven) / 960.0
         + juce::jlimit (0, three - seven, ticks - seven) / 480.0
         + juce::jmax (0, ticks - three) / 960.0;
}

const juce::StringArray meters { "meter.add 5 7/8", "meter.add 9 3/4" };
/** The last one is half a beat past 12.2, so named by its sample. */
juce::StringArray tempos()
{
    int64_t half = 0;
    for (const auto& r : reference())
        half = r.ticks == 38880 ? r.sample : half;
    return { "tempo.add 5.1 90", "tempo.add 7.1 140 --ramp", "tempo.add 11.1 72.5", "tempo.add " + juce::String (half) + " 200" };
}

/** The test file's level at a sample. */
float slope (int i)
{
    return 0.1f + 0.0003f * (float) i;
}

juce::StringArray changes()
{
    auto all = meters;
    all.addArray (tempos());
    return all;
}

/** From the top to just past the last beat. */
void listen (Stage& s, const std::vector<Row>& rows)
{
    int64_t last = 0;
    for (const auto& r : rows)
        last = juce::jmax (last, r.sample);
    s.heard.clear();
    s.heard.reserve ((size_t) last + 48000);
    s.start();
    s.sound ((int) (last / block) + 24);
}

/** The first sample at or after `from` that isn't silent. */
int64_t soundAfter (const std::vector<float>& x, int64_t from)
{
    auto i = (size_t) juce::jmax<int64_t> (0, from);
    while (i < x.size() && x[i] == 0.0f)
        ++i;
    return (int64_t) i;
}
} // namespace

static void referenceSong()
{
    run ("the reference song: Tracktion puts every beat and place on its written-out sample", []
    {
        Stage s;
        for (const auto& l : changes())
            s.run (l);
        s.bind();
        int off = 0;
        for (const auto& r : reference())
        {
            const auto at = s.edit->tempoSequence.toTime (te::BeatPosition::fromBeats (engineBeat (r.ticks)));
            off += (int64_t) std::floor (at.inSeconds() * rate + 0.5 + 1.0e-6) == r.sample ? 0 : 1;
        }
        CHECK (off == 0);
    });

    run ("the reference song: the click is on every beat, to the sample", []
    {
        Stage s;
        s.run ("track.delete Tone");
        s.run ("click always");
        for (const auto& l : changes())
            s.run (l);
        s.bind();
        const auto rows = reference();
        listen (s, rows);
        // What each kind of click is, from bar 2; every other one is the same,
        // sample for sample, from its beat on.
        const std::vector<float> big (s.heard.begin() + 96000, s.heard.begin() + 98000);
        const std::vector<float> little (s.heard.begin() + 120000, s.heard.begin() + 122000);
        CHECK (big != little);
        int beats = 0, wrong = 0;
        for (const auto& r : rows)
        {
            if (! r.beat || (size_t) r.sample + 2000 > s.heard.size())
                continue;
            ++beats;
            const auto& want = r.first ? big : little;
            float worst = 0;
            for (size_t i = 0; i < want.size(); ++i)
                worst = juce::jmax (worst, std::abs (want[i] - s.heard[(size_t) r.sample + i]));
            if (worst > 1.0e-6f && ++wrong <= 3)
                std::cerr << "  the beat at " << r.sample << " is off by " << worst << "\n";
        }
        CHECK (beats > 70 && wrong == 0);
    });

    run ("the reference song: clips stay on their bars and notes on their beats, to the sample", []
    {
        Stage s;
        juce::TemporaryFile spike { ".wav" };
        {
            juce::WavAudioFormat wav;
            std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (spike.getFile()), rate, 1, 24, {}, 0));
            // A straight slope: any level says which sample is heard.
            juce::AudioBuffer<float> b (1, 2400);
            for (int i = 0; i < 2400; ++i)
                b.setSample (0, i, slope (i));
            w->writeFromAudioSampleBuffer (b, 0, 2400);
        }
        const auto rows = reference();
        // Placed at 120 BPM; the tempo changes come after and move them.
        s.run ("track.delete Tone");
        for (const auto& l : meters)
            s.run (l);
        s.run ("track.add audio Bars");
        for (const auto& r : rows)
            if (r.beat && r.first && r.ticks > 0)
                s.run ("clip.add Bars spike " + juce::String (r.ticks * 25) + " 0.04s");
        const auto resolve = [&] (const juce::String&) { return spike.getFile(); };
        s.binder->rebuild (*s.song, resolve);
        for (const auto& l : tempos())
            s.run (l);
        s.binder->apply (*s.song, resolve);
        listen (s, rows); // opens the file
        s.edit->getTransport().stop (false, false);
        listen (s, rows);
        // Tracktion's resampler plays every file two samples late, whatever
        // the tempo, and gets there over the block a clip starts in. So:
        // silent up to the clip's place, then exactly two behind it.
        constexpr double resampler = 2.0;
        int clips = 0, wrong = 0;
        for (const auto& r : rows)
        {
            if (! r.beat || ! r.first || r.ticks == 0)
                continue;
            ++clips;
            const auto begins = soundAfter (s.heard, r.sample - 100) - r.sample;
            constexpr int into = 600;
            const auto late = into - (s.heard[(size_t) (r.sample + into)] - slope (0)) / (slope (1) - slope (0));
            if ((begins < 0 || begins > 2 || std::abs (late - resampler) > 0.05) && ++wrong <= 3)
                std::cerr << "  the clip at " << r.sample << " begins " << begins << " and plays " << late << " samples late\n";
        }
        CHECK (clips == 19 && wrong == 0);

        s.edit->getTransport().stop (false, false);
        s.run ("track.delete Bars");
        for (const char* l : { "undo", "undo", "undo", "undo", "undo", "track.delete Bars", "track.add instrument Keys", "instrument.param Keys attack 0.5",
                               "instrument.param Keys release 5", "clip.new Keys 0 40s" })
            s.run (l);
        std::vector<int64_t> notes;
        for (const auto& r : rows)
            if (r.beat && r.ticks > 0 && r.ticks % 960 == 0)
            {
                s.run ("note.add Keys#1 A4 " + juce::String (r.ticks / 960) + " 1/16");
                notes.push_back (r.sample);
            }
        for (const auto& l : tempos())
            s.run (l);
        s.apply();
        listen (s, rows);
        // The synth's own first sample is a fixed step after its note.
        const auto lead = soundAfter (s.heard, notes[0] - 100) - notes[0];
        CHECK (lead >= 0 && lead <= 2);
        wrong = 0;
        for (const auto n : notes)
        {
            const auto at = soundAfter (s.heard, n - 100) - lead;
            if (at != n && ++wrong <= 3)
                std::cerr << "  the note at " << n << " is heard at " << at << "\n";
        }
        CHECK (notes.size() > 50 && wrong == 0);
    });
}

void tempoMapTests()
{
    referenceSong();
}
