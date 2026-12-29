// Cuts and joins as they're heard: a clip in pieces plays as it did whole,
// and joined pieces as they did apart.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "OnDisk.h"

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
        // A shared machine can be three times slower than it was an hour ago.
        // The command has a budget of its own (bl-commands, perf): where it's
        // slow too, the engine may be as slow beside it as it always is.
        const double slack = fromEnvironment ("BL_PERF_SLACK", 1.0);
        const double most = slack > 1.0 ? juce::jmax (100.0 * slack, 3.5 * command[2]) : 100.0;
        CHECK (took[2] < most);
    });
}
