// Clicks drawn out, as they're heard (M6 piece 16): what's drawn is played,
// and every other sample is what it was.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "OnDisk.h"

namespace
{
/** Where two sounds aren't the same, as stretches of samples: those less
    than a millisecond apart are one. */
std::vector<std::pair<int, int>> differ (const juce::AudioBuffer<float>& a, const juce::AudioBuffer<float>& b)
{
    CHECK (a.getNumSamples() == b.getNumSamples());
    std::vector<std::pair<int, int>> all;
    for (int i = 0; i < juce::jmin (a.getNumSamples(), b.getNumSamples()); ++i)
        for (int c = 0; c < 2; ++c)
            if (std::abs (a.getSample (c, i) - b.getSample (c, i)) >= nothing)
            {
                if (all.empty() || i > all.back().second + 48)
                    all.push_back ({ i, i });
                all.back().second = i;
                break;
            }
    return all;
}

juce::String said (const std::vector<std::pair<int, int>>& all)
{
    juce::StringArray s;
    for (const auto& [a, b] : all)
        s.add (juce::String (a) + "-" + juce::String (b));
    return s.isEmpty() ? "nowhere" : s.joinIntoString (", ");
}

float peakIn (const juce::AudioBuffer<float>& b, int from, int to) { return b.getMagnitude (from, to - from); }

std::string opened (const juce::String& path, double& ms)
{
    const auto t = nowMs();
    auto song = bl::project_open_at (bl::toRust (path));
    ms = nowMs() - t;
    const auto name = std::string (song->nodes()[0].name);
    song->close_session();
    return name;
}
} // namespace

void patchingTests()
{
    run ("exit test: a drawn-out click is gone, every other sample is the same, and one undo brings it back", []
    {
        struct Way { std::vector<const char*> lines; const char* track; std::vector<int> at; };
        // The click is 41 samples long and starts where `at` says, in every
        // pass of a loop.
        for (const auto& way : std::vector<Way> {
                 { { "track.delete Old" }, "New", { 100000 } },
                 { { "track.delete New" }, "Old", { 100000 } },
                 { { "track.delete Old", "clip.fade New#1 in 3s --shape convex", "clip.line New#1 0=-6 2s=3 5s=-20 9s=0" }, "New", { 100000 } },
                 { { "track.delete Old", "clip.split New#1 100017", "clip.fade New#1 out 1s" }, "New", { 100000 } },
                 { { "track.delete Old", "clip.trim New#1 end 4s", "clip.loop New#1 --to 10s" }, "New", { 100000, 292000 } },
                 { { "track.delete New", "clip.trim Old#1 start 2s", "clip.move Old#1 1s" }, "Old", { 100000 } } })
        {
            OnDisk d;
            for (const char* l : way.lines)
                d.s.run (l);
            const auto clip = juce::String (way.track) + "#";
            const auto pieces = clipsOn (d.s, way.track);
            const auto on = [&] (const juce::String& what, const juce::String& how)
            {
                for (int k = 1; k <= pieces; ++k)
                    try { d.s.run (what + " " + clip + juce::String (k) + " " + how); }
                    catch (const std::exception&) {}
            };
            const auto clean = d.sound (10.0);
            CHECK (peakOf (clean) > 0.1f);
            // A click: as loud as it gets, on both sides of a cut if there's one.
            if (pieces == 1)
                on ("clip.patch", "100000=1,100020=-1,100040=1");
            else
            {
                d.s.run ("clip.patch " + clip + "1 100000=1,100016=-1");
                d.s.run ("clip.patch " + clip + "2 100017=-1,100040=1");
            }
            const auto clicks = d.sound (10.0);
            const auto drawn = differ (clean, clicks);
            CHECK (drawn.size() == way.at.size());
            for (size_t i = 0; i < drawn.size() && i < way.at.size(); ++i)
                CHECK (drawn[i].first >= way.at[i] && drawn[i].second <= way.at[i] + 40);
            // Out it goes.
            on ("clip.smooth", "100000 100041");
            const auto smooth = d.sound (10.0);
            const auto left = differ (clean, smooth);
            for (size_t i = 0; i < left.size() && i < way.at.size(); ++i)
            {
                CHECK (left[i].first >= way.at[i] && left[i].second <= way.at[i] + 40);
                CHECK (peakIn (smooth, way.at[i], way.at[i] + 41) < 0.6f * peakIn (clicks, way.at[i], way.at[i] + 41));
            }
            CHECK (left.size() == way.at.size());
            std::cout << "  " << way.lines.back() << ": drawn " << said (drawn) << "; smoothed " << said (left) << "\n";
            for (int k = 0; k < pieces; ++k)
                d.s.run ("undo");
            CHECK (apart (clicks, d.sound (10.0)) < nothing);
            for (int k = 0; k < pieces; ++k)
                d.s.run ("undo");
            CHECK (apart (clean, d.sound (10.0)) < nothing);
        }
    });

    run ("a stretched clip plays the patched sound", []
    {
        // Five of ten seconds in, 1.3 times as long; silent around the click,
        // or the noise's own peaks would hide it.
        OnDisk d;
        lines (d.s, { "track.delete Old", "clip.stretch New#1 end 13s", "clip.patch New#1 308000=0,316000=0" });
        const auto peak = [&d] { return peakIn (d.sound (13.0), 311500, 312500); };
        const auto clean = peak();
        d.s.run ("clip.patch New#1 312000=1,312013=-1,312026=1");
        const auto click = peak();
        d.s.run ("clip.smooth New#1 311900 312100");
        const auto smooth = peak();
        std::cout << "  " << clean << " before, " << click << " with a click, " << smooth << " smoothed\n";
        CHECK (clean < 0.01f && click > 0.3f && smooth < 0.01f);
    });

    run ("a hundred random patches over each other, among cuts, play as they were drawn", []
    {
        OnDisk d;
        d.s.run ("track.delete Old");
        const auto clean = d.sound (10.0);
        juce::AudioBuffer<float> want (clean);
        std::mt19937 random (16);
        const auto one = [&] (int n) { return (int) (random() % (unsigned) n); };
        // As loud in the mix as the level drawn.
        d.s.run ("clip.patch New#1 1000=0.5,2000=0.5");
        const auto loud = d.sound (10.0).getSample (0, 1500) / 0.5f;
        d.s.run ("undo");
        for (int n = 0; n < 100; ++n)
        {
            const auto at = 48000 + one (5000), end = at + 1 + one (300);
            const auto level = (one (200) - 100) / 100.0f;
            d.s.run ("clip.patch New#1 " + juce::String (at) + "=" + juce::String (level) + "," + juce::String (end) + "=" + juce::String (level));
            for (int c = 0; c < 2; ++c)
                for (int i = at; i <= end; ++i)
                    want.setSample (c, i, level * loud);
        }
        for (int n = 0; n < 20; ++n)
            d.s.run ("clip.cut " + juce::String (48000 + one (6000)));
        const auto got = d.sound (10.0);
        std::cout << "  " << dbApart (want, got) << " dB, wrong at " << said (differ (want, got)) << "\n";
        CHECK (apart (want, got) < nothing);
    });

    run ("a patch drawn while it plays is heard within a tenth of a second, and nothing stops", []
    {
        OnDisk d;
        d.s.run ("track.delete Old");
        d.sound (1.0);
        d.s.play();
        double slowest = 0;
        for (int k = 0; k < 8; ++k)
        {
            for (int i = 0; i < 40; ++i)
            {
                d.s.sound();
                juce::MessageManager::getInstance()->runDispatchLoopUntil (1);
            }
            const auto from = d.s.heard.size();
            const auto now = (int64_t) std::llround (d.s.edit->getCurrentPlaybackContext()->getPosition().inSeconds() * rate);
            const auto at = now + (int64_t) (0.1 * rate);
            const auto t = nowMs();
            d.s.run ("clip.patch New#1 " + juce::String (at) + "=1," + juce::String (at + 960) + "=1");
            d.s.apply();
            const auto took = nowMs() - t;
            slowest = juce::jmax (slowest, took);
            // The rest of the tenth of a second, as the device would take it.
            for (int i = 0; i < 40; ++i)
            {
                d.s.sound();
                juce::MessageManager::getInstance()->runDispatchLoopUntil (3);
            }
            int loud = 0, gaps = 0;
            for (auto i = from; i < d.s.heard.size(); ++i)
            {
                loud += std::abs (d.s.heard[i]) > 0.6f;
                gaps = d.s.heard[i] == 0.0f ? gaps + 1 : gaps;
            }
            CHECK (loud > 900 && loud <= 961);
            CHECK (gaps < 8); // noise is hardly ever exactly 0
        }
        std::cout << "  at most " << slowest << " ms until the engine has it\n";
        CHECK (slowest < 100.0 * perfSlack());
        CHECK (d.s.soundsYet());
    });

    run ("a patch whose file is gone or broken leaves the recording, and it's said", []
    {
        OnDisk d;
        d.s.run ("track.delete Old");
        const auto clean = d.sound (10.0);
        d.s.run ("clip.patch New#1 100000=1,100040=-1");
        CHECK (apart (clean, d.sound (10.0)) > 0.1f);
        d.s.song->save();
        const auto path = d.dir.getChildFile ("Song.backline");
        const auto files = path.getChildFile ("Clip Patches").findChildFiles (juce::File::findFiles, false);
        CHECK (files.size() == 1);
        for (const bool gone : { false, true })
        {
            d.s.song->close_session();
            CHECK (gone ? files[0].deleteFile() : files[0].replaceWithText ("RIFF"));
            d.s.song = bl::project_open_at (bl::toRust (path.getFullPathName()));
            CHECK (apart (clean, d.sound (10.0)) < nothing);
            const auto why = d.s.song->copies_problems();
            CHECK (why.size() == 1 && bl::toJuce (why[0]).contains ("recording plays there"));
        }
    });

    if (fromEnvironment ("BL_BUDGET", 0) == 0)
        return;
    run ("budget: a song with 1,000 patches opens and plays in time", []
    {
        double open[2] {}, first[2] {}, one[2] {};
        for (const int many : { 0, 1000 })
        {
            OnDisk d;
            d.s.run ("track.delete Old");
            for (int k = 0; k < many; ++k)
                d.s.run ("clip.patch New#1 " + juce::String (1000 + k * 400) + "=0." + juce::String (k + 1) + "," + juce::String (1040 + k * 400) + "=0");
            d.s.song->save();
            const auto path = d.dir.getChildFile ("Song.backline").getFullPathName();
            d.s.song->close_session();
            const int i = many > 0;
            std::vector<double> took;
            for (int n = 0; n < 9; ++n)
                opened (path, took.emplace_back());
            std::sort (took.begin(), took.end());
            open[i] = took[4];
            d.s.song = bl::project_open_at (bl::toRust (path));
            auto t = nowMs();
            d.s.bind();
            first[i] = nowMs() - t;
            t = nowMs();
            d.s.run ("clip.patch New#1 450000=1,450020=1");
            d.s.apply();
            one[i] = nowMs() - t;
        }
        std::cout << "  open " << open[0] << " ms, with 1,000 " << open[1] << "; into the engine " << first[0] << ", " << first[1] << "; one more " << one[0] << ", " << one[1] << "\n";
        CHECK (one[1] < 100.0 * perfSlack());
    });
}
