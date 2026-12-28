// Random songs, as lines anyone can read and play again: what a song is made
// of, what goes wrong with one, and the fewest lines that still show it.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include "SongFolder.h"
#include <random>

namespace
{
/** Tracks ("+T0 0.4 0.1 44100": how long, from when, at which rate), stacks
    and busses, what's on them and where they lead. `names` gets them all. A
    strip gets one of `plugins`, or none. */
[[maybe_unused]] inline juce::StringArray anySong (std::mt19937& random, const juce::StringArray& plugins, juce::StringArray& names)
{
    const auto one = [&] (int n) { return (int) (random() % (unsigned) n); };
    juce::StringArray lines;
    const auto tracks = 2 + one (4), stacks = one (4), busses = one (3);
    for (int i = 0; i < stacks; ++i)
    {
        names.add ("S" + juce::String (i));
        lines.add ("track.add " + juce::String (one (3) == 0 ? "folder " : "stack ") + names[i]);
    }
    for (int i = 0; i < busses; ++i)
    {
        names.add ("X" + juce::String (i));
        lines.add ("track.add aux X" + juce::String (i));
    }
    for (int i = 0; i < tracks; ++i)
    {
        names.add ("T" + juce::String (i));
        const auto length = 0.3 + 0.1 * one (6), start = 0.05 * one (9);
        lines.add ("+T" + juce::String (i) + " " + juce::String (length, 2) + " " + juce::String (start, 2) + " " + (one (4) == 0 ? "44100" : "48000"));
    }
    const auto any = [&] { return names[one (names.size())]; };
    for (const auto& n : names)
    {
        if (stacks > 0 && one (3) > 0)
            lines.add ("track.move " + n + " --in S" + juce::String (one (stacks)));
        if (one (2) == 0)
            lines.add ("insert.add " + n + " " + plugins[one (plugins.size())]);
        lines.add ("fader.set " + n + " -" + juce::String (one (12)));
        if (one (3) == 0)
            lines.add ("pan.set " + n + " L" + juce::String (one (90)));
    }
    for (int i = 0; i < 4 + busses * 3; ++i)
    {
        const auto a = any(), b = any();
        switch (one (8))
        {
            case 0: lines.add ("mute " + a); break;
            case 1: lines.add ("solo " + a); break;
            case 2: lines.add ("track.output " + a + " " + b); break;
            case 3: lines.add ("insert.sidechain " + a + " 1 " + b); break;
            case 4: lines.add ("track.active " + a + " off"); break;
            case 5: lines.add ("auto.draw " + a + " fader 0.1s=-9,0.5s=0"); break;
            default: lines.add ("send.set " + a + " " + b + " -" + juce::String (one (12)) + (one (2) == 0 ? " --pre" : "")); break;
        }
    }
    return lines;
}

/** Do one of its lines; false if the song wouldn't have it. */
[[maybe_unused]] inline bool addLine (Song& s, const juce::String& l)
{
    if (! l.startsWith ("+"))
        return s.can (l);
    const auto w = juce::StringArray::fromTokens (l.substring (1), " ", "");
    s.track (w[0], w[1].getDoubleValue(), w[2].getDoubleValue(), w[3].getDoubleValue());
    return true;
}

/** The same going wrong with as few lines as it takes. */
[[maybe_unused]] inline juce::StringArray fewest (juce::StringArray lines, const std::function<bool (const juce::StringArray&)>& isWrong)
{
    // Many at once first: most of a song has nothing to do with it.
    for (int many = lines.size() / 2; many > 0;)
    {
        bool less = false;
        for (int i = lines.size() - many; i > -many; i -= many)
        {
            auto fewer = lines;
            fewer.removeRange (juce::jmax (0, i), many + juce::jmin (0, i));
            if (isWrong (fewer))
            {
                lines = fewer;
                less = true;
            }
        }
        if (! less || many > 1)
            many /= 2;
    }
    return lines;
}

/** The song in BL_SONG ("+T0 0.40 0.00 48000; mute T0"), to play one again
    that was printed; empty without. */
[[maybe_unused]] inline juce::StringArray songToPlayAgain()
{
    auto lines = juce::StringArray::fromTokens (juce::SystemStats::getEnvironmentVariable ("BL_SONG", {}), ";", "");
    lines.trim();
    lines.removeEmptyStrings();
    return lines;
}
} // namespace
