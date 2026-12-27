// Sections as they're heard (M6 piece 10): one that's moved sounds as it did
// where it was, away from its edges, and moved back the song is the same.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "SongFolder.h"

namespace
{
/** Where a bar starts, in samples. */
int barAt (Song& s, int bar)
{
    return juce::roundToInt (s.song->bar_starts (60.0)[(size_t) bar - 1] * rate);
}

/** Three sections: A in bars 1 and 2 (90 BPM), B in 3 and 4 (120), C in 5
    and 6 (a ramp from 120, then 150). Clips that keep their own time, a loop,
    fades, a gain line, notes and lanes go across all of them; the clips that
    follow the tempo are each in one. Nothing here has a memory: what's heard
    depends only on where in the song it is. (A lane's jump is played from the
    next 32nd sample on, so one that's just on a 32nd may start a step later
    after a move, over a hair of a sample. None here is.) */
void three (Song& s)
{
    s.run ("click off");
    s.run ("song.tempo 90");
    s.track ("Kick", 12.0, 0.3);
    s.track ("Snare", 4.0, 1.013, 44100.0); // at another rate
    s.track ("Hid", 8.0, 2.0);
    for (const char* l : { "clip.follow Kick#1 off", "clip.follow Snare#1 off", "clip.follow Hid#1 off",
                           "tempo.add 3.1 120", "tempo.add 5.1 120 --ramp", "tempo.add 6.1 150" })
        s.run (l);
    s.track ("Vox", 3.0, 5.6);
    s.track ("Gtr", 2.0, 9.6);
    for (const char* l : { "clip.stretch Vox#1 1.1x", "clip.stretch Gtr#1 1.1x",
                           "track.add instrument Keys", "instrument.set Keys synth", "clip.new Keys 1s 11s",
                           "note.add Keys#1 60 1 1", "note.add Keys#1 67 8 3", "note.add Keys#1 64 13 1", "note.add Keys#1 72 17 2",
                           "clip.fade Kick#1 out 2s --shape s-curve", "clip.fade Hid#1 in 5s", "clip.line Kick#1 0=0 4s=-12 7s=0",
                           "clip.trim Snare#1 end 2.5s", "clip.loop Snare#1 6",
                           "track.hide Hid", "insert.add Kick utility", "fader.set Vox -4",
                           "auto.draw Vox fader 1s=-20,9s=0:s-curve,12s=-9", "auto.draw Kick pan 2s=L60,10s=R60:hold,11s=C",
                           "auto.draw Hid fader 0.31s=-30:stairs,11.137s=0",
                           "section.add A 1 3", "section.add B 3 5", "section.add C 5 7" })
        s.run (l);
}

/** How far `now` from `at` on is from `was` from `from` on, for `length`
    samples, a tenth of a second in from both ends. */
float inside (const juce::AudioBuffer<float>& was, int from, const juce::AudioBuffer<float>& now, int at, int length)
{
    const int edge = (int) (0.1 * rate);
    CHECK (from + length <= was.getNumSamples() && at + length <= now.getNumSamples() && length > 4 * edge);
    float most = 0;
    for (int c = 0; c < 2; ++c)
        for (int i = edge; i < juce::jmin (length - edge, was.getNumSamples() - from, now.getNumSamples() - at); ++i)
            most = juce::jmax (most, std::abs (was.getSample (c, from + i) - now.getSample (c, at + i)));
    return most;
}

/** The loudness of each fiftieth of a second, both sides together. */
std::vector<float> levels (const juce::AudioBuffer<float>& b, int from, int length)
{
    std::vector<float> all;
    const int each = (int) rate / 50;
    for (int at = 0; at + each <= length; at += each)
        all.push_back (juce::Decibels::gainToDecibels (b.getRMSLevel (0, from + at, each) + b.getRMSLevel (1, from + at, each), -60.0f));
    return all;
}

/** A track of clicks, one each quarter of a second: what shows time. */
void clicks (Song& s, const juce::String& name, double seconds, double at)
{
    const auto f = s.dir.getChildFile (name + ".wav");
    juce::WavAudioFormat wav;
    {
        std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (f), rate, 2, 24, {}, 0));
        juce::AudioBuffer<float> b (2, (int) (seconds * rate));
        for (int c = 0; c < 2; ++c)
            for (int i = 0; i < b.getNumSamples(); ++i)
            {
                const auto in = i % ((int) rate / 4);
                b.setSample (c, i, 0.5f * std::exp (-(float) in / 300.0f) * (float) std::sin (in * 0.3));
            }
        w->writeFromAudioSampleBuffer (b, 0, b.getNumSamples());
    }
    s.run ("track.add audio " + name);
    s.song->import_audio (bl::toRust (s.id (name)), bl::toRust (f.getFullPathName()), (int64_t) (at * rate));
}
/** All of a track made one steady tone, over the whole song: a step in it is
    a click and nothing else. */
void tone (Song& s, const juce::String& name, double hz, double seconds)
{
    const auto f = s.dir.getChildFile (name + juce::String (hz) + ".wav");
    juce::WavAudioFormat wav;
    {
        std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (f), rate, 2, 24, {}, 0));
        juce::AudioBuffer<float> b (2, (int) (seconds * rate));
        for (int c = 0; c < 2; ++c)
            for (int i = 0; i < b.getNumSamples(); ++i)
                b.setSample (c, i, 0.2f * (float) std::sin (i * hz * juce::MathConstants<double>::twoPi / rate));
        w->writeFromAudioSampleBuffer (b, 0, b.getNumSamples());
    }
    if (nodeIndex (*s.song, name.toRawUTF8()) < 0)
        s.run ("track.add audio " + name);
    else
        s.run ("clip.delete " + name + "#1");
    s.song->import_audio (bl::toRust (s.id (name)), bl::toRust (f.getFullPathName()), 0);
}

/** The largest step from one sample to the next. */
float steepest (const juce::AudioBuffer<float>& b, int from, int to)
{
    float most = 0;
    for (int c = 0; c < 2; ++c)
        for (int i = from + 1; i < juce::jmin (to, b.getNumSamples()); ++i)
            most = juce::jmax (most, std::abs (b.getSample (c, i) - b.getSample (c, i - 1)));
    return most;
}
} // namespace

void sectionTests()
{
    run ("exit test: a song from sections of three Alternates sounds as each of them there, with no click between", []
    {
        Song s;
        s.run ("click off");
        tone (s, "Lead", 110.0, 12.0);
        s.track ("Same", 12.0);
        for (const char* l : { "section.add Verse 1 3", "section.add Chorus 3 5", "section.add Outro 5 7" })
            s.run (l);
        std::vector<juce::AudioBuffer<float>> were { s.mix() };
        for (const auto& [name, hz] : { std::pair { "Bee", 173.0 }, std::pair { "Cee", 251.0 } })
        {
            s.run (juce::String ("alt.new ") + name);
            tone (s, "Lead", hz, 12.0);
            were.push_back (s.mix());
            s.run ("alt Main");
        }
        const char* names[] = { "Main", "Bee", "Cee" };
        const int bars[] = { barAt (s, 1), barAt (s, 3), barAt (s, 5), barAt (s, 7) };
        s.run ("song.comp");
        // Clicks are looked for in the tones alone: noise would hide one.
        const auto alone = [&]
        {
            s.run ("mute Same on");
            const auto b = s.mix();
            s.run ("mute Same off");
            return steepest (b, 100, bars[3] - 1000);
        };
        float worst = 0, step = 0;
        const auto own = 0.2f * (float) (251.0 * juce::MathConstants<double>::twoPi / rate);
        // The last is all of Main again.
        for (const auto& pick : { std::array { 1, 2, 0 }, std::array { 2, 2, 1 }, std::array { 0, 1, 1 }, std::array { 1, 0, 2 }, std::array { 0, 0, 0 } })
        {
            const auto is = [&] (int k) { return juce::String (names[pick[(size_t) k]]); };
            s.run ("section.choose Verse=" + is (0) + " Chorus=" + is (1) + " Outro=" + is (2));
            const auto now = s.mix();
            for (int k = 0; k < 3; ++k)
                worst = juce::jmax (worst, inside (were[(size_t) pick[(size_t) k]], bars[k], now, bars[k], bars[k + 1] - bars[k]));
            step = juce::jmax (step, alone());
            if (pick == std::array { 0, 0, 0 })
                CHECK (farthest (were[0], now) < nothing);
        }
        std::cout << "  inside its sections " << db (worst) << " apart, the largest step " << step << " (the highest tone's own " << own << ")\n";
        CHECK (worst < nothing);
        CHECK (step < own * 1.6f && step > own * 0.9f);
    });

    run ("a moved section sounds as it did, away from its edges, and moved back the song is as it was", []
    {
        Song s;
        three (s);
        const int a = barAt (s, 1), b = barAt (s, 3), c = barAt (s, 5), end = barAt (s, 7);
        const auto was = s.mix();
        CHECK (peakOf (was) > 0.1f);

        s.run ("section.move B 1");
        const auto moved = s.mix();
        const auto front = inside (was, b, moved, 0, c - b), next = inside (was, a, moved, c - b, b - a), after = inside (was, c, moved, c, end - c);
        std::cout << "  the moved one " << db (front) << " apart, the one that made room " << db (next) << ", the one after " << db (after) << "\n";
        CHECK (juce::jmax (front, next, after) < nothing);
        CHECK (farthest (was, moved) > 0.01f); // it did move
        s.run ("section.move B --after A");
        CHECK (farthest (was, s.mix()) == 0.0f);

        // One with a ramp in it. It isn't a whole number of samples long, so
        // what comes after it starts between two, and its lanes are read at
        // other 32nd samples: near, not the same.
        s.run ("section.move C 1");
        const auto ramp = s.mix();
        const auto first = inside (was, c, ramp, 0, end - c);
        const auto rest = juce::jmax (inside (was, a, ramp, end - c, b - a), inside (was, b, ramp, end - c + b, c - b));
        std::cout << "  the one with the ramp " << db (first) << " apart, what comes after it " << db (rest) << "\n";
        CHECK (first < nothing);
        CHECK (rest < 5.0e-3f);
        s.run ("undo");
        CHECK (farthest (was, s.mix()) == 0.0f);

        s.run ("section.duplicate B");
        const auto twice = s.mix();
        const auto again = juce::jmax (inside (was, b, twice, b, c - b), inside (was, b, twice, c, c - b), inside (was, c, twice, c + c - b, end - c));
        std::cout << "  twice: " << db (again) << " apart\n";
        CHECK (again < nothing);
        s.run ("undo");

        s.run ("section.delete B");
        const auto without = s.mix();
        const auto kept = juce::jmax (inside (was, a, without, a, b - a), inside (was, c, without, b, end - c));
        std::cout << "  without it: " << db (kept) << " apart\n";
        CHECK (kept < nothing);
        s.run ("undo");
        CHECK (farthest (was, s.mix()) == 0.0f);
    });

    run ("a clip that follows the tempo across a section's edge keeps its beats when the section moves", []
    {
        // Its sound is stretched anew for where it is, so it isn't the same
        // to the sample; every click is where it was, and as loud.
        Song s;
        s.run ("click off");
        s.run ("song.tempo 90");
        clicks (s, "Clicks", 12.0, 0.0);
        for (const char* l : { "tempo.add 3.1 120", "tempo.add 5.1 100", "section.add A 1 3", "section.add B 3 5" })
            s.run (l);
        const int b = barAt (s, 3), c = barAt (s, 5);
        const auto was = levels (s.mix(), b, c - b);
        s.run ("section.move B 1");
        const auto now = levels (s.mix(), 0, c - b);
        CHECK (was.size() == now.size() && was.size() > 100);
        int loud = 0, off = 0;
        for (size_t i = 5; i + 5 < was.size(); ++i)
            if (was[i] > -20.0f || now[i] > -20.0f)
            {
                ++loud;
                // One on the line between two is a little in either.
                const auto near = juce::jmax (now[i - 1], now[i], now[i + 1]), here = juce::jmax (was[i - 1], was[i], was[i + 1]);
                off += std::abs (near - here) > 1.5f ? 1 : 0;
            }
        std::cout << "  " << loud << " loud moments, " << off << " of them off\n";
        CHECK (loud > 10 && off == 0);
        s.run ("section.move B --after A");
        CHECK (levels (s.mix(), b, c - b) == was);
    });

    run ("a frozen track plays live when a section moves, and its freeze again when it's back", []
    {
        Song s;
        three (s);
        // A track that plays its freeze plays that sound instead of its own.
        const auto plays = [&]
        {
            const auto song = s.song->engine_song (*bl::engine_song_blank());
            const auto clips = song->clips ((size_t) nodeIndex (*s.song, "Kick"));
            return clips.empty() ? juce::String() : bl::toJuce (clips[0].asset);
        };
        const auto own = plays();
        const auto live = [&] { return plays() == own; };
        CHECK (own.isNotEmpty());
        CHECK (! s.freeze ("Kick").failed);
        const auto was = s.mix();
        CHECK (! live());
        const int b = barAt (s, 3), c = barAt (s, 5);
        s.run ("section.move B 1");
        CHECK (live());
        CHECK (inside (was, b, s.mix(), 0, c - b) < nothing);
        s.run ("section.move B --after A");
        CHECK (! live());
        CHECK (farthest (was, s.mix()) == 0.0f);
    });
}
