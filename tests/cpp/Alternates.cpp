// Switching between Alternates (ADR-0015) as the engine sees it: what is heard
// across a switch, and how long one takes. Random edits and switches are with
// the others, in KeepsPlaying.cpp; plugins' settings in KeptStates.cpp.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Stage.h"

namespace
{
/** A stage whose song is in a folder. */
struct Side : Stage
{
    Side()
    {
        inFolder();
        for (const char* l : { "click off", "countin 0", "track.add audio Tone", "clip.add Tone tone 0s 60s" })
            run (l);
    }

    /** Main, and one where every track differs. The tone is the same in both. */
    void two (int tracks)
    {
        run ("alt.new B");
        for (int t = 1; t <= tracks; ++t)
        {
            const auto name = "T" + juce::String (t);
            run ("fader.set " + name + " -" + juce::String (1 + t % 20));
            run ("clip.move " + name + "#1 0.5s");
            run ("insert.set " + name + " 1 threshold -" + juce::String (1 + t % 30));
        }
        run ("insert.add T1 delay");
        run ("track.add audio Extra");
        run ("clip.add Extra quiet 0s 4s");
        run ("alt.switch Main");
    }
};
} // namespace

void alternateTests()
{
    run ("what two Alternates have in common plays on, sample for sample, through every switch", []
    {
        std::vector<float> heard[2];
        for (int turn = 0; turn < 2; ++turn)
        {
            Side s;
            s.others (4, 6);
            s.run ("insert.add Tone reverb");
            s.two (4);
            s.bind();
            s.play();
            for (int k = 0; k < 32; ++k)
            {
                if (turn == 1 && k >= 4 && k < 28)
                {
                    s.run (k % 2 == 0 ? "alt.switch B" : "alt.switch Main");
                    s.apply();
                    CHECK (s.song->nodes().size() == (k % 2 == 0 ? 6u : 5u));
                }
                s.settle();
                s.sound (8);
                juce::MessageManager::getInstance()->runDispatchLoopUntil (2);
            }
            CHECK (s.edit->getTransport().isPlaying() && s.soundsYet());
            heard[turn] = s.heard;
        }
        const auto end = std::min (heard[0].size(), heard[1].size());
        size_t wrong = 0;
        for (size_t i = 4096; i < end; ++i) // settledBy: see KeepsPlaying.cpp
            wrong += heard[0][i] != heard[1][i] ? 1 : 0;
        std::cout << "  24 switches, " << end << " samples, " << wrong << " wrong\n";
        CHECK (end > 60000 && wrong == 0);
    });

    run ("budget: another Alternate of a 64-track song is there in 300 ms, while it plays", []
    {
        Side s;
        s.others (63, 10);
        s.two (63);
        s.song->save_to_disk();
        // As the first switch after opening is: the other one comes from its file.
        s.again();
        s.play();
        std::vector<double> took, engine;
        for (int i = 0; i < 16; ++i)
        {
            s.run ("fader.set T2 -" + juce::String (1 + i)); // so there is something to save
            s.apply();
            s.settle();
            s.sound (2);
            const auto t0 = nowMs();
            s.run (i % 2 == 0 ? "alt.switch B" : "alt.switch Main");
            const auto t1 = nowMs();
            s.apply();
            took.push_back (nowMs() - t0);
            engine.push_back (nowMs() - t1);
            s.settle();
            s.sound (2);
        }
        CHECK (s.edit->getTransport().isPlaying());
        const auto first = took[0];
        std::sort (took.begin(), took.end());
        std::sort (engine.begin(), engine.end());
        std::cout << "  the first " << first << " ms, then " << took[8] << " (worst " << took.back() << "), of it the engine "
                  << engine[8] << " (budget " << 300 * perfSlack() << ")\n";
        CHECK (first < 300 * perfSlack() && took[8] < 300 * perfSlack());
    });
}
