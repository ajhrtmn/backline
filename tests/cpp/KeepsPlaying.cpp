// The sound keeps going while you edit (ADR-0010): what an edit costs, and
// what is heard while it's made.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Stage.h"

namespace
{
/** From its first sound on. */
std::vector<float> fromTheStart (const std::vector<float>& x)
{
    size_t i = 0;
    while (i < x.size() && x[i] == 0.0f)
        ++i;
    return { x.begin() + (std::ptrdiff_t) i, x.end() };
}

struct Gap { size_t compared = 0, wrong = 0, longest = 0; float worst = 0; };

/** The first moments after play aren't always the same: Tracktion opens the
    clip's file a little sooner or later (1,372 samples, seen without a
    single edit). No test edits before this. */
constexpr size_t settledBy = 4096;

/** Where `heard` isn't what `expected` was, once playing has settled, up to
    the shorter one's end. */
Gap compare (const std::vector<float>& heard, const std::vector<float>& expected, float allow = 0.0f)
{
    Gap g;
    size_t run = 0;
    const auto end = std::min (heard.size(), expected.size());
    for (size_t i = settledBy; i < end; ++i)
    {
        ++g.compared;
        const float d = std::abs (heard[i] - expected[i]);
        g.worst = juce::jmax (g.worst, d);
        run = d > allow ? run + 1 : 0;
        g.wrong += d > allow ? 1 : 0;
        g.longest = juce::jmax (g.longest, run);
    }
    return g;
}

/** Real time: the device runs on a thread of its own at its own pace while
    `edits` happen on this one, `everyMs` apart. */
std::vector<float> liveRun (Stage& s, int seconds, int everyMs, const std::function<void (int)>& edits)
{
    s.play();
    std::atomic<bool> running { true };
    std::thread device ([&]
    {
        s.heard.reserve ((size_t) (rate * (seconds + 5)));
        auto next = std::chrono::steady_clock::now();
        while (running)
        {
            s.sound();
            next += std::chrono::microseconds ((int) (1.0e6 * block / rate));
            std::this_thread::sleep_until (next);
        }
    });
    const auto end = nowMs() + seconds * 1000.0;
    for (int n = 0; nowMs() < end; ++n)
    {
        juce::MessageManager::getInstance()->runDispatchLoopUntil (everyMs);
        edits (n);
    }
    running = false;
    device.join();
    CHECK (s.soundsYet());
    return fromTheStart (s.heard);
}

/** A run of random edits on a small song, as the GUI and the command line
    make them, some of them nonsense. The same seed gives the same run. */
struct AnyEdit
{
    explicit AnyEdit (uint32_t seed) : rng (seed) {}
    std::mt19937 rng;

    int upTo (int n)                          { return (int) (rng() % (uint32_t) n); }
    juce::String any (const juce::StringArray& of) { return of[upTo (of.size())]; }
    juce::String track()  { return any ({ "Kick", "Snare", "Bass", "Vox", "Drums", "Gtrs", "Keys", "Pad", "Verb", "Echo", "nope" }); }
    juce::String place()  { return juce::String (upTo (48) * 0.25, 2) + "s"; }
    juce::String clip()   { return any ({ "Kick", "Snare", "Vox", "Bass" }) + "#" + juce::String (1 + upTo (4)); }
    juce::String keys()   { return any ({ "Keys", "Pad" }); }
    juce::String bar()    { return juce::String (1 + upTo (6)); }
    juce::String slot()   { return juce::String (1 + upTo (4)); }
    juce::String onOff()  { return any ({ "on", "off" }); }
    juce::String take()   { return any ({ "Low", "High", "#1", "#3", "nope" }); }
    juce::String db()     { return juce::String (upTo (40) - 30); }
    /** What a lane can be for: some of it is never there. */
    juce::String setting()
    {
        return any ({ "fader", "fader", "pan", "mute", "send:Verb", "send:Echo", "1.threshold", "1.gain", "1.midGain1", "2.length", "1.wet", "2.mix", "1.blend", "1.blend", "2.blend",
                      "instrument.cutoff", "instrument.level", "midi1.rate", "midi1.semitones" });
    }
    /** A slot that has something in it, most of the time. */
    juce::String filled()  { return any ({ "Kick 1", "Vox 1", "Vox 2", "Verb 1", track() + " " + slot() }); }
    /** With or without the lanes under it. */
    juce::String follow()  { return any ({ "", " --lanes" }); }
    juce::String stretch()
    {
        const int from = upTo (40);
        return " --from " + juce::String (from * 0.25, 2) + "s --to " + juce::String ((from + 1 + upTo (12)) * 0.25, 2) + "s";
    }
    juce::String points()
    {
        juce::StringArray all;
        for (int n = 1 + upTo (4); --n >= 0;)
            all.add (place() + "=" + juce::String (upTo (30) - 24)
                     + any ({ "", "", ":hold", ":fast", ":slow:50", ":s-curve:-30", ":stairs", ":linear:80" }));
        return all.joinIntoString (",");
    }

    /** A song with something of everything. */
    static juce::StringArray start()
    {
        return { "track.add stack Drums", "track.add audio Kick --in Drums", "track.add audio Snare --in Drums",
                 "track.add folder Gtrs", "track.add audio Vox --in Gtrs", "track.add audio Bass",
                 "track.add instrument Keys", "track.add instrument Pad", "track.add aux Verb", "track.add aux Echo",
                 "instrument.set Keys synth", "instrument.set Pad keys", "insert.add Kick compressor",
                 "insert.add Vox eq", "insert.add Vox delay", "insert.add Verb reverb", "send.set Vox Verb -12",
                 "clip.add Kick tone 0s 4s", "clip.add Kick quiet 5s 2s", "clip.add Vox quiet 0s 6s", "comp.keep Vox Low", "comp.new Vox",
                 "clip.add Vox tone 1s 3s", "comp.keep Vox High",
                 "clip.new Keys 0s 4s", "note.add Keys#1 C4 0 1", "note.add Keys#1 E4 1 1", "midifx.add Keys arp",
                 "auto.draw Kick fader 0s=-12,3s=0:s-curve,6s=-6", "auto.draw Vox 2.length 0s=100,4s=600", "auto.draw Vox send:Verb 1s=-20,2s=0",
                 "mod.add Kick 1 lfo threshold" };
    }

    /** In a song that has a folder. */
    juce::String alternate()
    {
        return any ({ "alt.new A", "alt.new B", "alt.new B --from A", "sketch", "sketch.keep", "sketch.drop", "alt.remove A", "alt.rename A B",
                      "alt.switch A", "alt.switch A", "alt.switch B", "alt.switch Main", "alt.switch Main", "alt.switch Sketch" });
    }

    juce::String next()
    {
        switch (upTo (99))
        {
            case 0:  return "track.add " + any ({ "audio", "instrument", "aux", "stack", "folder", "vca" }) + " " + track();
            case 1:  return "track.add " + any ({ "audio", "instrument", "stack" }) + " " + track() + " --in " + any ({ "Drums", "Gtrs" });
            case 2:  return "track.delete " + track();
            case 3: case 4: return "track.move " + track() + " " + any ({ "--top", "--in Drums", "--in Gtrs" }) + " --at " + juce::String (upTo (5));
            case 5:  return "track.rename " + track() + " " + track();
            case 6: case 7: return "fader.set " + track() + " " + db();
            case 8:  return "pan.set " + track() + " " + any ({ "L30", "R100", "C" });
            case 9:  return "mute " + track();
            case 10: return "solo " + track();
            case 11: return "mono " + track();
            case 12: return "arm " + track();
            case 13: return "track.meter " + track() + " " + any ({ "pre", "post" });
            case 14: return "track.active " + track() + " " + onOff();
            case 15: case 16: return "track.output " + track() + " " + any ({ "main", "Verb", "Echo", "Drums", "Gtrs" });
            case 17: case 18: return "send.set " + track() + " " + any ({ "Verb", "Echo", "Kick" }) + " " + db() + any ({ "", "", " --pre" });
            case 19: return "send.remove " + track() + " " + any ({ "Verb", "Echo" });
            case 20: case 21: case 22:
                return "insert.add " + any ({ track(), track(), track(), "master" }) + " "
                     + any ({ "compressor", "gate", "eq", "limiter", "utility", "delay", "chorus", "reverb", "phaser", "multiband", "stripline" })
                     + any ({ "", " 1", " 2" });
            case 23: return "insert.remove " + any ({ track(), track(), "master" }) + " " + slot();
            case 24: return "insert.move " + any ({ track(), track(), "master" }) + " " + slot() + " " + slot();
            case 25: case 26: return "insert.bypass " + any ({ track(), track(), "master" }) + " " + slot();
            case 27: return "insert.match " + any ({ track(), track(), "master" }) + " " + slot();
            case 28: return "insert.delta " + track() + " " + slot();
            case 29: case 30:
                return "insert.set " + any ({ track(), track(), "master" }) + " " + slot() + " "
                     + any ({ "threshold", "ratio", "mix", "gain", "ceiling", "feedback", "wet", "level" }) + " " + juce::String (upTo (20) - 10);
            case 31: return "insert.sidechain " + track() + " " + slot() + " " + any ({ track(), track(), "none" });
            case 32: return "strip.apply " + any ({ track(), "master" }) + " " + any ({ "vocal", "loud", "empty", "\"drum bus\"" });
            case 33: return "mod.add " + track() + " " + slot() + " lfo " + any ({ "threshold", "gain", "level" });
            case 34: return "mod.set " + track() + " " + slot() + " 1 rate " + juce::String (1 + upTo (5));
            case 35: return "mod.remove " + track() + " " + slot() + " 1";
            case 36: return "instrument.set " + keys() + " " + any ({ "synth", "keys", "drums" });
            case 37: return "instrument.param " + keys() + " " + any ({ "cutoff", "level", "attack" }) + " " + juce::String (upTo (100));
            case 38: return any ({ "instrument.bypass ", "instrument.remove " }) + keys();
            case 39: return "midifx.add " + keys() + " " + any ({ "transpose", "chord", "velocity", "arp" });
            case 40: return any ({ "midifx.remove ", "midifx.bypass " }) + keys() + " 1";
            case 41: return "midifx.param " + keys() + " 1 " + any ({ "semitones", "rate", "amount", "octaves" }) + " " + juce::String (upTo (4));
            case 42: case 43: return "clip.add " + any ({ "Kick", "Snare", "Vox", "Bass" }) + " " + any ({ "tone", "quiet" }) + " " + place() + " " + place();
            case 44: case 45: return "clip.move " + clip() + " " + place() + any ({ "", "", " --to Bass", " --to Vox" }) + follow();
            case 46: return "clip.trim " + clip() + " " + any ({ "start", "end" }) + " " + place();
            case 47: return "clip.split " + clip() + " " + place();
            case 48: return any ({ "clip.delete " + clip() + follow(), "clip.mute " + clip() });
            case 49: return "clip.fade " + clip() + " " + any ({ "in", "out" }) + " 0.5s --shape " + any ({ "linear", "convex", "s-curve" });
            case 50: return "clip.gain " + clip() + " " + db();
            case 51: return "clip.line " + clip() + any ({ "", " 0=0 1s=-12", " 0=-6" });
            case 52: return "clip.loop " + clip() + " " + any ({ "2", "3", "off" });
            case 53: return "clip.new " + keys() + " " + place() + " " + place();
            case 54: case 55: return "note.add " + keys() + "#1 " + any ({ "C4", "E4", "G3" }) + " " + juce::String (upTo (8)) + " 1/4";
            case 56: return any ({ "note.remove " + keys() + "#1 #1", "note.edit " + keys() + "#1 #1 --pitch D4", "note.quantize " + keys() + "#1 1/8" });
            case 57: return any ({ "master.fader " + db(), "master.mono" });
            case 58: return any ({ "click off", "click always", "click recording", "countin 0", "countin 2", "click.level -20", "click.level 0", "song.key Bb" });
            case 59: return any ({ "song.tempo 90", "song.tempo 120", "song.meter 3/4", "song.meter 4/4", "version.save A", "version.restore A" });
            case 60: return "low latency";
            case 61: return "tempo.add " + bar() + ".1 " + juce::String (40 + upTo (200)) + any ({ "", "", " --ramp" });
            case 62: return any ({ "tempo.move " + bar() + ".1 " + bar() + ".3", "tempo.remove " + bar() + ".1", "tempo.ramp " + bar() + ".1 " + onOff() });
            case 63: return any ({ "meter.add " + bar() + " " + any ({ "3/4", "6/8", "7/8", "5/4" }), "meter.remove " + bar() });
            case 64: return "clip.follow " + any ({ clip(), keys() + "#1" }) + " " + onOff();
            case 65: return "clip.stretch " + clip() + " " + any ({ "1.5x", "0.7x", "off", "start 1s", "end " + place() });
            case 66:
                return any ({ "cycle", "cycle on", "cycle off", "cycle.clear", "cycle.set --from " + place() + " --to " + place(),
                              "cycle.set --from " + bar() + ".1 --to " + bar() + ".3" });
            case 67: case 68: return "comp.promote Vox " + take() + any ({ "", " --from " + place() + " --to " + place(), " --from " + place() + " --to " + place() });
            case 69: return any ({ "comp.swap Vox " + take(), "comp.keep Vox", "comp.new Vox" });
            case 70: case 71: return "clip.crossfade " + clip() + " " + any ({ "start", "end" }) + " " + any ({ "0", "0.02s", "1s" }) + any ({ "", " --shape linear" });
            case 72: case 73: return "listen " + any ({ take(), "off" });
            case 74: case 75: case 76: case 77: case 78: return "auto.draw " + any ({ track(), track(), track(), "master" }) + " " + setting() + " " + points();
            case 79: return "auto.draw " + track() + " " + any ({ "mute 1s=on,2s=off", "pan 0s=L50,4s=R50", "mute 0s=on" });
            case 80: return "auto.point " + track() + " " + setting() + " " + any ({ "#1", "#2", "all" }) + " " + any ({ "--value -3", "--at " + place(), "--shape stairs", "--bend 40" });
            case 81: return "auto.point.remove " + track() + " " + setting() + " " + any ({ "#1", "#2", "all" });
            case 82: return "auto.remove " + any ({ track(), "master" }) + " " + setting();
            case 83: return any ({ "auto.split " + track() + " " + setting() + " " + place(),
                                   "auto.cut " + track() + " " + setting() + stretch(),
                                   "auto.duplicate " + track() + " " + setting() + stretch(),
                                   "auto.transform " + track() + " " + setting() + " all --tilt 20 --scale 60",
                                   "auto.fill " + track() + " " + setting() + " -9" + stretch(),
                                   any ({ "auto.copy ", "auto.move " }) + track() + " " + setting() + stretch() + " --at " + place() + any ({ "", " --on Bass", " --for pan" }) });
            case 84: return "auto.on " + any ({ track(), "master" }) + " " + setting() + " " + onOff();
            case 87: case 88: case 89: return "insert.mix " + filled() + " " + any ({ "0", "30", "50", "99.9", "100", "100" });
            case 90: return "send.on " + any ({ "Vox Verb", "Vox Verb", track() + " Echo" }) + " " + onOff();
            case 91: return "mod.target " + any ({ "Kick 1", "Kick 1", filled() }) + " 1 blend " + any ({ "40", "-60", "off" });
            case 92: return "clip.cut " + place() + any ({ "", "", " --tracks Kick..Vox" });
            case 93: return any ({ "range.split" + stretch(), "clip.split Keys#1 " + place() });
            case 94: case 95: return "clip.join " + any ({ "Keys#1", "Keys#1", "Keys#1,Keys#2,Keys#3", clip() }); // sound needs a folder: Cutting.cpp
            case 85: case 86: return "section.add " + any ({ "A", "B" }) + " " + bar() + " " + juce::String (3 + upTo (8));
            case 96: return "section.move " + any ({ "#1", "#2", "#3" }) + " " + juce::String (1 + upTo (12));
            case 97: return any ({ "section.duplicate ", "section.delete " }) + any ({ "#1", "#2" });
            default: return any ({ "undo", "redo", "redo", "section.insert C " + bar() + " 2" });
        }
    }
};

/** The first line that differs, for a report that can be read. */
juce::String firstDifference (const juce::String& a, const juce::String& b)
{
    auto x = juce::StringArray::fromLines (a), y = juce::StringArray::fromLines (b);
    for (int i = 0; i < juce::jmax (x.size(), y.size()); ++i)
        if (x[i] != y[i])
            return "line " + juce::String (i) + "\n    have " + x[i] + "\n    want " + y[i];
    return {};
}

} // namespace

/** Whole-app runs of edits: BL_FUZZ_CASES runs (a few on each push, many at
    night) from BL_FUZZ_SEED on. */
static void anyRunOfEdits()
{
    run ("any run of edits ends at the same engine as building the song from nothing", []
    {
        const int cases = fromEnvironment ("BL_FUZZ_CASES", 6), first = fromEnvironment ("BL_FUZZ_SEED", 1);
        std::unique_ptr<Stage> stage, freshStage;
        int fulls = 0, steps = 0, changed = 0, switches = 0;
        const int before = failures; // another test's say nothing about this one
        for (int c = 0; c < cases && failures == before; ++c)
        {
            // New engines now and then: Tracktion keeps a little of every song
            // it built from nothing, and hundreds of runs would crawl.
            if (c % 5 == 0)
            {
                stage = std::make_unique<Stage>();
                freshStage = std::make_unique<Stage>();
            }
            auto& s = *stage;
            auto& fresh = *freshStage;
            const auto seed = (uint32_t) (first + c);
            AnyEdit edits (seed);
            // Every other song in a folder, with Alternates to switch between.
            // By its seed, so that one played alone is the same run again.
            const bool inFolder = seed % 2 == 1;
            s.leaveFolder();
            s.song = bl::project_new();
            if (inFolder)
                s.inFolder();
            fresh.toneId = s.toneId; // it plays the same song
            fresh.quietId = s.quietId;
            juce::StringArray done;
            for (const auto& l : AnyEdit::start())
                s.run (l);
            s.bind();
            for (int k = 0; k < 60; ++k)
            {
                // Sometimes a few land in one go, as a drag's or a take's do.
                for (int n = 1 + (edits.upTo (4) == 0 ? edits.upTo (5) : 0); --n >= 0;)
                {
                    const bool alternate = inFolder && edits.upTo (10) == 0;
                    const auto line = alternate ? edits.alternate() : edits.next();
                    // In a folder these make files, in their own time: Following.cpp.
                    if (inFolder && (line.startsWith ("clip.stretch") || line.startsWith ("clip.follow")))
                        continue;
                    if (line == "low latency")
                    {
                        // The app's own state, not the song's.
                        const bool on = ! s.binder->isLowLatency();
                        s.binder->setLowLatency (on);
                        fresh.binder->setLowLatency (on);
                        done.add (line);
                        continue;
                    }
                    if (line.startsWith ("listen "))
                    {
                        // The window's, too, and both engines are built from it.
                        const auto what = line.fromFirstOccurrenceOf (" ", false, false);
                        const auto vox = nodeIndex (*s.song, "Vox");
                        try { if (vox >= 0) s.song->listen (s.song->nodes()[(size_t) vox].id, bl::toRust (what == "off" ? juce::String() : what)); done.add (line); }
                        catch (const std::exception&) {}
                        continue;
                    }
                    try { s.run (line); done.add (line); ++changed; switches += alternate ? 1 : 0; }
                    catch (const std::exception&) {} // refused: nothing changed
                }
                const auto wanted = s.song->engine_song (s.binder->getSong());
                const auto plan = bl::engine_plan (s.binder->getSong(), *wanted);
                fulls += plan.full ? 1 : 0;
                ++steps;
                auto copies = s.song->copies_version();
                s.apply();
                if (k % 8 == 0)
                    s.settle(); // the graph gets built from it, too
                fresh.binder->rebuild (*s.song, s.files());
                // A stretched copy that's done in between is in one engine and
                // not in the other: once more, as the app does (followCopies).
                for (int again = 0; again < 100 && copies != s.song->copies_version(); ++again)
                {
                    copies = s.song->copies_version();
                    s.apply();
                    fresh.binder->rebuild (*s.song, s.files());
                }
                const auto have = everything (s), want = everything (fresh);
                const bool same = have == want && bl::EditBinder::describe (*s.edit) == bl::EditBinder::describe (*fresh.edit);
                CHECK (same);
                if (! same)
                {
                    std::cerr << "  seed " << seed << ", after edit " << done.size() << ": " << firstDifference (have, want)
                              << "\n  the last edits:\n    " << done.joinIntoString ("\n    ", juce::jmax (0, done.size() - fromEnvironment ("BL_FUZZ_SHOW", 8))) << "\n  the steps (kind, row, slot, other):";
                    for (const auto& x : plan.steps)
                        std::cerr << " " << (int) x.what << "," << x.row << "," << x.slot << "," << x.other;
                    std::cerr << "\n";
                    break;
                }
            }
        }
        std::cout << "  " << cases << " runs, " << changed << " edits (" << switches << " with Alternates), " << steps << " times applied, " << fulls << " full rebuilds\n";
        CHECK (changed > cases * 20); // it does edit
        CHECK (fulls * 4 < steps);    // and mostly in steps
    });
}

/** The tone runs through a plugin with a memory, so a plugin that started
    again would be heard. */
static void theToneGoesOn()
{
    run ("building the song from nothing is heard, so the test below can hear it", []
    {
        std::vector<float> heard[2];
        for (int turn = 0; turn < 2; ++turn)
        {
            Stage s;
            s.others (2, 2);
            s.run ("insert.add Tone reverb");
            s.play();
            for (int k = 0; k < 20; ++k)
            {
                if (turn == 1 && k == 10)
                    s.bind();
                s.settle();
                s.sound (8);
            }
            CHECK (s.soundsYet());
            heard[turn] = s.heard;
        }
        CHECK (compare (heard[1], heard[0]).wrong > 1000);
    });

    static const juce::StringArray edits
    {
        "fader.set T1 -6", "pan.set T1 L30", "insert.set T1 1 threshold -20", "insert.bypass T1 1", "clip.move T1#1 1s",
        "clip.add T1 quiet 20s 2s", "clip.gain T1#1 -3", "clip.split T1#1 3s", "clip.delete T1#2", "clip.fade T1#1 in 0.5s",
        "insert.set T1 2 threshold -30", "mute T1", "mute T1", "clip.line T1#1 0=0 1s=-12", "undo", "undo", "redo",
        "send.set T2 Verb -12", "send.set T2 Verb -20", "note.add Keys#1 C4 1 1", "note.remove Keys#1 #1",
        "instrument.param Keys cutoff 40", "track.rename T1 Renamed", "undo", "master.mono off",
        // Which make plugins and tracks, away from the tone:
        "insert.add T1 delay", "insert.remove T1 3", "track.add audio New", "clip.add New quiet 0s 5s", "track.move New --top --at 0",
        "track.output T2 Verb", "track.delete New", "track.active T2 off", "track.active T2 on",
        // The meter, and the tempo from somewhere the tone hasn't reached:
        "song.meter 3/4", "song.meter 4/4", "meter.add 30 7/8", "tempo.add 60.1 90", "tempo.ramp 60.1 on", "tempo.remove 60.1",
        // Sections it hasn't reached, though its clip is cut by them:
        "section.add Far 40 44", "section.add Farther 44 48", "section.move Farther 40", "section.move Farther 48",
        "section.insert Gap 50 2", "section.duplicate Far", "undo", "section.delete Gap",
    };

    run ("a steady tone plays on, sample for sample, while everything else is edited", []
    {
        for (const char* through : { "compressor", "reverb", "delay" })
        {
            std::vector<float> heard[2];
            size_t at[64] = {};
            for (int turn = 0; turn < 2; ++turn)
            {
                Stage s;
                s.others (4, 6);
                for (const char* l : { "track.add aux Verb", "track.add instrument Keys", "instrument.set Keys synth", "clip.new Keys 30s 4s" })
                    s.run (l);
                s.run ("insert.add Tone " + juce::String (through));
                s.bind();
                s.play();
                for (int k = 0; k < edits.size() + 8; ++k)
                {
                    if (turn == 1 && k >= 4 && k - 4 < edits.size())
                    {
                        s.run (edits[k - 4]);
                        s.apply();
                        at[k - 4] = s.heard.size();
                    }
                    s.settle();
                    s.sound (8);
                    juce::MessageManager::getInstance()->runDispatchLoopUntil (2);
                }
                CHECK (s.edit->getTransport().isPlaying() && s.soundsYet());
                heard[turn] = s.heard;
            }
            const auto g = compare (heard[1], heard[0]);
            float loudest = 0;
            for (auto x : heard[0])
                loudest = juce::jmax (loudest, std::abs (x));
            std::cout << "  through a " << through << ": " << edits.size() << " edits, " << g.compared << " samples, "
                      << g.wrong << " wrong, worst " << g.worst << "\n";
            CHECK (loudest > 0.01f && g.compared > 80000);
            CHECK (g.wrong == 0);
            for (size_t i = settledBy; i < heard[0].size() && g.wrong > 0; ++i)
                if (heard[0][i] != heard[1][i])
                {
                    int k = 0;
                    while (k + 1 < edits.size() && at[k + 1] <= i) ++k;
                    std::cerr << "  first wrong at " << i << ", after \"" << edits[k] << "\"\n";
                    break;
                }
        }
    });
}

static int firstHeardOnce (const juce::StringArray& lines, bool lowLatency = false)
{
    Stage s;
    s.run ("clip.move Tone#1 0.25s");
    s.run ("track.add audio Other");
    s.run ("clip.add Other quiet 0s 9s");
    for (const auto& l : lines)
        s.run (l);
    s.binder->setLowLatency (lowLatency);
    s.play (false);
    s.sound (100);
    for (size_t i = 0; i < s.heard.size(); ++i)
        if (std::abs (s.heard[i]) > 1.0e-5f)
            return (int) i;
    return -1;
}

/** The sample a tone that starts a quarter second in is first heard at. A
    file that's slow to open only ever makes it later: the earliest counts. */
static int firstHeard (const juce::StringArray& lines, bool lowLatency = false)
{
    int first = std::numeric_limits<int>::max();
    for (int i = 0; i < 3; ++i)
        if (const int at = firstHeardOnce (lines, lowLatency); at >= 0)
            first = juce::jmin (first, at);
    return first;
}

static void delays()
{
    run ("a bypassed plugin keeps its track in time, and low latency mode really takes the delay away", []
    {
        const int plain = firstHeard ({});
        const int late = firstHeard ({ "insert.add Other limiter" });
        std::cout << "  a limiter delays everything by " << late - plain << " samples\n";
        CHECK (late > plain);
        // On or off, on this track or another: everything stays lined up.
        CHECK (firstHeard ({ "insert.add Other limiter", "insert.bypass Other 1" }) == late);
        CHECK (firstHeard ({ "insert.add Tone limiter" }) == late);
        CHECK (firstHeard ({ "insert.add Tone limiter", "insert.bypass Tone 1" }) == late);
        CHECK (firstHeard ({ "insert.add Tone limiter", "insert.bypass Tone 1", "insert.add Other limiter" }) == late);
        // The master's own (new songs have one, off) costs nothing until it's on.
        CHECK (firstHeard ({ "insert.bypass master 1" }) == late);
        // Low latency mode: gone, not just switched off.
        CHECK (firstHeard ({ "insert.add Tone limiter", "insert.bypass master 1" }, true) == plain);
        CHECK (firstHeard ({ "insert.add Other limiter" }, true) == plain);
        CHECK (firstHeard ({ "insert.add Tone limiter", "insert.bypass Tone 1" }, true) == plain);
        // Armed: only what's monitored is bypassed, and the report says
        // what the rest still costs (EditBinder::LowLatencyReport).
        CHECK (firstHeard ({ "insert.add Other limiter", "arm Tone" }, true) == late);
    });

    run ("a new song's takes aren't shifted by a delay that isn't there", []
    {
        Stage s;
        s.play();
        auto* ctx = s.edit->getCurrentPlaybackContext();
        CHECK (ctx != nullptr && ctx->getLatencySamples() == 0); // Tracktion moves takes by this
        s.run ("insert.bypass master 1");
        s.apply();
        s.settle();
        s.sound (4);
        CHECK (ctx != nullptr && ctx->getLatencySamples() > 0);
    });
}

/** What Backline does while a take runs. */
static void takes()
{
    run ("a take survives every edit made during it, and what could harm it waits", []
    {
        Stage s;
        const auto dir = juce::File::createTempFile ("take");
        s.song = bl::project_create_at (bl::toRust (dir.getFullPathName()), "Take");
        for (const char* l : { "click off", "countin 0", "track.add audio Vox", "track.add audio Tone" })
            s.run (l);
        const auto named = juce::File::createTempFile ("in");
        CHECK (named.createDirectory().wasOk() && s.tone.getFile().copyFileTo (named.getChildFile ("tone.wav")));
        s.song->import_audio (s.song->nodes()[1].id, bl::toRust (named.getChildFile ("tone.wav").getFullPathName()), 0);
        const auto files = [&s] (const juce::String& id) { return juce::File (bl::toJuce (s.song->playable_path (bl::toRust (id)))); };
        for (const char* l : { "insert.add Tone compressor", "track.add aux Verb", "send.set Tone Verb -12", "insert.add Verb reverb",
                               "track.add instrument Keys", "instrument.set Keys synth", "clip.new Keys 0s 4s", "arm Vox" })
            s.run (l);
        auto& dm = s.engine.getDeviceManager();
        for (auto in : dm.getWaveInputDevices())
            in->setEnabled (true);
        dm.dispatchPendingUpdates();
        s.binder->rebuild (*s.song, files);
        s.settle();
        bl::Recorder rec (*s.edit, *s.binder);
        bl::Transport transport (*s.edit, rec); // guards the take, as in the app
        std::vector<juce::String> got;
        rec.onRecorded = [&] (rust::Box<bl::Capture> c) { got.push_back (bl::toJuce (s.song->add_capture (std::move (c)))); };

        // The device on its own thread; every sample that goes in is a step
        // up from the last, so a lost or repeated one shows in the take.
        std::atomic<bool> running { true };
        int64_t count = 0;
        std::thread device ([&]
        {
            juce::AudioBuffer<float> b (2, block);
            while (running)
            {
                for (int i = 0; i < block; ++i, ++count)
                    for (int c = 0; c < 2; ++c)
                        b.setSample (c, i, (float) (count % 4096) / 8192.0f);
                juce::MidiBuffer midi;
                s.io().processBlock (b, midi);
                std::this_thread::sleep_for (std::chrono::microseconds (2500));
            }
        });
        // Whatever goes wrong below, the thread ends first.
        const juce::ScopeGuard joined { [&] { running = false; if (device.joinable()) device.join(); } };
        auto wait = [] (int ms) { juce::MessageManager::getInstance()->runDispatchLoopUntil (ms); };
        wait (100);
        CHECK (rec.getRecordingNodes().empty());
        CHECK (transport.moveTo (0, rate).isEmpty());
        CHECK (transport.record (*s.song, s.song->record_onto ("", {}).nodes).isEmpty());
        wait (200);
        CHECK (rec.isRecording() && rec.getRecordingNodes().size() == 1);
        const auto vox = rec.getRecordingNodes().empty() ? juce::String() : rec.getRecordingNodes()[0];
        auto* track = s.binder->trackForNodeId (vox);
        auto* ctx = s.edit->getCurrentPlaybackContext();

        auto during = [&] (const juce::String& line, bool waits)
        {
            s.run (line);
            const bool left = s.binder->apply (*s.song, files, rec.getRecordingNodes());
            CHECK (left == waits);
            if (left != waits)
                std::cerr << "  \"" << line << "\" " << (left ? "waited" : "went in") << "\n";
            wait (20);
            transport.poll (rate);
            CHECK (rec.isRecording());
            CHECK (s.binder->trackForNodeId (vox) == track && s.edit->getCurrentPlaybackContext() == ctx);
        };
        // These go in at once.
        for (const char* l : { "fader.set Tone -6", "pan.set Tone L30", "fader.set Vox -3", "mute Vox on", "mute Vox off", "solo Tone",
                               "solo Tone", "insert.set Tone 1 threshold -20", "insert.bypass Tone 1", "send.set Tone Verb -20",
                               "clip.move Tone#1 1s", "clip.split Tone#1 4s", "clip.delete Tone#2", "undo", "note.add Keys#1 C4 0 1",
                               "instrument.param Keys cutoff 40", "track.rename Tone Lead", "track.rename Lead Tone", "master.fader -3" })
            during (l, false);
        // These wait, and nothing said later is held up by them.
        const auto rows = s.binder->getNumBoundTracks();
        during ("track.add audio More", true);
        CHECK (s.binder->getNumBoundTracks() == rows);
        during ("fader.set Tone -9", true);
        if (auto* at = dynamic_cast<te::AudioTrack*> (s.binder->trackForNodeId (bl::toJuce (s.song->nodes()[1].id))))
            CHECK (bl::EditBinder::describe (*s.edit).contains ("vol=-9.0dB"));
        for (const char* l : { "insert.add Tone limiter", "insert.remove Tone 1", "track.move Vox --at 3", "track.output Tone Verb",
                               "clip.move Tone#1 30s --to Vox", "song.tempo 90", "click.level -20", "insert.bypass master 1", "track.delete Vox", "undo" })
            during (l, true);
        s.binder->setLowLatency (true);
        during ("fader.set Tone -8", true);

        wait (300);
        transport.stop();
        rec.flush();
        running = false;
        device.join();
        CHECK (got.size() == 1);
        if (got.size() == 1)
        {
            juce::WavAudioFormat wav;
            std::unique_ptr<juce::AudioFormatReader> r (wav.createReaderFor (dir.getChildFile ("Audio Files").getChildFile ("Vox take 01.wav").createInputStream().release(), true));
            CHECK (r != nullptr && r->lengthInSamples > (int) rate / 2);
            if (r != nullptr)
            {
                juce::AudioBuffer<float> a (1, (int) r->lengthInSamples);
                r->read (&a, 0, a.getNumSamples(), 0, true, false);
                const auto* x = a.getReadPointer (0);
                auto step = [x] (int i) { return juce::roundToInt (x[i] * 8192.0f); };
                int jumps = 0, from = 0;
                while (from < a.getNumSamples() && x[from] == 0.0f)
                    ++from;
                for (int i = from + 2; i < a.getNumSamples(); ++i)
                    jumps += step (i) != (step (i - 1) + 1) % 4096 ? 1 : 0;
                std::cout << "  the take: " << a.getNumSamples() << " samples, " << jumps << " lost or repeated\n";
                CHECK (jumps == 0);
            }
            CHECK (got[0].contains ("Vox"));
        }
        // Over: the rest goes in, and the input lets go of the track.
        rec.releaseInputs();
        CHECK (! s.binder->apply (*s.song, files, rec.getRecordingNodes()));
        for (auto* in : ctx->getAllInputs())
            if (in->getInputDevice().getDeviceType() == te::InputDevice::waveDevice)
                CHECK (in->getTargets().isEmpty());
        CHECK (s.binder->getNumBoundTracks() == rows + 1);
        // The new tempo has copies made meanwhile: compare with all of them in.
        for (int i = 0; i < 1200 && s.song->copies_left() > 0; ++i)
            juce::MessageManager::getInstance()->runDispatchLoopUntil (50);
        CHECK (s.song->copies_left() == 0);
        CHECK (! s.binder->apply (*s.song, files, rec.getRecordingNodes()));
        const auto have = everything (s);
        Stage fresh;
        fresh.binder->setLowLatency (true);
        fresh.binder->rebuild (*s.song, files);
        const auto want = everything (fresh);
        CHECK (have == want);
        if (have != want)
            std::cerr << "  " << firstDifference (have, want) << "\n";
        s.song->close_session();
        dir.deleteRecursively();
        named.deleteRecursively();
    });
}

static void quietOnTheAudioThread()
{
    run ("no allocation on the audio thread while edits go in", []
    {
        if (! bl::rt::isEnabled())
        {
            std::cout << "  (guard compiled out in this configuration; skipped)\n";
            return;
        }
        Stage s (std::make_unique<OneThread>());
        s.others (4, 4);
        s.run ("insert.add Tone limiter");
        s.play();
        bl::rt::setAssertOnViolation (false);
        juce::MidiBuffer midi;
        auto watched = [&] (int blocks)
        {
            const auto before = bl::rt::getViolationCount();
            for (int i = 0; i < blocks; ++i)
            {
                s.buf.clear();
                bl::rt::ScopedNoAlloc guard;
                s.io().processBlock (s.buf, midi);
            }
            return (int) (bl::rt::getViolationCount() - before);
        };
        s.sound (50);
        const int usual = watched (100);
        int made = 0;
        for (const char* l : { "fader.set T1 -6", "insert.set T1 1 threshold -20", "insert.bypass T1 1", "insert.bypass Tone 1", "insert.bypass Tone 1",
                               "pan.set T2 L30", "mute T2", "clip.gain T1#1 -3", "clip.line T1#1 0=0 1s=-12" })
        {
            s.run (l);
            s.apply();
            const int here = watched (4);
            made += here;
            if (here > 0)
                std::cerr << "  " << l << ": " << here << "\n";
        }
        int swapped = 0;
        for (const char* l : { "clip.move T1#1 1s", "clip.delete T1#2", "insert.add T1 delay", "track.add audio New", "track.delete New" })
        {
            s.run (l);
            s.apply();
            s.settle();
            const int here = watched (4);
            swapped += here;
            if (here > 0)
                std::cerr << "  " << l << ": " << here << "\n";
        }
        bl::rt::setAssertOnViolation (true);
        std::cout << "  allocations: " << usual << " just playing, " << made << " while values go in, " << swapped << " with a new graph\n";
        CHECK (usual == 0 && made == 0 && swapped == 0);
    });
}

static void anyInput()
{
    run ("the binder takes any song at any time, with or without its files", []
    {
        Stage s, fresh;
        auto same = [&] (const bl::EditBinder::AssetResolver& r)
        {
            fresh.binder->rebuild (*s.song, r);
            const auto have = everything (s), want = everything (fresh);
            CHECK (have == want);
            if (have != want)
                std::cerr << "  " << firstDifference (have, want) << "\n";
        };
        const bl::EditBinder::AssetResolver none = [] (const juce::String&) { return juce::File(); };
        s.others (3, 3);
        // No resolver at all, then no files, then the files are there.
        CHECK (! s.binder->apply (*s.song));
        s.binder->apply (*s.song, none);
        same (none);
        s.apply();
        same (s.files());
        CHECK (s.binder->getNumBoundClips() == 10);
        // Another song without being told it's another; an empty one; back.
        auto first = std::move (s.song);
        s.song = bl::project_demo();
        s.apply();
        same (s.files());
        s.song = bl::project_new();
        s.apply();
        same (s.files());
        s.song = std::move (first);
        s.apply();
        same (s.files());
        // "Recording" on tracks that aren't there, and before anything is built.
        s.run ("track.add audio More");
        CHECK (s.binder->apply (*s.song, s.files(), { "nope", "", juce::String::repeatedString ("x", 100000) }));
        CHECK (! s.binder->apply (*s.song, s.files()));
        same (s.files());
        auto edit = bl::createBindableEdit (s.engine);
        bl::EditBinder early (*edit);
        CHECK (early.apply (*s.song, s.files(), { "nope" }));
        CHECK (early.getNumBoundTracks() == 0);
        // A new tempo or meter is a step like any other: nothing is made again.
        const auto before = bl::metrics_snapshot().full_rebuilds;
        for (const char* line : { "song.tempo 91", "tempo.add 3.1 140", "meter.add 2 6/8", "tempo.ramp #1 on", "undo" })
        {
            s.run (line);
            s.apply();
            same (s.files());
        }
        CHECK (bl::metrics_snapshot().full_rebuilds == before);
    });
}

/** ADR-0010's budgets. Only when asked (BL_BUDGET=1), in an optimised build,
    with nothing else running; BL_PERF_SLACK for slower machines. */
static void budget()
{
    run ("budget: a fader move on 64 tracks in 1 ms, a clip move in 5 ms", []
    {
        Stage s;
        s.others (63, 10);
        s.play();
        s.settle();
        auto time = [&] (const juce::String& line, double limit)
        {
            std::vector<double> took;
            for (int i = 0; i < 25; ++i)
            {
                s.run (line.replace ("%", juce::String (1 + i % 9)));
                const auto t0 = nowMs();
                s.apply();
                took.push_back (nowMs() - t0);
                s.settle();
                s.sound();
            }
            std::sort (took.begin(), took.end());
            std::cout << "  " << line << ": " << took[12] << " ms (worst " << took.back() << ", budget " << limit * perfSlack() << ")\n";
            CHECK (took[12] < limit * perfSlack());
        };
        time ("fader.set T1 -%", 1.0);
        time ("insert.set T1 1 threshold -1%", 1.0);
        time ("clip.move T1#1 0.%s", 5.0);
    });
}

/** What a tempo map costs the engine: taking a change in, and playing a
    block with it, up to the most changes a song takes. */
static void measureTempo()
{
    run ("measure tempo: changes taken in and played", []
    {
        for (int changes : { 1, 100, 1000, 3000, 10000 })
        {
            Stage s;
            s.others (63, 10);
            s.bind();
            for (int i = 1; i < changes; ++i)
                s.run ("tempo.add " + juce::String (1 + i / 4) + "." + juce::String (1 + i % 4) + " "
                       + juce::String (80 + (i * 37) % 90) + (i % 3 == 1 ? " --ramp" : ""));
            s.apply();
            s.play();
            s.settle();
            s.sound (4);
            std::vector<double> took, rebuilt, block;
            for (int i = 0; i < 9; ++i)
            {
                s.run ("song.tempo " + juce::String (100 + i));
                auto t = nowMs();
                s.apply();
                took.push_back (nowMs() - t);
                s.settle();
                t = nowMs();
                s.sound (20);
                block.push_back ((nowMs() - t) / 20);
                t = nowMs();
                s.bind();
                rebuilt.push_back (nowMs() - t);
                s.settle();
            }
            for (auto* v : { &took, &rebuilt, &block })
                std::sort (v->begin(), v->end());
            std::cout << "  " << changes << " changes (" << s.edit->tempoSequence.getNumTempos() << " in Tracktion): change "
                      << took[4] << " ms (worst " << took[8] << "), full rebuild " << rebuilt[4]
                      << " ms, one block of sound " << block[4] << " ms\n" << std::flush;
        }
    });
}

static void measure()
{
    run ("measure: rebuilding and changing, and what is heard", []
    {
        // BL_MEASURE=1024: only what an edit costs, in a song of that many tracks.
        const int tracks = fromEnvironment ("BL_MEASURE", 1);
        for (int others : tracks > 1 ? std::vector<int> { tracks - 1 } : std::vector<int> { 7, 63 })
        {
            const juce::StringArray moves { "fader.set T1 -%", "clip.move T1#1 0.%s", "insert.set T1 1 threshold -1%", "insert.add T1 delay" };
            for (bool full : { true, false })
                for (int m = 0; m < moves.size(); ++m)
                {
                    if (full && (m > 0 || tracks > 1))
                        continue;
                    // A new graph of so many tracks takes seconds; a value is quick to do again.
                    const int rounds = tracks > 1 && m % 2 == 0 ? 25 : 9;
                    Stage s;
                    s.others (others, 10);
                    s.bind();
                    s.play();
                    s.settle();
                    s.sound (4);
                    std::vector<double> took, graph;
                    for (int i = 0; i < rounds; ++i)
                    {
                        s.run (moves[m].replace ("%", juce::String (1 + i % 9)));
                        const auto t0 = nowMs();
                        full ? s.bind() : s.apply();
                        const auto t1 = nowMs();
                        s.settle();
                        took.push_back (t1 - t0);
                        graph.push_back (nowMs() - t1);
                        s.sound (4);
                    }
                    std::sort (took.begin(), took.end());
                    std::sort (graph.begin(), graph.end());
                    std::cout << "  " << others + 1 << " tracks, " << (full ? "full rebuild" : moves[m].toRawUTF8()) << ": "
                              << took[(size_t) rounds / 2] << " ms (worst " << took.back() << "), new graph " << graph[(size_t) rounds / 2] << " ms\n" << std::flush;
                }
            if (tracks > 1)
                continue;
            for (bool full : { true, false })
                for (const char* through : { "compressor", "reverb" })
                    for (const char* line : { "fader.set T1 -%", "insert.add Tone utility" })
                    {
                        const bool adding = juce::String (line).startsWith ("insert");
                        auto set = [&] (Stage& s) { s.others (others, 10); s.run ("insert.add Tone " + juce::String (through)); };
                        std::vector<float> expected;
                        {
                            Stage s;
                            set (s);
                            expected = liveRun (s, 2, 100, [] (int) {});
                        }
                        Stage s;
                        set (s);
                        int n = 0;
                        const auto heard = liveRun (s, 2, 250, [&] (int k)
                        {
                            s.run (juce::String (line).replace ("%", juce::String (1 + k % 9)));
                            full ? s.bind() : s.apply();
                            ++n;
                        });
                        const auto g = compare (heard, expected);
                        std::cout << "  " << others + 1 << " tracks, tone through a " << through << (full ? ", rebuilt " : ", changed ") << n
                                  << " times (" << (adding ? "plugin added to it" : "fader elsewhere") << "): " << g.wrong << " of " << g.compared
                                  << " samples wrong, longest run " << 1000.0 * (double) g.longest / rate << " ms, worst " << g.worst << "\n";
                    }
        }
    });
}

/** Tracktion saves two settings for every track it ever made. */
static void settingsStaySmall()
{
    run ("making tracks leaves nothing behind in the settings file, and what earlier versions left goes", []
    {
        const juce::String name = "BacklineTestsSettings";
        const auto count = [] (te::PropertyStorage& p)
        {
            int n = 0;
            for (const auto& k : p.getPropertiesFile().getAllProperties().getAllKeys())
                n += k.contains ("Track Wave Inputin_") || k.contains ("Track MIDI Inputin_") ? 1 : 0;
            return n;
        };
        juce::File folder;
        {
            te::PropertyStorage old (name);
            folder = old.getAppPrefsFolder();
            for (int i = 0; i < 2000; ++i)
                old.getPropertiesFile().setValue ("invalid_Track Wave Inputin_" + juce::String (i) + "_alias", "Vox");
            old.getPropertiesFile().setValue ("invalid_Wave Inputin_Mic_alias", "Singer"); // named by the player
            old.getPropertiesFile().setValue ("somethingElse", "5");
            CHECK (count (old) == 2000);
        }
        {
            bl::EngineSettings now (name);
            CHECK (count (now) == 0);
            CHECK (now.getPropertiesFile().getValue ("invalid_Wave Inputin_Mic_alias") == "Singer");
            CHECK (now.getPropertiesFile().getValue ("somethingElse") == "5");
            now.setPropertyItem (te::SettingID::invalid, "Wave Inputin_Line_alias", "Bass");
            CHECK (now.getPropertyItem (te::SettingID::invalid, "Wave Inputin_Line_alias", {}).toString() == "Bass");
        }
        CHECK (bl::EngineSettings (name).getPropertiesFile().getValue ("somethingElse") == "5"); // and on disk
        CHECK (folder.getFileName() == name && folder.deleteRecursively());

        // The smoke test's own: nothing of it lands beside the player's.
        const auto apart = juce::File::createTempFile ("settings");
        {
            bl::EngineSettings own (name, apart);
            CHECK (own.getAppPrefsFolder() == apart && own.getAppCacheFolder() == apart);
            own.getPropertiesFile().setValue ("somethingElse", "6");
        }
        CHECK (apart.getChildFile ("Settings.xml").existsAsFile() && ! folder.exists());
        CHECK (bl::EngineSettings (name, apart).getPropertiesFile().getValue ("somethingElse") == "6");

        // A test's device with no hardware, saved as the player's by a smoke
        // test before that: it goes. A real one stays.
        for (const juce::String type : { "Hosted Device", "ALSA", "CoreAudio", "Windows Audio" })
        {
            juce::XmlElement setup ("DEVICESETUP");
            setup.setAttribute ("deviceType", type);
            setup.setAttribute ("audioOutputDeviceName", "Out");
            bl::EngineSettings (name, apart).setXmlProperty (te::SettingID::audio_device_setup, setup);
            const auto kept = bl::EngineSettings (name, apart).getXmlProperty (te::SettingID::audio_device_setup);
            CHECK ((kept == nullptr) == (type == "Hosted Device"));
            CHECK (kept == nullptr || kept->getStringAttribute ("deviceType") == type);
        }
        CHECK (apart.deleteRecursively());

        Stage s;
        s.others (8, 1);
        s.bind();
        s.run ("track.add audio More");
        s.apply();
        CHECK (count (s.engine.getPropertyStorage()) == 0);
    });
}

void keepsPlayingTests()
{
    settingsStaySmall();
    anyRunOfEdits();
    theToneGoesOn();
    delays();
    takes();
    quietOnTheAudioThread();
    anyInput();
    if (fromEnvironment ("BL_BUDGET", 0) > 0)
        budget();
    if (const int tracks = fromEnvironment ("BL_MEASURE", 0); tracks > 0)
    {
        if (tracks == 1)
            measureTempo();
        measure();
    }
}
