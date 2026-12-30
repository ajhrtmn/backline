// Compare by ear (ADR-0015, point 7), with the renders and the playing the
// app has: M6 piece 13's exit test, its budget, and what gets in the way.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Installed.h"
#include "SongFolder.h"
#include "SongHearing.h"

namespace
{
/** A stage whose song is in a folder, and what the app does sixty times a
    second for Compare by ear. */
struct Ear : Stage
{
    bl::SongHearing renders { engine, binder->getHearing() };
    const bl::Hearing& deck { binder->getHearing() };
    int64_t cycle = -1;
    bool recording = false;

    explicit Ear (int seconds = 14, std::unique_ptr<HeadlessBehaviour> b = std::make_unique<HeadlessBehaviour>()) : Stage (std::move (b))
    {
        inFolder();
        lines (*this, { "click off", "countin 0", "track.add audio Tone" });
        run ("clip.add Tone tone 0s " + juce::String (seconds) + "s");
    }

    te::TransportControl& transport() { return edit->getTransport(); }
    int64_t place()                   { return te::toSamples (transport().getPosition(), rate); }
    void go (double seconds)          { transport().setPosition (te::TimePosition::fromSeconds (seconds)); }

    void follow()
    {
        bl::BridgeHearAt at;
        at.position = place();
        at.song_rate = (uint32_t) rate;
        at.cycle = cycle;
        at.playing = transport().isPlaying();
        at.recording = recording;
        renders.follow (*song, [this] { return bl::SongRender::From { files(), bl::stateLoaderFor (*song) }; }, at);
    }
    void hear (const juce::String& line) { song->hear (deck, bl::toRust (line)); }
    bl::BridgeHeard how()                { return deck.how_heard(); }
    juce::String said()                  { return bl::toJuce (how().said); }

    /** The two sides rendered here, or all of both. */
    bool ready()  { return until ([this] { return how().ready && ! how().again; }); }
    bool done()   { return until ([this] { return how().done && ! how().again; }); }
    bool until (const std::function<bool()>& there)
    {
        const auto t0 = nowMs();
        waitFor ([&] { follow(); return there() || said().isNotEmpty(); });
        if (! there())
            std::cerr << "  not there after " << nowMs() - t0 << " ms: " << said() << "\n";
        return there();
    }

    /** Play, as it is, until what was asked for is what's heard. */
    bool lit()
    {
        return waitFor ([&]
        {
            follow();
            sound();
            return how().lit;
        });
    }

    /** What the device plays from here on. The blocks come no faster than the
        disk brings what they need, as it would be. How many were something
        else than what was asked for is in `otherwise`. */
    juce::AudioBuffer<float> next (int blocks)
    {
        juce::AudioBuffer<float> b (2, blocks * block);
        otherwise = 0;
        for (int i = 0; i < blocks; ++i)
        {
            sound();
            for (int c = 0; c < 2; ++c)
                b.copyFrom (c, i * block, buf, c, 0, block);
            otherwise += how().lit ? 0 : 1;
            if (i % 4 == 0)
            {
                follow();
                juce::Thread::sleep (2);
            }
        }
        return b;
    }
    int otherwise = 0;

    /** How late the song comes out by its plugins' delays. */
    int lateness() { auto* c = edit->getCurrentPlaybackContext(); return c != nullptr ? c->getLatencySamples() : 0; }

    void stop() { transport().stop (false, false); }
    /** From `seconds` on, with everything in memory. */
    void playFrom (double seconds)
    {
        stop();
        settle();
        go (seconds);
        follow();
        juce::Thread::sleep (50);
        transport().play (false);
    }

    /** Tracks with sounds of their own, through things that ring. */
    void band()
    {
        lines (*this, { "insert.add Tone compressor", "fader.set Tone -9" });
        for (int t = 1; t <= 3; ++t)
        {
            const auto name = "N" + juce::String (t);
            const auto f = folder.getChildFile (name + ".wav");
            juce::WavAudioFormat wav;
            juce::Random random (t);
            {
                std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (f), rate, 2, 24, {}, 0));
                juce::AudioBuffer<float> b (2, (int) rate * 12);
                for (int c = 0; c < 2; ++c)
                    for (int i = 0; i < b.getNumSamples(); ++i)
                        b.setSample (c, i, i % (9000 + 1000 * t) < 2000 ? 0.2f * (random.nextFloat() - 0.5f) : 0.0f);
                w->writeFromAudioSampleBuffer (b, 0, b.getNumSamples());
            }
            run ("track.add audio " + name);
            noises.push_back (f);
            const auto id = bl::toJuce (song->import_audio (song->nodes()[(size_t) nodeIndex (*song, name.toRawUTF8())].id, bl::toRust (f.getFullPathName()), 0).asset);
            theirs[id] = f;
        }
        lines (*this, { "insert.add N1 reverb", "insert.add N2 delay", "insert.add N3 gate", "pan.set N2 L30" });
        own = [this] (const juce::String& id) -> juce::File
        {
            if (const auto f = theirs.find (id); f != theirs.end())
                return f->second;
            return id.startsWith (toneId) ? tone.getFile() : quiet.getFile();
        };
    }
    std::vector<juce::File> noises;
    std::map<juce::String, juce::File> theirs;
};

/** The steepest step from one sample to the next. */
float steepest (const std::vector<float>& x, size_t from = 0)
{
    float most = 0;
    for (size_t i = from + 1; i < x.size(); ++i)
        most = juce::jmax (most, std::abs (x[i] - x[i - 1]));
    return most;
}

/** How many samples `b` is behind `a` where they're closest, and how far
    apart they are there. */
std::pair<int, float> closest (const juce::AudioBuffer<float>& a, const juce::AudioBuffer<float>& b, int from, int count)
{
    std::pair<int, float> best { 0, 10.0f };
    for (int shift = -64; shift <= 64; ++shift)
    {
        float most = 0;
        for (int i = from; i < from + count; i += 7)
            most = juce::jmax (most, std::abs (a.getSample (0, i) - b.getSample (0, i + shift)));
        if (most < best.second)
            best = { shift, most };
    }
    return best;
}

float rmsOf (const juce::AudioBuffer<float>& b) { return b.getRMSLevel (0, 0, b.getNumSamples()); }

bool sameTwice (const juce::AudioBuffer<float>& a, const juce::AudioBuffer<float>& b) { return farthest (a, b) < nothing; }
} // namespace

static void theExitTest()
{
    run ("exit test: two identical Versions leave nothing, by one render and by one each", []
    {
        Ear s;
        s.band();
        lines (s, { "version.save \"Mix 1\"", "version.save \"Mix 2\"" });
        // The same to hear, but another song: each side has a render of its own.
        lines (s, { "track.add audio Empty", "version.save \"Mix 3\"" });
        s.bind();
        for (const char* other : { "Mix 2", "Mix 3" })
        {
            s.hear ("compare \"Mix 1\" \"" + juce::String (other) + "\"");
            s.hear ("ab difference");
            CHECK (s.done());
            s.playFrom (0);
            CHECK (s.lit());
            const auto left = s.next (1200);
            CHECK (s.otherwise == 0);
            s.hear ("ab a");
            CHECK (s.lit());
            const auto sound = s.next (100);
            std::cout << "  against " << other << ": " << db (peakOf (left)) << " left of " << db (peakOf (sound)) << "\n";
            CHECK (peakOf (left) < nothing && peakOf (sound) > 0.05f);
        }
        // And one thing that isn't the same is all that's left.
        lines (s, { "fader.set N1 -60" });
        s.hear ("compare \"Mix 1\" now");
        s.hear ("ab difference");
        CHECK (s.done());
        s.playFrom (0);
        CHECK (s.lit());
        CHECK (peakOf (s.next (400)) > 0.01f && s.otherwise == 0);
    });

    run ("exit test: switching makes no click, allocates nothing and leaves the playhead where it is", []
    {
        // With and without: the same blocks, and the same places after them.
        std::vector<int64_t> places[2];
        for (int turn = 0; turn < 2; ++turn)
        {
            Ear s (14, std::make_unique<OneThread>());
            lines (s, { "version.save Loud", "fader.set Tone -6" });
            s.bind();
            s.play();
            s.hear ("compare Loud now");
            s.hear ("compare.match off");
            s.hear ("ab a");
            CHECK (s.done());
            s.playFrom (0);
            CHECK (s.lit());
            s.playFrom (1.0);
            s.sound (20);
            s.heard.clear();
            bl::rt::setAssertOnViolation (false);
            const auto before = bl::rt::getViolationCount();
            juce::MidiBuffer midi;
            const char* what[] = { "ab b", "ab difference", "ab off", "ab a", "ab" };
            for (int i = 0; i < 900; ++i)
            {
                // As fast as it can be, then with time for each to be heard.
                if (turn == 1 && (i < 300 || i % 7 == 0))
                    s.hear (what[i % 5]);
                s.buf.clear();
                {
                    bl::rt::ScopedNoAlloc guard;
                    s.io().processBlock (s.buf, midi);
                }
                s.heard.insert (s.heard.end(), s.buf.getReadPointer (0), s.buf.getReadPointer (0) + block);
                places[turn].push_back (s.place());
                if (i % 4 == 0)
                {
                    s.follow();
                    juce::Thread::sleep (1);
                }
            }
            bl::rt::setAssertOnViolation (true);
            const auto made = (int) (bl::rt::getViolationCount() - before);
            // A quarter of full scale at 441 Hz, and a fade over it.
            const auto slope = 0.25f * 441.0f * juce::MathConstants<float>::twoPi / (float) rate;
            std::cout << "  " << (turn == 1 ? "switching" : "not") << ": steepest " << steepest (s.heard) << " (the tone's own " << slope << "), " << made << " allocations\n";
            CHECK (made == 0);
            CHECK (steepest (s.heard) < slope + 0.25f / 256.0f * 1.5f);
        }
        CHECK (places[0] == places[1]);
    });

    run ("exit test: the two sides are as loud as each other to a tenth of a LU, and the louder is the one turned down", []
    {
        Ear s;
        s.band();
        lines (s, { "version.save Quiet", "fader.set Tone -1", "fader.set N1 5", "fader.set N2 5", "fader.set N3 5", "insert.bypass Tone 1" });
        s.bind();
        s.hear ("compare Quiet now");
        s.hear ("ab a");
        CHECK (s.done());
        juce::AudioBuffer<float> sides[2], plain[2];
        for (int turn = 0; turn < 4; ++turn)
        {
            s.hear (turn < 2 ? "compare.match off" : "compare.match on");
            s.hear (turn % 2 == 0 ? "ab a" : "ab b");
            s.playFrom (0);
            CHECK (s.lit());
            s.playFrom (0);
            s.sound (2);
            (turn < 2 ? plain : sides)[turn % 2] = s.next (1800);
            CHECK (s.otherwise == 0);
        }
        const auto gain = [] (const juce::AudioBuffer<float>& a, const juce::AudioBuffer<float>& b) { return juce::Decibels::gainToDecibels (rmsOf (a) / rmsOf (b)); };
        const auto turnedA = gain (sides[0], plain[0]), turnedB = gain (sides[1], plain[1]);
        // The meter's own word for it, before and after.
        const auto lufs = [] (const juce::AudioBuffer<float>& b)
        {
            return bl::loudness_of ({ b.getReadPointer (0), (size_t) b.getNumSamples() }, { b.getReadPointer (1), (size_t) b.getNumSamples() }, (uint32_t) rate);
        };
        std::cout << "  as they are " << lufs (plain[0]) << " and " << lufs (plain[1]) << " LUFS, matched " << lufs (sides[0]) << " and " << lufs (sides[1]) << "\n";
        CHECK (std::abs (turnedA) < 0.01f && turnedB < -3.0f);
        CHECK (std::abs (lufs (sides[0]) - lufs (sides[1])) < 0.1);
        CHECK (std::abs (s.how().louder_db / 10.0 + turnedB) < 0.1);
    });
}

static void inStep()
{
    run ("what's heard is in step with the song to the sample, however late its plugins make it", []
    {
        for (const char* late : { "", "limiter", "installed" })
        {
            Ear s;
            install (s);
            Hosted::setLate (3001, 3001);
            const juce::String what (late);
            if (what == "limiter")
                s.run ("insert.add Tone limiter");
            if (what == "installed")
                s.run ("insert.add Tone \"ext:BLTest:Test Gain\"");
            s.bind();
            const auto live = played (s, 3.0);
            s.hear ("compare now");
            s.hear ("ab a");
            CHECK (s.done());
            s.playFrom (0);
            CHECK (s.lit());
            // From the top again: the first block is the first block.
            s.stop();
            s.settle();
            s.go (0);
            s.follow();
            juce::Thread::sleep (50);
            s.transport().play (false);
            const auto rendered = s.next (live.getNumSamples() / block);
            const auto [best, least] = closest (live, rendered, 24000, 48000);
            std::cout << "  " << (what.isEmpty() ? juce::String ("no delay") : what) << ", " << s.lateness() << " samples late: " << best << " samples apart, " << db (least) << "\n";
            CHECK (what.isEmpty() || s.lateness() > 0);
            CHECK (best == 0 && least < 1.0e-4f && s.otherwise == 0);
            Hosted::setLate (0, 0);
        }
    });

    run ("the part around the playhead comes first, and is in the same place as the whole song", []
    {
        Ear s (60);
        lines (s, { "version.save One", "fader.set Tone -2" });
        s.bind();
        s.go (40.0);
        s.hear ("compare One now");
        s.hear ("compare.match off");
        s.hear ("ab a");
        CHECK (s.ready());
        const bool early = ! s.how().done;
        s.playFrom (40.0);
        CHECK (s.lit());
        s.playFrom (40.0);
        const auto from = s.place();
        const auto part = s.next (200);
        CHECK (s.otherwise == 0);
        CHECK (s.done());
        s.playFrom (40.0);
        CHECK (s.lit());
        s.playFrom (40.0);
        CHECK (s.place() == from);
        const auto whole = s.next (200);
        const auto [shift, apart] = closest (part, whole, 1000, 40000);
        std::cout << "  " << (early ? "ready before the rest" : "the whole song was as fast") << ", " << db (apart) << " apart, " << shift << " samples on\n";
        // Not the first of them: those still make the jump good.
        CHECK (s.otherwise == 0 && shift == 0 && apart < 1.0e-4f && peakOf (part) > 0.2f);
    });

    run ("Hear the difference plays one track, with and without a plugin or a setting", []
    {
        Ear s;
        s.band();
        lines (s, { "insert.set Tone 1 threshold -30" });
        s.bind();
        for (const char* line : { "compare.without Tone 1", "compare.without Tone 1 threshold" })
        {
            s.hear (line);
            s.hear ("ab difference");
            CHECK (s.done());
            s.playFrom (0);
            CHECK (s.lit());
            const auto left = peakOf (s.next (300));
            std::cout << "  " << line << ": " << db (left) << "\n";
            CHECK (left > 0.01f && s.otherwise == 0);
        }
    });

    run ("a render is kept: the same two again are there at once, also after the song was opened again", []
    {
        Ear s;
        lines (s, { "version.save One", "fader.set Tone -2" });
        s.bind();
        const auto took = [&]
        {
            s.hear ("compare One now");
            s.hear ("ab a");
            const auto t0 = nowMs();
            int most = 0;
            CHECK (waitFor ([&] { s.follow(); most = juce::jmax (most, s.renders.getNumRenders()); return s.how().done; }));
            const auto ms = nowMs() - t0;
            s.hear ("compare.close");
            return std::make_pair (ms, most);
        };
        const auto first = took(), second = took();
        s.again();
        const auto third = took();
        std::cout << "  " << first.first << " ms, then " << second.first << " and " << third.first << "\n";
        CHECK (first.second > 0 && second.second == 0 && third.second == 0);
    });
}

static void whatGoesWrong()
{
    run ("sounds and plugins that aren't there are said for the side they're missing in", []
    {
        Ear s;
        s.run ("version.save Whole");
        lines (s, { "track.add audio Gone", "clip.add Gone quiet 0s 2s", "insert.add Tone Stripline" });
        s.own = [&s] (const juce::String& id) { return id.startsWith (s.toneId) ? s.tone.getFile() : juce::File(); };
        s.bind();
        s.hear ("compare Whole now");
        s.hear ("ab b");
        CHECK (s.done());
        const auto m = s.how().missing;
        CHECK (m[0] == 0 && m[1] == 0 && m[2] == 1 && m[3] == 1);
        s.playFrom (0);
        CHECK (s.lit() && peakOf (s.next (50)) > 0.1f);
    });

    run ("silence, an empty song and one far shorter than the other are compared like any", []
    {
        Ear s;
        lines (s, { "version.save Long", "clip.delete Tone#1", "version.save Empty", "clip.add Tone quiet 0s 1s", "version.save Silent", "clip.delete Tone#1", "clip.add Tone tone 0s 1s" });
        s.bind();
        for (const char* pair : { "Long now", "Empty now", "Silent now", "Empty Silent" })
        {
            s.hear ("compare " + juce::String (pair));
            for (const char* side : { "ab a", "ab b", "ab difference" })
            {
                s.hear (side);
                CHECK (s.done());
                s.playFrom (0);
                CHECK (s.lit());
                // On past the end of the short one.
                const auto b = s.next (300);
                CHECK (s.otherwise == 0 && peakOf (b) <= 0.51f);
            }
        }
        // B is a second long: silence after it, not the song.
        s.hear ("compare Long now");
        s.hear ("ab b");
        CHECK (s.done());
        s.playFrom (1.5);
        CHECK (s.lit() && peakOf (s.next (50)) == 0.0f);
    });

    run ("another song, or none compared any more, and it's the song that's heard", []
    {
        Ear s;
        lines (s, { "version.save One", "fader.set Tone -60" });
        s.bind();
        s.play (false);
        s.hear ("compare One now");
        s.hear ("ab a");
        CHECK (s.done());
        s.playFrom (0);
        CHECK (s.lit() && peakOf (s.next (50)) > 0.1f);
        s.hear ("compare.close");
        s.sound (4);
        CHECK (! s.how().lit || s.how().said.empty());
        CHECK (peakOf (s.next (50)) < 0.01f);
        // Given up in the middle of a render, too, and the answer's at once.
        s.run ("fader.set Tone -50");
        s.hear ("compare One now");
        s.hear ("ab b");
        s.follow();
        s.follow();
        const auto t0 = nowMs();
        s.deck.stop_hearing();
        s.follow();
        CHECK (waitFor ([&] { s.follow(); return s.renders.getNumRenders() == 0; }));
        CHECK (nowMs() - t0 < 200.0 * perfSlack());
    });

    run ("whatever is done to the song, the playhead and the sides meanwhile, what's heard stays sound", []
    {
        const auto seed = fromEnvironment ("BL_FUZZ_SEED", 1);
        const auto turns = fromEnvironment ("BL_FUZZ_HEARING", 400);
        juce::Random random (seed);
        Ear s (14, std::make_unique<OneThread>());
        s.band();
        lines (s, { "insert.add Tone limiter", "version.save One", "fader.set N1 3", "version.save Two" });
        s.bind();
        s.play (false);
        s.hear ("compare One now");
        s.hear ("ab a");
        CHECK (s.done());
        const auto pick = [&random] (std::initializer_list<const char*> all) { return juce::String (all.begin()[random.nextInt ((int) all.size())]); };
        float most = 0;
        int heard = 0, made = 0;
        bl::rt::setAssertOnViolation (false);
        juce::MidiBuffer midi;
        for (int i = 0; i < turns; ++i)
        {
            const auto what = random.nextInt (60);
            if (what < 30)
                s.hear (pick ({ "ab a", "ab b", "ab difference", "ab", "ab off", "compare.match" }));
            else if (what < 40)
                s.go (random.nextDouble() * 20.0);
            else if (what < 45)
                s.transport().isPlaying() ? s.stop() : s.transport().play (false);
            else if (what == 45)
            {
                s.hear (pick ({ "compare One now", "compare Two One", "compare now Two", "compare.without Tone 1", "compare.close", "compare One Two" }));
                s.hear (pick ({ "ab a", "ab b", "ab difference" }));
            }
            else if (what == 46)
            {
                s.run (pick ({ "fader.set N1 -4", "fader.set Tone -12", "mute N2", "clip.move N3#1 1s", "insert.bypass N1 1", "undo" }));
                s.apply();
                s.hear ("compare One now");
            }
            else if (what < 50)
                s.cycle = s.cycle < 0 ? (int64_t) (random.nextDouble() * 12.0 * rate) : -1;
            for (int k = random.nextInt (24); --k >= 0;)
            {
                s.follow();
                s.buf.clear();
                {
                    const auto was = bl::rt::getViolationCount();
                    {
                        bl::rt::ScopedNoAlloc guard;
                        s.io().processBlock (s.buf, midi);
                    }
                    made += (int) (bl::rt::getViolationCount() - was);
                }
                for (int c = 0; c < 2; ++c)
                    for (int n = 0; n < block; ++n)
                    {
                        const auto x = s.buf.getSample (c, n);
                        if (! std::isfinite (x))
                            CHECK (false);
                        most = juce::jmax (most, std::abs (x));
                    }
                heard += s.how().lit ? 1 : 0;
                juce::MessageManager::getInstance()->runDispatchLoopUntil (1);
            }
        }
        bl::rt::setAssertOnViolation (true);
        std::cout << "  seed " << seed << ", " << turns << " turns: a side heard in " << heard << " blocks, peak " << db (most) << ", " << made << " allocations\n";
        CHECK (most < 2.0f && made == 0 && heard > 0);
        // And then it's still in order.
        s.cycle = -1;
        s.hear ("compare One now");
        s.hear ("ab a");
        CHECK (s.done());
        s.playFrom (0);
        CHECK (s.lit());
    });
}

/** Sixteen tracks, half of them with sound, two plugins each. */
static void sixteen (Ear& s)
{
    s.others (8, 8);
    for (int t = 9; t <= 15; ++t)
    {
        const auto name = "S" + juce::String (t);
        s.run ("track.add audio " + name);
        s.run ("clip.add " + name + " tone 0s 60s");
        s.run ("insert.add " + name + " compressor");
        s.run ("insert.add " + name + " eq");
        s.run ("fader.set " + name + " -20");
    }
    lines (s, { "version.save Before", "fader.set S9 -10", "insert.set S10 1 threshold -30" });
}

static void howFast()
{
    run ("budget: ten seconds around the playhead are ready in 3 s on 16 tracks", []
    {
        for (const double at : { 0.0, 45.0 })
        {
            Ear s (60);
            sixteen (s);
            s.bind();
            s.go (at);
            s.hear ("compare Before now");
            const auto t0 = nowMs();
            s.hear ("ab a");
            CHECK (s.ready());
            const auto ready = nowMs() - t0;
            CHECK (s.done());
            std::cout << "  at " << at << " s: " << ready << " ms, all of the minute " << (nowMs() - t0) << " ms (budget " << 3000.0 * perfSlack() << ")\n";
            CHECK (ready < 3000.0 * perfSlack());
        }
    });

    run ("budget: the song plays on without a gap while both sides are rendered", []
    {
        Ear s (60);
        sixteen (s);
        s.bind();
        s.play (false);
        const auto each = 1000.0 * block / rate;
        juce::MidiBuffer midi;
        enum What { nothingElse, counting, rendering };
        const auto late = [&] (What beside)
        {
            std::atomic<bool> over { false };
            std::vector<std::thread> others;
            if (beside == rendering)
            {
                s.hear ("compare Before now");
                s.hear ("ab a");
            }
            // As much work as the renders, and nothing of ours in it: what's
            // late beside this is the machine's doing.
            for (int i = 0; beside == counting && i < 2; ++i)
                others.emplace_back ([&]
                {
                    bl::SongRender::letOthersFirst();
                    volatile double x = 1;
                    while (! over)
                        x = x * 1.0000001 + 0.1;
                });
            s.playFrom (0);
            std::vector<double> took;
            int gaps = 0;
            auto& cache = s.engine.getAudioFileManager().cache;
            (void) cache.hasCacheMissed (true);
            // The device's own thread, a block every 5.3 ms.
            std::thread device ([&]
            {
                juce::AudioBuffer<float> b (2, block);
                auto next = nowMs();
                for (int i = 0; i < 560; ++i, next += each)
                {
                    while (nowMs() < next)
                        juce::Thread::sleep (1);
                    const auto t0 = nowMs();
                    b.clear();
                    s.io().processBlock (b, midi);
                    took.push_back (nowMs() - t0);
                    gaps += i > 8 && cache.hasCacheMissed (true) ? 1 : 0;
                }
                over = true;
            });
            while (! over)
            {
                s.follow();
                juce::MessageManager::getInstance()->runDispatchLoopUntil (4);
            }
            device.join();
            for (auto& t : others)
                t.join();
            const auto longer = [&] (double limit) { return (int) std::count_if (took.begin(), took.end(), [&] (double ms) { return ms > limit; }); };
            const auto missed = longer (each), slow = longer (each / 2 * perfSlack());
            std::sort (took.begin(), took.end());
            std::cout << "  " << (beside == rendering ? "rendering" : beside == counting ? "beside two threads that only count" : "by itself") << ": a block takes " << took[took.size() / 2]
                      << " ms, the worst " << took.back() << "; " << slow << " of " << took.size() << " over " << each / 2 * perfSlack() << " ms, " << missed << " too late, " << gaps << " with a file read too late\n";
            return std::make_pair (slow, gaps);
        };
        late (nothingElse);
        // A CI machine that's lent out for a moment is late once, and not in
        // the same second for both: what our renders do wrong, they do again.
        bool kept = false;
        for (int i = 0; i < 3 && ! kept; ++i)
        {
            const auto usual = late (counting), meanwhile = late (rendering);
            kept = meanwhile.first <= 2 * usual.first + 10 && meanwhile.second <= usual.second + 2;
        }
        CHECK (kept);
    });
}

void hearingTests()
{
    theExitTest();
    inStep();
    whatGoesWrong();
    howFast();
}
