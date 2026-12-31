// Recording takes, the cycle and punches (M6 piece 5), all the way round:
// what the engine plays goes back into its input, so what a take holds at a
// place in the song has to be what the song plays there, to the sample.
// SPDX-License-Identifier: GPL-3.0-or-later
#include <tracktion_graph/tracktion_graph.h>
#include "Stage.h"

#include <random>
#if JUCE_LINUX || JUCE_MAC
 #include <csignal>
 #include <sys/resource.h>
#endif

namespace
{
/** The guide track says where in the song each sample is. It rises all the
    way, so a missing or repeated sample shows, and is never silent. */
constexpr int period = 16381;
constexpr float scale = 1.0f / 32768.0f;
/** SeamPlugin lets go of a jump over five milliseconds. */
constexpr int smoothing = 244;
float codeAt (int64_t place)  { return (float) (place % period + 1) * scale; }
int placeOf (float x)         { return juce::roundToInt (x / scale) - 1; }

struct Part { int64_t start = 0, length = 0, offset = 0; juce::File file; };
struct TakeSeen { juce::String name; std::vector<Part> parts; };

using Sound = float (*) (int64_t);
constexpr double turnOf = 2.0 * juce::MathConstants<double>::pi;
/** A tone that fits any cycle of whole hundreds of samples. */
float toneAt (int64_t i)  { return 0.25f * (float) std::sin (turnOf * (double) (i % 100) / 100.0); }
/** A hit on the second second, out of silence. */
float hitAt (int64_t i)
{
    i -= 48000;
    return i < 0 || i > 6000 ? 0.0f : 0.8f * (float) (std::exp (-(double) i / 700.0) * std::cos (turnOf * (double) i / 61.0));
}

/** What a song is made of here. */
struct With
{
    int tracks = 1;
    Sound sound = codeAt;
    int size = block; // of the device's blocks
    bool guarded = false; // count what the audio thread allocates
    int inputs = 2; // of the device; with more, each track has one of its own
};

/** A song in a folder whose output is its input, with a device that runs by
    itself, some times faster than a real one. */
struct Loop : Stage
{
    /** What goes round comes back this much later, and a block. */
    static constexpr int cable = 100;
    const With with;
    juce::File dir = juce::File::createTempFile ("taking");
    std::unique_ptr<bl::Recorder> rec;
    std::unique_ptr<bl::Transport> transport;
    std::vector<juce::String> said;
    juce::String lost;
    /** What came out, and how much of it there is so far, for any thread. */
    std::vector<float> out;
    std::atomic<size_t> kept { 0 };
    std::atomic<bool> keep { false }, running { true };
    std::atomic<int> pauseUs { 700 }, allocated { 0 };
    /** When it isn't 0, every input has this instead of what goes round. */
    std::atomic<float> hum { 0.0f };
    /** Samples kept that weren't the same on the left and the right. */
    std::atomic<int> lopsided { 0 };
    std::thread device;

    /** Every input has the same sound a little higher, so that each has its
        own and silence stays silent. */
    static float onInput (int input, float x)  { return x == 0.0f || input < 2 ? x : x + (float) input / 64.0f; }

    explicit Loop (With w = {}) : Stage (w.guarded ? std::make_unique<OneThread>() : std::make_unique<HeadlessBehaviour>()), with (w)
    {
        if (with.inputs != 2)
        {
            te::HostedAudioDeviceInterface::Parameters p;
            p.sampleRate = rate;
            p.blockSize = with.size;
            p.inputChannels = with.inputs;
            io().initialise (p);
            io().prepareToPlay (rate, with.size);
            engine.getDeviceManager().dispatchPendingUpdates();
        }
        else if (with.size != block)
            io().prepareToPlay (rate, with.size);
        song = bl::project_create_at (bl::toRust (dir.getFullPathName()), "Taking");
        for (const char* l : { "click off", "countin 0", "track.add audio Guide" })
            run (l);
        static std::map<Sound, juce::TemporaryFile> files;
        const auto code = files.try_emplace (with.sound, ".wav").first->second.getFile();
        if (! code.existsAsFile())
        {
            juce::WavAudioFormat wav;
            std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (code), rate, 1, 24, {}, 0));
            juce::AudioBuffer<float> a (1, (int) rate * 60);
            for (int i = 0; i < a.getNumSamples(); ++i)
                a.setSample (0, i, with.sound (i));
            w->writeFromAudioSampleBuffer (a, 0, a.getNumSamples());
        }
        song->import_audio (song->nodes()[(size_t) nodeIndex (*song, "Guide")].id, bl::toRust (code.getFullPathName()), 0);
        for (int i = 1; i <= with.tracks; ++i)
        {
            const auto n = "Vox" + juce::String (i);
            run ("track.add audio " + n);
            run ("mute " + n); // or what's heard would go round again
            run ("arm " + n);
            if (with.inputs > 2)
                run ("track.input " + n + " " + juce::String ((i - 1) % with.inputs + 1));
        }
        auto& dm = engine.getDeviceManager();
        for (auto* in : dm.getWaveInputDevices())
        {
            in->setEnabled (true);
            in->setRecordAdjustmentMs (1000.0 * (with.size + cable) / rate);
        }
        dm.dispatchPendingUpdates();
        rebuild();
        settle();
        rec = std::make_unique<bl::Recorder> (*edit, *binder);
        transport = std::make_unique<bl::Transport> (*edit, *rec);
        rec->onRecorded = [this] (rust::Box<bl::Capture> c)
        {
            try
            {
                // Nothing punched in while it listened: nothing to say.
                if (const auto s = bl::toJuce (song->add_capture (std::move (c))); s.isNotEmpty())
                    said.push_back (s);
            }
            catch (const std::exception& e) { said.push_back ("refused: " + juce::String (e.what())); }
        };
        transport->onLost = [this] (const juce::String& why) { lost = why; };
        out.reserve ((size_t) rate * 120);
        device = std::thread ([this] { turn(); });
        // The guide's file is open once it has been heard.
        for (int i = 0; i < 100 && ! hears(); ++i) {}
        CHECK (transport->moveTo (0, rate).isEmpty());
        wait (40);
        rest();
    }

    ~Loop()
    {
        transport->stop();
        rec->flush();
        halt();
        transport = nullptr;
        rec = nullptr;
        for (auto* in : engine.getDeviceManager().getWaveInputDevices())
            in->setRecordAdjustmentMs (0.0);
        song->close_session();
        dir.deleteRecursively();
    }

    void halt()
    {
        running = false;
        if (device.joinable())
            device.join();
    }

    bl::EditBinder::AssetResolver sounds()
    {
        return [this] (const juce::String& id) { return juce::File (bl::toJuce (song->playable_path (bl::toRust (id)))); };
    }
    void rebuild()  { binder->rebuild (*song, sounds()); }
    /** As the app does when the song has changed. */
    void change (const juce::String& line)
    {
        if (line == "undo")
            CHECK (song->undo());
        else
            run (line);
        rec->followMonitors (*song);
        bring();
    }
    void bring()    { binder->apply (*song, sounds(), rec->getRecordingNodes()); settle(); }

    /** The device's own thread. */
    void turn()
    {
        const int n = with.size;
        juce::AudioBuffer<float> b (juce::jmax (2, with.inputs), n);
        std::vector<float> wire ((size_t) (n + cable), 0.0f); // the last ones out
        juce::MidiBuffer midi;
        while (running)
        {
            for (int i = 0; i < n; ++i)
                for (int c = 0; c < b.getNumChannels(); ++c)
                    b.setSample (c, i, hum != 0.0f ? hum.load() : onInput (c, wire[(size_t) i]));
            if (with.guarded)
            {
                const auto before = bl::rt::getViolationCount();
                {
                    bl::rt::ScopedNoAlloc guard;
                    io().processBlock (b, midi);
                }
                allocated += (int) (bl::rt::getViolationCount() - before);
            }
            else
                io().processBlock (b, midi);
            std::copy (wire.begin() + n, wire.end(), wire.begin());
            std::copy_n (b.getReadPointer (0), n, wire.end() - n);
            if (keep)
                for (int i = 0; i < n; ++i)
                    lopsided += b.getSample (0, i) != b.getSample (1, i) ? 1 : 0;
            if (keep && out.size() + (size_t) n <= out.capacity())
            {
                out.insert (out.end(), b.getReadPointer (0), b.getReadPointer (0) + n);
                kept = out.size();
            }
            const int us = pauseUs;
            std::this_thread::sleep_for (std::chrono::microseconds (us));
        }
    }

    bool hears()
    {
        out.clear();
        keep = true;
        CHECK (play().isEmpty());
        wait (30);
        transport->stop();
        keep = false;
        wait (10);
        rest();
        return std::any_of (out.begin(), out.end(), [] (float x) { return x != 0.0f; });
    }

    rust::Vec<rust::String> onto() const  { return song->record_onto ("", {}).nodes; }
    juce::String play()    { return transport->play (*song, onto()); }
    juce::String record()  { return transport->record (*song, onto()); }
    bl::Transport::State poll()  { return transport->poll (rate); }
    void wait (int ms)
    {
        for (const auto until = nowMs() + ms; nowMs() < until;)
        {
            juce::MessageManager::getInstance()->runDispatchLoopUntil (2);
            poll();
        }
    }
    /** Until this is so. It gives up after a while without a block from the
        device, or after a minute: how fast the blocks come is up to the
        machine (a CI Mac's sleeps are ten times as long as asked for). */
    bool until (const std::function<bool()>& so)
    {
        const auto from = nowMs();
        auto heard = from, last = 0.0;
        while (nowMs() - heard < 10000.0 && nowMs() - from < 60000.0)
        {
            if (so())
                return true;
            if (const auto now = engine.getDeviceManager().getCurrentStreamTime(); now != last)
            {
                last = now;
                heard = nowMs();
            }
            wait (2);
        }
        return false;
    }
    /** The device's blocks from now on. */
    bool heardFor (double seconds)
    {
        const auto from = engine.getDeviceManager().getCurrentStreamTime();
        return until ([&] { return engine.getDeviceManager().getCurrentStreamTime() - from >= seconds; });
    }
    /** Until the device has been silent for a few blocks: on a busy machine
        the fade of a stop can come long after it. */
    void rest()  { CHECK (heardFor (4.0 * with.size / rate)); }
    void stop()
    {
        transport->stop();
        rec->flush();
    }

    /** The track's takes, oldest first, from the song as it's written. */
    std::vector<TakeSeen> takes (const juce::String& track) const
    {
        const auto all = bl::toJuce (song->snapshot_json());
        std::vector<TakeSeen> found;
        // The track's own part of it: up to the next track.
        const auto own = all.fromFirstOccurrenceOf ("name: \"" + track + "\"", false, false);
        auto rest = own.substring (0, own.indexOf ("NodeSnapshot {") < 0 ? own.length() : own.indexOf ("NodeSnapshot {"));
        const auto number = [] (const juce::String& s, const char* what)
        {
            return s.fromFirstOccurrenceOf (juce::String ("\n") + what, false, false).trimStart().getLargeIntValue();
        };
        while (rest.contains (" Take {"))
        {
            rest = rest.fromFirstOccurrenceOf (" Take {", false, false);
            auto mine = rest.contains (" Take {") ? rest.upToFirstOccurrenceOf (" Take {", false, false) : rest;
            TakeSeen t { mine.fromFirstOccurrenceOf ("name: \"", false, false).upToFirstOccurrenceOf ("\"", false, false), {} };
            while (mine.contains (" Clip {"))
            {
                mine = mine.fromFirstOccurrenceOf (" Clip {", false, false);
                auto clip = juce::String ("\n");
                for (const auto& l : juce::StringArray::fromLines (mine.upToFirstOccurrenceOf (" Clip {", false, false)))
                    clip << l.trim() << "\n";
                t.parts.push_back ({ number (clip, "start:"), number (clip, "length:"), number (clip, "offset:"),
                                    juce::File (bl::toJuce (song->playable_path (bl::toRust (clip.fromFirstOccurrenceOf ("\nasset: \"", false, false).upToFirstOccurrenceOf ("\"", false, false))))) });
            }
            found.push_back (t);
        }
        return found;
    }

    /** A recording, as it is on the disk: one channel of it, which heard
        this input. */
    static juce::AudioBuffer<float> read (const juce::File& f, int input = 0, int channel = 0, int channels = 1)
    {
        juce::WavAudioFormat wav;
        std::unique_ptr<juce::AudioFormatReader> r (f.existsAsFile() ? wav.createReaderFor (f.createInputStream().release(), true) : nullptr);
        CHECK (r != nullptr);
        juce::AudioBuffer<float> a (channels, r != nullptr ? (int) r->lengthInSamples : 0), one (1, a.getNumSamples());
        one.clear();
        if (r == nullptr)
            return one;
        CHECK ((int) r->numChannels == channels);
        r->read (a.getArrayOfWritePointers(), channels, 0, a.getNumSamples());
        const float higher = onInput (input, 1.0f) - 1.0f;
        for (int i = 0; i < a.getNumSamples(); ++i)
            if (const auto x = a.getSample (channel, i); x != 0.0f)
                one.setSample (0, i, x - higher);
        return one;
    }

    /** How many samples of this part aren't what the song plays there. The
        first ones after a jump to one of `landings`, and the last two before
        one, are smoothed by the engine and count only as that. */
    static int wrong (const juce::AudioBuffer<float>& a, const Part& p, int* smoothed = nullptr, const std::vector<int64_t>& landings = {}, bool jumpsAfter = false)
    {
        int bad = 0, soft = 0;
        for (int64_t i = 0; i < p.length; ++i)
        {
            const auto at = p.offset + i;
            const bool fine = at >= 0 && at < a.getNumSamples()
                                && std::abs (a.getSample (0, (int) at) - codeAt (p.start + i)) < 0.5f * scale;
            const auto place = p.start + i;
            const bool jumped = std::any_of (landings.begin(), landings.end(), [&] (int64_t l) { return place >= l && place < l + smoothing; });
            if (! fine && (jumped || (jumpsAfter && i >= p.length - 2)))
                ++soft;
            else if (! fine)
                ++bad;
        }
        if (smoothed != nullptr)
            *smoothed += soft;
        if (bad > 0)
        {
            // What it is there instead, for the first few.
            std::cerr << "  from " << p.start << ", " << p.length << " long, at " << p.offset << " of " << a.getNumSamples() << ":";
            int shown = 0;
            for (int64_t i = 0; i < p.length && shown < 6; ++i)
                if (const auto at = p.offset + i; at < 0 || at >= a.getNumSamples() || std::abs (a.getSample (0, (int) at) - codeAt (p.start + i)) >= 0.5f * scale)
                {
                    std::cerr << " +" << i << " " << (at < 0 || at >= a.getNumSamples() ? -1.0f : a.getSample (0, (int) at) / scale - 1.0f) << " for " << (p.start + i) % period;
                    ++shown;
                }
            std::cerr << "\n";
        }
        return bad;
    }
};
} // namespace

static void eightPasses()
{
    run ("eight times round the cycle give eight takes that line up to the sample, and the cycle has no gap", []
    {
        Loop s;
        // Neither end is on a beat, or on a block.
        s.run ("cycle.set --from 1.5s --to 2.73s");
        auto& cache = s.engine.getAudioFileManager().cache;
        s.bring();
        const int64_t from = 72000, to = 131040;
        s.out.clear();
        (void) cache.hasCacheMissed (true);
        s.keep = true;
        CHECK (s.record().isEmpty());
        CHECK (s.rec->isRecording() && s.poll().recording);
        // Eight whole ones and a bit of the ninth.
        CHECK (s.heardFor (8.4 * (double) (to - from) / rate));
        const size_t asked = s.kept;
        s.pauseUs = 0; // as on a slow machine, blocks pass while it stops
        s.stop();
        s.keep = false;
        const bool late = cache.hasCacheMissed (true);
        CHECK (s.said.size() == 1);
        for (const auto& x : s.said)
            std::cout << "  " << x << "\n";
        const auto takes = s.takes ("Vox1");
        CHECK (takes.size() == 9); // the ninth, cut by Stop, is kept too
        const auto file = Loop::read (takes.empty() || takes[0].parts.empty() ? juce::File() : takes[0].parts[0].file);
        int off = 0, whole = 0, soft = 0;
        for (const auto& t : takes)
        {
            CHECK (t.parts.size() == 1);
            for (const auto& p : t.parts)
            {
                CHECK (p.start == from);
                whole += p.length == to - from;
                off += Loop::wrong (file, p, &soft, { from });
            }
        }
        std::cout << "  " << takes.size() << " takes, " << whole << " whole, " << off << " samples off, " << soft << " smoothed at the seam\n";
        CHECK (whole == 8);
        CHECK (off == 0);
        // One of the whole ones plays.
        const auto clips = s.song->clips();
        CHECK (std::count_if (clips.begin(), clips.end(), [&] (const auto& c) { return c.start == from && c.length == to - from; }) == 1);

        // And what was heard: straight on, but at the cycle's end.
        int gaps = 0, rounds = 0, near = 1000;
        size_t i = 0;
        while (i < s.out.size() && s.out[i] == 0.0f)
            ++i;
        // Up to where Stop was asked for. After that it fades, and the block
        // before that can be smoothed too: a stop tells the play head twice,
        // and any number of blocks can pass between the two.
        for (++i; i < asked; ++i, ++near)
        {
            const int a = placeOf (s.out[i - 1]), b = placeOf (s.out[i]);
            if (b == (a + 1) % period)
                continue;
            if (a == (int) ((to - 1) % period))
            {
                ++rounds;
                near = 0;
            }
            else if (near > smoothing && ++gaps < 12)
                std::cerr << "  a gap, " << near << " after the seam: " << a << " then " << b << ", " << asked - i << " before Stop\n";
        }
        std::cout << "  heard: " << rounds << " times round, " << gaps << " gaps" << (late ? ", a file read too late" : "") << "\n";
        CHECK (rounds >= 8 && gaps == 0);
    });
}

static void theSeam()
{
    run ("a tone that fits the cycle goes on through its end, and a hit on its first beat keeps its attack", []
    {
        for (const bool hit : { false, true })
        {
            Loop s ({ 1, hit ? hitAt : toneAt });
            s.run ("cycle.set --from 1s --to 1.5s");
            s.bring();
            CHECK (s.transport->moveTo (48000, rate).isEmpty());
            s.wait (20);
            s.out.clear();
            s.keep = true;
            CHECK (s.play().isEmpty());
            CHECK (s.heardFor (3.2));
            s.keep = false;
            s.stop();
            // From the second time round: the first comes out of a stop.
            size_t from = 0;
            while (from < s.out.size() && s.out[from] == 0.0f)
                ++from;
            // A start that isn't on the cycle's first block fades in from
            // nothing (Tracktion), and the hit's first sample is gone. The
            // second time round has all of it, after silence.
            if (hit)
            {
                auto second = from + 12000;
                while (second < s.out.size() && s.out[second] == 0.0f)
                    ++second;
                CHECK (second == from + 24000 || second == from + 23999);
                from = second - 24000;
            }
            float worst = 0.0f;
            size_t where = 0;
            // The first sample of a tone is nothing: what's heard is its second.
            const auto first = from;
            for (size_t i = first + 12000; i < first + 24000 * 5 && i < s.out.size(); ++i)
            {
                const auto want = s.with.sound (48000 + (int64_t) ((i - first + (hit ? 0 : 1)) % 24000));
                if (const auto d = std::abs (s.out[i] - want); d > worst)
                {
                    worst = d;
                    where = (i - first) % 24000;
                }
            }
            std::cout << "  " << (hit ? "a hit" : "a tone") << " is off by " << juce::Decibels::gainToDecibels (worst) << " dB at most, " << where << " into the cycle\n";
            CHECK (s.out.size() > first + 24000 * 5);
            CHECK (worst < 0.01f);
        }
    });
}

/** A song's folder as a crash would leave it. Windows lets nobody read a
    locked file, so the session's lock is put there anew. */
static bool copyAsLeft (const juce::File& from, const juce::File& to)
{
    bool ok = to.createDirectory();
    for (const auto& f : from.findChildFiles (juce::File::findFiles, true))
    {
        const auto there = to.getChildFile (f.getRelativePathFrom (from));
        ok = there.getParentDirectory().createDirectory() && ok;
        ok = (f.getFileName() == ".session.lock" ? there.replaceWithText ("pid 0\n") : f.copyFileTo (there)) && ok;
    }
    return ok;
}

/** Tracktion lets go of parts of a file it hasn't read for a while, and is
    silent until it has one back. */
static void theFarSeam()
{
    run ("a long cycle goes back to a place last heard long ago without a gap", []
    {
        Loop s;
        s.run ("cycle.set --from 1s --to 41s");
        s.bring();
        CHECK (s.transport->moveTo (48000, rate).isEmpty());
        CHECK (s.play().isEmpty());
        s.heardFor (0.5);
        for (int round = 0; round < 2; ++round)
        {
            // Over the middle in a jump (playing it takes as long as the
            // system's shortest sleep makes it), and at a real device's pace
            // where it goes round.
            s.pauseUs = 5000;
            CHECK (s.transport->moveTo (39 * 48000, rate).isEmpty());
            CHECK (s.until ([&] { const auto at = s.poll().position; return at > 39 * 48000 + 24000 && at < 41 * 48000; }));
            s.out.clear();
            s.keep = true;
            CHECK (s.until ([&] { return s.poll().position < 20 * 48000; }));
            s.heardFor (0.5);
            s.keep = false;
            s.wait (20);
            const auto silent = std::count (s.out.begin(), s.out.end(), 0.0f);
            std::cout << "  " << s.out.size() << " samples round the seam, " << silent << " of them silent\n";
            CHECK (silent == 0);
        }
    });
}

static void punched()
{
    run ("a punch by hand has every sample from the key down to the key up", []
    {
        Loop s;
        CHECK (s.play().isEmpty());
        CHECK (s.heardFor (1.0));
        CHECK (! s.rec->isRecording());
        const auto before = s.poll().position;
        CHECK (s.record().isEmpty());
        const auto after = s.poll().position;
        CHECK (s.poll().recording && s.poll().byHand && s.poll().playing);
        CHECK (s.heardFor (1.5));
        const auto outBefore = s.poll().position;
        CHECK (s.record().isEmpty()); // R again: out, and the song plays on
        const auto outAfter = s.poll().position;
        CHECK (! s.poll().recording && s.poll().playing);
        CHECK (s.until ([&] { return ! s.said.empty(); }));
        CHECK (s.poll().playing);
        s.stop();
        CHECK (s.said.size() == 1);
        const auto takes = s.takes ("Vox1");
        CHECK (takes.size() == 1 && takes[0].parts.size() == 1);
        if (takes.size() == 1 && takes[0].parts.size() == 1)
        {
            const auto p = takes[0].parts[0];
            std::cout << "  in at " << p.start << " (key between " << before << " and " << after << "), out at " << p.start + p.length
                      << " (" << outBefore << " and " << outAfter << ")\n";
            const auto file = Loop::read (p.file);
            CHECK (Loop::wrong (file, p) == 0);
            // To the block the key came in, and no later than it.
            CHECK (p.start >= before - 2 * block && p.start <= after + 2 * block);
            CHECK (p.start + p.length >= outBefore - 2 * block && p.start + p.length <= outAfter + 2 * block);
            // The rest is there to be pulled open, before it and after.
            CHECK (p.offset > (int64_t) (0.9 * rate));
            CHECK (Loop::wrong (file, { p.start - p.offset + 64, p.offset - 64, 64, {} }) == 0);
        }
    });

    run ("the punch range records from its first sample to its last, then plays on or stops after the post-roll", []
    {
        for (const bool roll : { false, true })
        {
            Loop s;
            s.run ("punch.set --from 1.01s --to 1.9s");
            if (roll)
                s.run ("postroll 1");
            s.bring();
            CHECK (s.record().isEmpty());
            CHECK (s.until ([&] { return ! s.poll().recording; }));
            const auto now = s.poll();
            std::cout << "  over at " << now.position << (now.playing ? ", playing on" : ", stopped") << "\n";
            CHECK (now.playing == ! roll);
            CHECK (now.position >= (roll ? 91200 + 96000 : 91200));
            s.stop();
            const auto takes = s.takes ("Vox1");
            CHECK (takes.size() == 1 && takes[0].parts.size() == 1);
            if (takes.size() == 1 && takes[0].parts.size() == 1)
            {
                const auto p = takes[0].parts[0];
                CHECK (p.start == 48480 && p.length == 91200 - 48480);
                CHECK (Loop::wrong (Loop::read (p.file), p) == 0);
            }
        }
    });

    run ("the punch range inside a cycle gives a take each time round", []
    {
        Loop s;
        for (const char* l : { "cycle.set --from 1s --to 2s", "punch.set --from 1.2s --to 1.61s", "preroll 1" })
            s.run (l);
        s.bring();
        CHECK (s.record().isEmpty());
        CHECK (s.heardFor (1.0 + 4.7)); // a bar's pre-roll is cut to the song's start
        s.stop();
        const auto takes = s.takes ("Vox1");
        std::cout << "  " << takes.size() << " takes\n";
        CHECK (takes.size() == 4 || takes.size() == 5);
        for (size_t i = 0; i < 4 && i < takes.size(); ++i)
        {
            CHECK (takes[i].parts.size() == 1);
            for (const auto& p : takes[i].parts)
            {
                CHECK (p.start == 57600 && p.length == 77280 - 57600);
                CHECK (Loop::wrong (Loop::read (p.file), p) == 0);
            }
        }
    });

    run ("any run of punches, with a cycle or without, misses no sample", []
    {
        std::mt19937 dice (20261222);
        const auto roll = [&] (int a, int b) { return std::uniform_int_distribution<int> (a, b) (dice); };
        for (const bool round : { false, true })
        {
            Loop s;
            s.run (round ? "cycle.set --from 0.5s --to 1.21s" : "cycle.clear");
            s.bring();
            // Where it starts, too: if the file is read late there, Tracktion
            // fades it in, and the take has what was heard.
            std::vector<int64_t> landings { 0, 24000 };
            CHECK (s.play().isEmpty());
            int in = 0;
            for (int i = 0; i < 24; ++i)
            {
                s.wait (roll (0, 4) == 0 ? 0 : roll (1, 90));
                CHECK (s.poll().playing);
                in += s.rec->isPunchedIn() ? 0 : 1;
                CHECK (s.record().isEmpty());
                if (roll (0, 5) == 0)
                {
                    s.wait (roll (0, 20));
                    const int64_t to = roll (0, 20) * 4801;
                    CHECK (s.transport->moveTo (to, rate).isEmpty() != s.rec->isRecording());
                    landings.push_back (to);
                }
            }
            s.stop();
            int parts = 0, off = 0, soft = 0;
            std::map<juce::String, juce::AudioBuffer<float>> files;
            const auto takes = s.takes ("Vox1");
            for (const auto& t : takes)
                for (const auto& p : t.parts)
                {
                    const bool after = std::any_of (takes.begin(), takes.end(), [&] (const auto& u)
                    {
                        return std::any_of (u.parts.begin(), u.parts.end(), [&] (const auto& q) { return q.file == p.file && q.offset == p.offset + p.length; });
                    });
                    auto& file = files[p.file.getFileName()];
                    if (file.getNumSamples() == 0)
                        file = Loop::read (p.file);
                    ++parts;
                    off += Loop::wrong (file, p, &soft, landings, after);
                }
            std::cout << "  " << in << " punches, " << files.size() << " recordings, " << parts << " parts, " << off << " samples off, " << soft << " smoothed\n";
            CHECK ((int) files.size() > in / 2 && off == 0);
        }
    });
}

/** Three blocks that each take three times as long as they last. */
struct Slow : te::InputDeviceInstance::Consumer
{
    int left = 3;
    void acceptInputBuffer (choc::buffer::ChannelArrayView<float>) override
    {
        if (left-- > 0)
            std::this_thread::sleep_for (std::chrono::milliseconds (16));
    }
};

static void theFirstBlock()
{
    run ("a block between 'go here' and 'play' doesn't take the song's first one away", []
    {
        Stage s;
        s.play();
        auto& t = s.edit->getTransport();
        const auto first = [&] (double at, bool between)
        {
            t.stop (false, false);
            s.settle();
            s.sound (8);
            auto* c = s.edit->getCurrentPlaybackContext();
            c->postPosition (te::TimePosition::fromSeconds (at), {});
            if (between)
                s.sound(); // the audio thread, just then
            c->postPlay();
            s.sound();
            const auto place = c->getNodePlayHead()->getPosition();
            std::vector<float> heard (s.buf.getReadPointer (0), s.buf.getReadPointer (0) + block);
            c->getNodePlayHead()->stop();
            return std::pair (place, heard);
        };
        for (const double at : { 0.0, 1.25 })
        {
            const auto plain = first (at, false), raced = first (at, true);
            std::cout << "  from " << at * rate << ": " << plain.first << ", and with a block between " << raced.first << "\n";
            CHECK (plain.first == (int64_t) (at * rate) && raced.first == plain.first);
            float off = 0;
            // Its first few samples still hold some of the place before in
            // Tracktion's reader, unless a block came between.
            for (size_t i = 64; i < plain.second.size(); ++i)
                off = juce::jmax (off, std::abs (plain.second[i] - raced.second[i]));
            CHECK (off < 1.0e-4f);
        }
    });
}

static void hostile()
{
    run ("a cycle shorter than a block is refused in words, and one just longer records round and round", []
    {
        Loop s ({ 1, codeAt, 1024 });
        s.run ("cycle.set --from 1s --to 1.0125s");
        s.bring();
        const auto why = s.record();
        std::cout << "  " << why << "\n";
        CHECK (why.contains ("too short") && ! s.rec->isRecording() && ! s.poll().playing);
        CHECK (s.play().isEmpty()); // plays as if it weren't there
        CHECK (s.heardFor (0.5));
        CHECK (s.poll().position > 0);
        s.stop();

        CHECK (s.transport->moveTo (0, rate).isEmpty());
        s.run ("cycle.set --from 1s --to 1.025s");
        s.bring();
        CHECK (s.record().isEmpty());
        CHECK (s.heardFor (0.8));
        s.stop();
        const auto takes = s.takes ("Vox1");
        int off = 0, soft = 0;
        size_t whole = 0;
        for (const auto& t : takes)
            for (const auto& p : t.parts)
            {
                CHECK (p.start == 48000);
                whole += p.length == 1200;
                off += Loop::wrong (Loop::read (p.file), p, &soft, { 48000 }, true);
            }
        std::cout << "  " << takes.size() << " takes of 1200 samples, " << off << " samples off\n";
        CHECK (whole >= 25 && whole + 1 >= takes.size() && off == 0);
    });

    run ("a tempo change inside the cycle, and one made while recording, keep every pass where it was played", []
    {
        Loop s;
        // Half as fast from bar 1's third beat: 1 s, then 2 s to bar 2.
        for (const char* l : { "clip.follow Guide#1 off", "tempo.add 1.3 60", "cycle.set --from 1.2 --to 2.1", "punch.clear" })
            s.run (l);
        s.bring();
        CHECK (s.record().isEmpty());
        CHECK (s.heardFor (1.0));
        s.run ("song.tempo 90"); // the engine keeps the old one until Stop
        s.bring();
        CHECK (s.rec->isRecording());
        CHECK (s.heardFor (4.5));
        const auto was = s.said.size();
        s.stop();
        CHECK (s.said.size() == was + 1);
        const auto takes = s.takes ("Vox1");
        std::cout << "  " << takes.size() << " takes\n";
        CHECK (takes.size() == 3);
        // From beat 2, which is somewhere else now.
        for (const auto& t : takes)
            for (const auto& p : t.parts)
                CHECK (std::abs (p.start - 32000) <= 1);
        // On the disk each pass is still two and a half seconds of the song.
        if (takes.size() == 3 && ! takes[1].parts.empty())
        {
            const auto file = Loop::read (takes[1].parts[0].file);
            int soft = 0;
            CHECK (Loop::wrong (file, { 24000, 120000, 0, {} }, &soft, { 24000 }) == 0);
            CHECK (Loop::wrong (file, { 24000, 120000, 120000, {} }, &soft, { 24000 }) == 0);
        }
    });

    run ("eight tracks record at 64 samples with nothing allocated on the audio thread", []
    {
        if (! bl::rt::isEnabled())
        {
            std::cout << "  (guard compiled out in this configuration; skipped)\n";
            return;
        }
        bl::rt::setAssertOnViolation (false);
        Loop s ({ 8, codeAt, 64, true, 8 });
        s.pauseUs = 200;
        s.run ("cycle.set --from 0.5s --to 1.1s");
        s.bring();
        s.wait (100);
        s.allocated = 0;
        CHECK (s.play().isEmpty());
        CHECK (s.heardFor (1.0));
        const int playing = s.allocated.exchange (0);
        s.stop();
        s.wait (50);
        CHECK (s.record().isEmpty());
        s.wait (50); // the graph with the inputs in it is made by now
        const int starting = s.allocated.exchange (0);
        CHECK (s.heardFor (2.0));
        const int recording = s.allocated.exchange (0);
        s.stop();
        CHECK (s.said.size() == 1 && s.lost.isEmpty());
        for (const auto& x : s.said)
            std::cout << "  " << x << "\n";
        std::cout << "  allocations: " << playing << " playing and listening, " << starting << " as it starts, " << recording << " recording\n";
        CHECK (recording == 0);
        for (int i = 1; i <= 8; ++i)
        {
            const auto takes = s.takes ("Vox" + juce::String (i));
            CHECK (takes.size() >= 3 && ! takes[0].parts.empty());
            int soft = 0;
            for (const auto& t : takes)
                for (const auto& p : t.parts)
                    CHECK (Loop::wrong (Loop::read (p.file, i - 1), p, &soft, { 24000 }, true) == 0);
        }
    });

    run ("a song that closes before the disk is done still gets its takes", []
    {
        Loop s;
        CHECK (s.record().isEmpty());
        CHECK (s.heardFor (0.5));
        // Straight after the stop nothing is on the disk yet, however fast.
        s.transport->stop();
        s.rec->flush (0);
        CHECK (s.said.size() == 1);
        for (const auto& x : s.said)
            std::cout << "  " << x << "\n";
        CHECK (s.takes ("Vox1").size() == 1);
        s.wait (50);
        CHECK (s.said.size() == 1); // and nothing is left for the next song
    });

    run ("a block that took too long isn't lost from the take", []
    {
        for (const bool muting : { true, false })
        {
            Loop s;
            auto& dm = s.engine.getDeviceManager();
            // As the app sets it, and as Tracktion does by itself.
            dm.setCpuLimitBeforeMuting (muting ? 0.98 : std::numeric_limits<double>::max());
            CHECK (s.record().isEmpty());
            CHECK (s.heardFor (0.5));
            for (auto* in : s.edit->getCurrentPlaybackContext()->getAllInputs())
                if (in->getInputDevice().getDeviceType() == te::InputDevice::waveDevice && in->getInputDevice().isEnabled())
                {
                    Slow slow;
                    in->addConsumer (&slow);
                    CHECK (s.heardFor (0.1));
                    in->removeConsumer (&slow);
                    break;
                }
            CHECK (s.heardFor (0.5));
            s.stop();
            const auto takes = s.takes ("Vox1");
            CHECK (takes.size() == 1 && ! takes[0].parts.empty());
            int off = 0;
            for (const auto& t : takes)
                for (const auto& p : t.parts)
                    off += Loop::wrong (Loop::read (p.file), p, nullptr, { 0 });
            std::cout << "  " << (muting ? "with" : "without") << " Tracktion's mute: " << off << " samples off\n";
            CHECK (muting || off == 0);
        }
    });

   #if JUCE_LINUX || JUCE_MAC
    run ("a disk that fills in the middle of a pass stops the recording in words and keeps what was written", []
    {
        Loop s;
        s.run ("cycle.set --from 0.5s --to 1.1s");
        s.bring();
        // No file may get bigger than this: what a full disk says, for a file.
        rlimit was {};
        getrlimit (RLIMIT_FSIZE, &was);
        const auto old = std::signal (SIGXFSZ, SIG_IGN);
        rlimit small = was;
        small.rlim_cur = 300000; // 2 s at 24 bits
        CHECK (s.record().isEmpty());
        setrlimit (RLIMIT_FSIZE, &small);
        const bool over = s.until ([&] { return s.lost.isNotEmpty(); });
        setrlimit (RLIMIT_FSIZE, &was);
        std::signal (SIGXFSZ, old);
        CHECK (over && ! s.poll().recording && ! s.poll().playing);
        s.stop();
        std::cout << "  " << s.lost << "\n";
        for (const auto& x : s.said)
            std::cout << "  " << x << "\n";
        CHECK (s.lost.contains ("disk is full") && s.said.size() == 1);
        const auto takes = s.takes ("Vox1");
        CHECK (takes.size() == 4); // three whole ones and a part
        int soft = 0;
        for (const auto& t : takes)
            for (const auto& p : t.parts)
                CHECK (Loop::wrong (Loop::read (p.file), p, &soft, { 24000 }, true) == 0);
        // And the next one is as good as ever.
        CHECK (s.record().isEmpty() && s.heardFor (0.7));
        s.stop();
        CHECK (s.said.size() == 2);
    });
   #endif

    run ("closed in the middle of a pass, the recording is offered at the next start and comes back whole", []
    {
        Loop s;
        s.run ("cycle.set --from 0.5s --to 1.1s");
        s.bring();
        s.song->autosave (juce::Time::currentTimeMillis());
        CHECK (s.record().isEmpty());
        CHECK (s.heardFor (1.6));
        s.wait (1100); // sizes are brought up to date once a second
        // What the disk holds this moment is what a crash would leave.
        const auto left = juce::File::createTempFile ("left");
        CHECK (copyAsLeft (s.dir, left));
        s.stop();
        CHECK (s.song->unfinished_recordings().empty());
        {
            auto song = bl::project_open_at (bl::toRust (left.getFullPathName()));
            const auto what = bl::toJuce (song->unfinished_recordings());
            std::cout << "  offered: " << what << "\n";
            CHECK (what.contains ("Vox1"));
            auto mending = song->recover_recordings();
            for (int i = 0; i < 500 && ! mending->is_done(); ++i)
                juce::Thread::sleep (10);
            const auto said = bl::toJuce (song->add_capture (std::move (mending)));
            std::cout << "  " << said << "\n";
            CHECK (said.contains ("take"));
            CHECK (song->unfinished_recordings().empty());
            std::swap (s.song, song);
            const auto takes = s.takes ("Vox1");
            CHECK (takes.size() >= 3);
            int off = 0, soft = 0;
            for (const auto& t : takes)
                for (const auto& p : t.parts)
                    off += Loop::wrong (Loop::read (p.file), p, &soft, { 24000 }, true);
            CHECK (off == 0);
            std::swap (s.song, song);
            song->close_session();
        }
        left.deleteRecursively();
    });

    run ("the input device stopping in the middle keeps what there was", []
    {
        Loop s;
        CHECK (s.record().isEmpty());
        CHECK (s.heardFor (0.5));
        s.halt(); // no block comes any more
        const auto t0 = nowMs();
        s.stop();
        std::cout << "  over in " << juce::roundToInt (nowMs() - t0) << " ms\n";
        CHECK (nowMs() - t0 < 3000);
        const auto takes = s.takes ("Vox1");
        CHECK (takes.size() == 1 && takes[0].parts.size() == 1);
        if (takes.size() == 1 && takes[0].parts.size() == 1)
            CHECK (takes[0].parts[0].length > 12000 && Loop::wrong (Loop::read (takes[0].parts[0].file), takes[0].parts[0], nullptr, { 0 }) == 0);
    });
}

/** Whatever makes the engine's graph again (a new track, a send, the start of
    a recording) must not cost a block. */
static void noHoles()
{
    run ("the engine makes its graph again a thousand times and every block is played", []
    {
        Loop s ({ 1, codeAt, 64 });
        s.pauseUs = 20;
        CHECK (s.play().isEmpty());
        s.wait (50);
        s.out.clear();
        s.keep = true;
        int graphs = 0;
        for (const auto t0 = nowMs(); graphs < 1000 && nowMs() - t0 < 20000.0 && s.out.size() + 48000 < s.out.capacity(); ++graphs)
        {
            s.edit->restartPlayback();
            s.edit->dispatchPendingUpdatesSynchronously();
            juce::MessageManager::getInstance()->runDispatchLoopUntil (1);
        }
        s.keep = false;
        s.wait (20);
        int holes = 0, quiet = 0;
        for (const auto x : s.out)
        {
            quiet = x == 0.0f ? quiet + 1 : 0;
            holes += quiet == 32 ? 1 : 0;
        }
        std::cout << "  " << graphs << " graphs over " << s.out.size() / 64 << " blocks, " << holes << " holes\n";
        CHECK (graphs > 200 && holes == 0);
    });
}

/** What each track records is what came in where it listens. */
static void inputs()
{
    struct Track { const char* input; int first, channels; };
    static constexpr Track tracks[] = { { "3", 2, 1 }, { "1-2", 0, 2 }, { "6", 5, 1 }, { "2-3", 1, 2 }, { "3", 2, 1 }, { "8", 7, 1 } };
    const auto right = [] (Loop& s, const juce::String& name, const Track& t, const std::vector<int64_t>& landings)
    {
        const auto takes = s.takes (name);
        CHECK (! takes.empty());
        int off = 0, soft = 0;
        for (const auto& take : takes)
            for (const auto& p : take.parts)
                for (int c = 0; c < t.channels; ++c)
                    off += Loop::wrong (Loop::read (p.file, t.first + c, c, t.channels), p, &soft, landings, true);
        CHECK (off == 0);
        return (int) takes.size();
    };

    run ("each track records its own input or pair, all lined up to the sample", [&]
    {
        Loop s ({ (int) std::size (tracks), codeAt, 128, false, 8 });
        for (size_t i = 0; i < std::size (tracks); ++i)
            s.run ("track.input Vox" + juce::String (i + 1) + " " + tracks[i].input);
        s.run ("cycle.set --from 1.5s --to 2.31s");
        s.bring();
        CHECK (s.record().isEmpty());
        // In the engine, too, a track is reached by its own input only.
        size_t routed = 0;
        for (auto* in : s.edit->getCurrentPlaybackContext()->getAllInputs())
        {
            const auto name = in->getInputDevice().getName();
            const auto mine = std::count_if (std::begin (tracks), std::end (tracks), [&] (const Track& t) { return bl::inputName (t.first, t.channels) == name; });
            CHECK ((int) mine == in->getTargets().size());
            routed += (size_t) in->getTargets().size();
        }
        CHECK (routed == std::size (tracks));
        CHECK (s.heardFor (0.81 * 3.4));
        s.stop();
        for (size_t i = 0; i < std::size (tracks); ++i)
            CHECK (right (s, "Vox" + juce::String (i + 1), tracks[i], { 72000 }) == 4);
    });

    run ("an input chosen while the song plays is the one a punch records", [&]
    {
        Loop s ({ 1, codeAt, block, false, 8 });
        juce::String last = "Vox1";
        for (const auto& t : tracks)
        {
            CHECK (s.transport->moveTo (0, rate).isEmpty());
            CHECK (s.play().isEmpty());
            CHECK (s.heardFor (0.2));
            const auto name = "X" + juce::String (&t - tracks);
            s.run ("arm " + last + " off");
            s.run ("track.add audio " + name);
            s.run ("mute " + name);
            s.run ("arm " + name);
            last = name;
            s.bring();
            s.run ("track.input " + name + " " + t.input);
            CHECK (s.record().isEmpty());
            CHECK (s.heardFor (0.3));
            CHECK (s.record().isEmpty());
            s.stop();
            CHECK (right (s, name, t, { 0 }) == 1);
        }
    });

    run ("a track with no input, or one the device doesn't have, says so and nothing starts", []
    {
        Loop s ({ 2, codeAt, block, false, 8 });
        for (const char* bad : { "none", "9", "8-9", "256" })
        {
            s.run ("track.input Vox2 " + juce::String (bad));
            for (const bool playing : { false, true })
            {
                if (playing)
                    CHECK (s.play().isEmpty());
                const auto why = s.record();
                if (! playing)
                    std::cout << "  " << why << "\n";
                CHECK (why.contains ("Vox2") && ! s.rec->isRecording());
                s.stop();
            }
        }
        CHECK (s.dir.getChildFile ("Project/Recording").getNumberOfChildFiles (juce::File::findFiles) == 0);
        CHECK (s.said.empty());
        s.run ("track.input Vox2 7-8");
        CHECK (s.record().isEmpty());
        s.stop();
    });

    run ("channels switched off in the audio settings are left out, and the others keep their numbers", []
    {
        struct Partly : juce::AudioIODevice
        {
            Partly() : AudioIODevice ("Partly", "Test") {}
            juce::BigInteger ins, outs;
            static juce::StringArray named (int n)   { juce::StringArray s; for (int i = 0; i < n; ++i) s.add ("x"); return s; }
            juce::StringArray getOutputChannelNames() override   { return named (5); }
            juce::StringArray getInputChannelNames() override    { return named (6); }
            juce::Array<double> getAvailableSampleRates() override { return {}; }
            juce::Array<int> getAvailableBufferSizes() override  { return {}; }
            int getDefaultBufferSize() override                  { return 0; }
            juce::String open (const juce::BigInteger&, const juce::BigInteger&, double, int) override { return {}; }
            void close() override {}
            bool isOpen() override                               { return true; }
            void start (juce::AudioIODeviceCallback*) override {}
            void stop() override {}
            bool isPlaying() override                            { return true; }
            juce::String getLastError() override                 { return {}; }
            int getCurrentBufferSizeSamples() override           { return 64; }
            double getCurrentSampleRate() override               { return rate; }
            int getCurrentBitDepth() override                    { return 24; }
            juce::BigInteger getActiveOutputChannels() const override { return outs; }
            juce::BigInteger getActiveInputChannels() const override  { return ins; }
            int getOutputLatencyInSamples() override             { return 0; }
            int getInputLatencyInSamples() override              { return 0; }
        } device;
        const auto said = [] (const std::vector<te::WaveDeviceDescription>& all)
        {
            juce::String s;
            for (const auto& d : all)
            {
                s << d.name << ":";
                for (const auto& c : d.channels)
                    s << " " << c.indexInDevice;
                s << "; ";
            }
            return s;
        };
        std::vector<te::WaveDeviceDescription> in, out, none;
        for (int c : { 1, 3, 4, 5 })
            device.ins.setBit (c);
        for (int c : { 2, 3, 4 })
            device.outs.setBit (c);
        bl::describeInputs (in, device);
        bl::describeOutputs (out, device);
        std::cout << "  " << said (in) << "\n  " << said (out) << "\n";
        // The numbers after the names: where a block has them.
        CHECK (said (in) == "In 2: 0; In 4: 1; In 4-5: 1 2; In 5: 2; In 5-6: 2 3; In 6: 3; ");
        CHECK (said (out) == "Out 3-4: 0 1; Out 5: 2; ");
        device.ins.clear();
        bl::describeInputs (none, device);
        CHECK (none.empty());
    });

    run ("a mono file plays on both sides, and 32 inputs cost next to nothing", []
    {
        for (const int count : { 2, 32 })
        {
            Loop s ({ 1, codeAt, 64, false, count });
            s.lopsided = 0;
            s.keep = true;
            CHECK (s.play().isEmpty());
            CHECK (s.heardFor (0.5));
            s.keep = false;
            s.wait (10);
            CHECK (std::count_if (s.out.begin(), s.out.end(), [] (float x) { return x != 0.0f; }) > 12000);
            CHECK (s.lopsided == 0);
            s.engine.getDeviceManager().restCPUStatistics();
            CHECK (s.heardFor (2.0));
            const auto cost = s.engine.getDeviceManager().getCPUStatistics();
            s.halt();
            const auto t0 = nowMs(); // as when another device is picked
            s.engine.getDeviceManager().rescanWaveDeviceList();
            s.engine.getDeviceManager().dispatchPendingUpdates();
            std::cout << "  the inputs made again in " << nowMs() - t0 << " ms\n";
            std::cout << "  " << count << " inputs: " << s.engine.getDeviceManager().getWaveInputDevices().size() << " to choose from, "
                      << cost.meanSeconds * 1.0e6 << " us a block\n";
        }
    });
}

/** An input is heard through these many tracks. */
static int openInputs (Loop& s)
{
    int n = 0;
    if (auto* ctx = s.edit->getCurrentPlaybackContext())
        for (auto* in : ctx->getAllInputs())
            n += in->getInputDevice().getDeviceType() == te::InputDevice::waveDevice ? (int) in->getTargets().size() : 0;
    return n;
}

static void monitored()
{
    run ("a track's monitor switch and its stack's decide what's heard, at once, and never what's recorded", []
    {
        Loop s ({ 2 });
        s.hum = 0.25f;
        for (const char* l : { "mute Guide", "mute Vox1 off", "mute Vox2 off", "track.add stack Band", "track.move Vox1 --in Band" })
            s.run (l);
        s.bring();
        CHECK (s.record().isEmpty());
        const auto level = [&]
        {
            s.out.clear();
            s.keep = true;
            CHECK (s.heardFor (0.1));
            s.keep = false;
            s.wait (4);
            return s.out.empty() ? -1.0f : s.out.back();
        };
        CHECK (std::abs (level() - 0.5f) < 0.001f); // both, by default
        for (const auto& [line, heard] : { std::pair { "monitor Vox2 off", 0.25f }, { "monitor Vox1 off", 0.0f }, { "monitor Vox1 on", 0.25f },
                                           { "monitor Band off", 0.0f }, { "monitor Vox2 on", 0.25f }, { "monitor Band on", 0.5f },
                                           { "monitor Band off", 0.25f }, { "undo", 0.5f }, { "monitor Band off", 0.25f }, { "track.move Vox1 --top", 0.5f } })
        {
            s.change (line);
            const auto now = level();
            std::cout << "  " << line << ": " << now << "\n";
            CHECK (std::abs (now - heard) < 0.001f && s.rec->isRecording());
        }
        // The computer's own speakers beside the microphone: nobody, until
        // there are headphones; and none of it is in the take.
        for (const bool hush : { true, false })
        {
            s.rec->hushInputs (hush);
            s.rec->followMonitors (*s.song);
            CHECK (std::abs (level() - (hush ? 0.0f : 0.5f)) < 0.001f && s.rec->isRecording());
        }
        s.stop();
        for (const char* track : { "Vox1", "Vox2" })
        {
            const auto takes = s.takes (track);
            CHECK (takes.size() == 1 && takes[0].parts.size() == 1);
            if (takes.size() != 1 || takes[0].parts.size() != 1)
                continue;
            const auto& p = takes[0].parts[0];
            const auto file = Loop::read (p.file);
            int missing = 0;
            for (int64_t i = 0; i < p.length; ++i)
                missing += std::abs (file.getSample (0, (int) (p.offset + i)) - 0.25f) > 0.0001f ? 1 : 0;
            CHECK (p.length > (int64_t) rate && missing == 0);
        }
    });

    run ("switching it moves nothing in time, on an empty track whose plugin adds delay", []
    {
        for (const bool first : { true, false })
        {
            Loop s;
            s.run ("insert.add Vox1 limiter");
            s.run (juce::String ("monitor Vox1 ") + (first ? "on" : "off"));
            s.bring();
            s.run ("cycle.set --from 1s --to 1.7s");
            CHECK (s.record().isEmpty());
            const auto late = s.edit->getCurrentPlaybackContext()->getLatencySamples();
            CHECK (late > 0);
            std::mt19937 random (7);
            int moved = 0;
            for (int i = 0; i < 40; ++i)
            {
                s.wait ((int) (random() % 30));
                s.change ("monitor Vox1");
                CHECK (openInputs (s) == ((i % 2 == 0) == first ? 0 : 1));
                s.settle();
                moved += s.edit->getCurrentPlaybackContext()->getLatencySamples() != late ? 1 : 0;
            }
            CHECK (s.heardFor (1.5));
            s.stop();
            int off = 0, soft = 0;
            const auto takes = s.takes ("Vox1");
            for (const auto& take : takes)
                for (const auto& p : take.parts)
                    off += Loop::wrong (Loop::read (p.file), p, &soft, { 48000 }, true);
            std::cout << "  " << late << " samples late; 40 switches, " << takes.size() << " takes\n";
            CHECK (moved == 0 && off == 0 && takes.size() >= 2);
        }
    });

    run ("a punch by hand with the monitor off records in silence", []
    {
        Loop s;
        s.run ("monitor Vox1 off");
        s.bring();
        CHECK (s.play().isEmpty());
        CHECK (s.heardFor (0.4));
        CHECK (s.record().isEmpty());
        CHECK (s.rec->isPunchedIn() && openInputs (s) == 0);
        CHECK (s.heardFor (0.5));
        CHECK (s.record().isEmpty());
        CHECK (s.until ([&] { return ! s.said.empty(); }));
        s.stop();
        const auto takes = s.takes ("Vox1");
        CHECK (takes.size() == 1 && takes[0].parts.size() == 1);
        for (const auto& take : takes)
            for (const auto& p : take.parts)
                CHECK (Loop::wrong (Loop::read (p.file), p) == 0);
    });
}

static void neverRecorded()
{
    run ("what was played with Record never pressed comes back to the sample, on every armed track", []
    {
        // Counted here, not stopped at (another test may have asked for that):
        // the engine asks for memory as the tracks are armed, before we listen.
        bl::rt::setAssertOnViolation (false);
        Loop s ({ .tracks = 2, .guarded = true });
        s.pauseUs = 2500; // its thread is as fast as for a real device
        auto& rec = *s.rec;
        const auto captured = [&]
        {
            s.said.clear();
            const auto why = rec.captureKept (*s.song, 4 * (int64_t) rate);
            CHECK (why.isEmpty());
            return why.isEmpty() && s.until ([&] { return ! s.said.empty(); });
        };
        rec.remember (*s.song, 5);
        CHECK (s.heardFor (0.2));
        std::cout << "  " << s.allocated << " asked for while arming\n";
        s.allocated = 0;
        for (const int from : { 1, 10 })
        {
            CHECK (s.transport->moveTo (from * (int64_t) rate, rate).isEmpty());
            CHECK (s.play().isEmpty());
            CHECK (s.heardFor (2.5));
            rec.remember (*s.song, 5); // as the app does, every second
            CHECK (s.heardFor (1.0));
            s.transport->stop();
            s.rest();
            rec.remember (*s.song, 5);
            CHECK (s.heardFor (0.5));
        }
        CHECK (s.allocated == 0);
        CHECK (s.takes ("Vox1").empty());
        CHECK (rec.hasPlayedAlong());
        std::cout << "  " << rec.getKept().first << " s in " << rec.getKept().second / 1000 << " kB\n";
        // The last first, and then the one before.
        size_t had = 0;
        for (const int from : { 10, 1 })
        {
            CHECK (captured());
            for (const auto& x : s.said)
                std::cout << "  " << x << "\n";
            for (const auto* track : { "Vox1", "Vox2" })
            {
                const auto takes = s.takes (track);
                CHECK (takes.size() == had + 1);
                for (const auto& p : takes.empty() ? std::vector<Part>() : takes.back().parts)
                {
                    CHECK (std::abs (p.start - from * (int64_t) rate) < 4800 && p.length > 28 * (int64_t) rate / 10);
                    // The stop fades out, and that's what was played there too.
                    auto whole = p;
                    whole.length -= 4800;
                    CHECK (Loop::wrong (Loop::read (p.file), whole, nullptr, { p.start, from * (int64_t) rate }) == 0);
                }
            }
            ++had;
        }
        CHECK (rec.captureKept (*s.song, 0).isNotEmpty());
        // Recorded: it's on the disk, and isn't given twice.
        CHECK (s.transport->moveTo (20 * (int64_t) rate, rate).isEmpty());
        CHECK (s.record().isEmpty());
        CHECK (s.heardFor (1.0));
        s.stop();
        rec.remember (*s.song, 5);
        CHECK (s.heardFor (0.3));
        CHECK (rec.captureKept (*s.song, 0).isNotEmpty());
        // Disarmed, or not wanted: nothing is held, and nothing on the inputs.
        rec.remember (*s.song, 0);
        CHECK (rec.getKept().second == 0);
        rec.remember (*s.song, 5);
        s.run ("arm Vox1 off");
        s.run ("arm Vox2 off");
        s.bring();
        rec.remember (*s.song, 5);
        CHECK (rec.getKept().second == 0 && rec.captureKept (*s.song, 0).isNotEmpty());
    });
}

void takingTests()
{
    theFirstBlock();
    inputs();
    monitored();
    noHoles();
    eightPasses();
    theSeam();
    theFarSeam();
    punched();
    neverRecorded();
    hostile();
}
