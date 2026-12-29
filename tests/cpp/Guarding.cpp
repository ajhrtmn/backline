// The guard for ears and speakers, and the listening level, in the engine
// (alpha piece 2's exit tests). The rules themselves are tested in bl-dsp.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "AnySong.h"
#include "DeviceEnd.h"
#include "Rendering.h"
#include "Stage.h"

namespace
{
/** An installed plugin that goes wrong when it's told to. */
struct ScreamPlugin : te::Plugin
{
    static const char* getPluginName() { return "BL test scream"; }
    static inline const char* xmlTypeName = "bl_test_scream";
    enum How { fine, noise, jump, notANumber, infinite };
    static inline std::atomic<int> how { fine };

    explicit ScreamPlugin (te::PluginCreationInfo i) : te::Plugin (i) {}
    ~ScreamPlugin() override { notifyListenersOfDeletion(); }
    juce::String getName() const override            { return getPluginName(); }
    juce::String getPluginType() override            { return xmlTypeName; }
    juce::String getSelectableDescription() override { return getName(); }
    void initialise (const te::PluginInitialisationInfo&) override {}
    void deinitialise() override {}
    void applyToBuffer (const te::PluginRenderContext& fc) override
    {
        if (fc.destBuffer == nullptr || how == fine)
            return;
        for (int c = 0; c < fc.destBuffer->getNumChannels(); ++c)
        {
            auto* x = fc.destBuffer->getWritePointer (c, fc.bufferStartSample);
            for (int i = 0; i < fc.bufferNumSamples; ++i)
                switch (how.load())
                {
                    case noise:      x[i] = 900.0f * (random.nextFloat() - 0.5f); break;
                    case jump:       x[i] *= 1000.0f; break;
                    case notANumber: x[i] = std::numeric_limits<float>::quiet_NaN(); break;
                    default:         x[i] = std::numeric_limits<float>::infinity(); break;
                }
        }
    }
    juce::Random random { 7 };
};

/** Tone plays, Bad has the plugin and sends to a reverb before its fader. */
struct Guarded : Stage
{
    int size = block;

    explicit Guarded (int blockSize = block) : size (blockSize)
    {
        ScreamPlugin::how = ScreamPlugin::fine;
        engine.getPluginManager().createBuiltInType<ScreamPlugin>();
        bl::guardDevice (engine, binder->getEars());
        for (const char* line : { "fader.set Tone -12", "track.add audio Bad", "clip.add Bad tone 0s 60s", "fader.set Bad -20",
                                  "track.add aux Verb", "insert.add Verb reverb", "send.set Bad Verb -30 --pre" })
            run (line);
        if (size != block)
        {
            te::HostedAudioDeviceInterface::Parameters p;
            p.sampleRate = rate;
            p.blockSize = size;
            io().initialise (p);
            io().prepareToPlay (rate, size);
            engine.getDeviceManager().dispatchPendingUpdates();
        }
        buf.setSize (2, size);
        bind();
        auto* track = dynamic_cast<te::AudioTrack*> (binder->trackForNode ((size_t) nodeIndex (*song, "Bad")));
        CHECK (track != nullptr);
        track->pluginList.insertPlugin (edit->getPluginCache().createNewPlugin (ScreamPlugin::xmlTypeName, {}), 0, nullptr);
        settle();
    }
    ~Guarded() { ScreamPlugin::how = ScreamPlugin::fine; }

    void next (int samples)
    {
        for (int done = 0; done < samples; done += size)
        {
            buf.clear();
            juce::MidiBuffer midi;
            io().processBlock (buf, midi);
            const auto* l = buf.getReadPointer (0);
            heard.insert (heard.end(), l, l + size);
        }
    }

    /** Playing, with every sound in memory. */
    void roll()
    {
        settle();
        edit->getTransport().setPosition (te::TimePosition());
        edit->getTransport().play (false);
        for (int i = 0; i < 40; ++i)
        {
            next (size);
            juce::MessageManager::getInstance()->runDispatchLoopUntil (2);
        }
        next (24000);
        heard.clear();
    }

    /** As the app does it. */
    juce::String follow (int64_t ms)
    {
        const auto b = bl::followGuard (*song, *binder, ms);
        if (b.muted)
            apply();
        return bl::toJuce (b.said);
    }

    bool isMuted (const char* name) { return song->nodes()[(size_t) nodeIndex (*song, name)].mute; }
    float loudest (size_t from, size_t to) const
    {
        float most = 0;
        for (size_t i = from; i < juce::jmin (to, heard.size()); ++i)
            most = std::isfinite (heard[i]) ? juce::jmax (most, std::abs (heard[i])) : 1.0e9f;
        return most;
    }
};

const char* name (int how)
{
    return how == ScreamPlugin::noise ? "noise" : how == ScreamPlugin::jump ? "a jump of 60 dB" : how == ScreamPlugin::notANumber ? "not a number" : "infinite";
}
constexpr size_t tenMs = 480;
} // namespace

static void itScreams()
{
    run ("a plugin that screams is gone in 10 ms, named and muted, and the rest plays on", []
    {
        for (int size : { 32, 256, 1024 })
            for (int how : { ScreamPlugin::noise, ScreamPlugin::jump, ScreamPlugin::notANumber, ScreamPlugin::infinite })
            {
                Guarded s (size);
                s.roll();
                s.next (4800);
                CHECK (s.loudest (0, 4800) > 0.01f);
                CHECK (s.follow (0).isEmpty() && ! s.isMuted ("Bad"));
                s.heard.clear();
                ScreamPlugin::how = how;
                s.next (2400);
                const bool isSound = how == ScreamPlugin::noise || how == ScreamPlugin::jump;
                // Never louder than the ceiling, and soon nothing of it: silent,
                // or the other track by itself if it never got past its own.
                CHECK (s.loudest (0, s.heard.size()) <= 8.0f);
                CHECK (isSound ? s.loudest (tenMs, s.heard.size()) == 0.0f : s.loudest (tenMs, s.heard.size()) < 1.0f);
                if (! isSound)
                    CHECK (s.loudest (tenMs, s.heard.size()) > 0.01f);
                if (isSound)
                {
                    size_t last = s.heard.size();
                    while (last > 0 && s.heard[last - 1] == 0.0f)
                        --last;
                    std::cout << "  " << name (how) << " in blocks of " << size << ": silent " << (double) last * 1000.0 / rate << " ms after the block it began in\n";
                }
                const auto said = s.follow (1000);
                if (! said.startsWith ("\"Bad\""))
                    std::cerr << "  " << name (how) << " in blocks of " << size << ": " << said << "\n";
                CHECK (said.startsWith ("\"Bad\""));
                CHECK (s.isMuted ("Bad") && ! s.isMuted ("Tone") && ! s.isMuted ("Verb"));
                // The other one plays on, and nothing is said twice.
                s.next (96000);
                CHECK (s.follow (3000).isEmpty());
                const auto end = s.heard.size();
                CHECK (s.loudest (end - 4800, end) > 0.01f && s.loudest (end - 4800, end) < 1.0f);
                CHECK (! s.isMuted ("Tone") && ! s.isMuted ("Verb"));
            }
    });
}

static void levelChangesNothing()
{
    run ("the listening level changes no export and no meter, to the bit", []
    {
        std::vector<float> first[2];
        juce::String meters;
        for (float level : { 1.0f, 0.1f, 0.0f })
    {
            Stage s;
            bl::guardDevice (s.engine, s.binder->getEars());
            s.run ("insert.add Tone compressor");
            s.binder->getEars().set_level (level);
            Hears h;
            hear (h, s.engine, *s.song, s.files());
            // It plays again until the tone is there: that has to be heard.
            s.binder->getEars().set_level (1.0f);
            s.play();
            s.binder->getEars().set_level (level);
            s.sound (200);
            const auto most = *std::max_element (s.heard.end() - 4096, s.heard.end());
            CHECK (level == 0.0f ? most == 0.0f : most > 0.0f);
            juce::String now;
            for (const auto& r : { s.binder->meterForNode (0), s.binder->masterMeter() })
                now << r.peak_db << " " << r.peak_hold_db << " " << r.rms_db << " " << r.true_peak_db << " " << r.momentary_lufs << " " << r.integrated_lufs << "\n";
            if (first[0].empty())
            {
                first[0] = h.l;
                first[1] = h.r;
                meters = now;
                CHECK (! h.l.empty());
            }
            CHECK (h.l == first[0] && h.r == first[1]);
            if (now != meters)
                std::cerr << "  at " << level << ":\n" << now << "  before:\n" << meters;
            CHECK (now == meters);
        }
    });
}

static void musicIsLeftAlone()
{
    run ("songs sound the same with the guard as without it", []
    {
        std::mt19937 random (20261229);
        for (int k = 0; k < 6; ++k)
        {
            Stage s;
            s.run ("insert.add Tone " + juce::String (k % 2 == 0 ? "compressor" : "limiter"));
            s.run ("track.add audio Two");
            s.run ("clip.add Two tone 0s 60s");
            s.run ("fader.set Two " + juce::String (-(int) (random() % 12)));
            // What the device would play, and the same through what's behind it:
            // two playings can differ by when the disk was ready.
            const auto without = played (s, 1.0);
            CHECK (without.getMagnitude (0, without.getNumSamples()) > 0.1f);
            auto with = without;
            const auto& ears = s.binder->getEars();
            for (int at = 0; at < with.getNumSamples();)
            {
                const auto n = juce::jmin (with.getNumSamples() - at, 1 + (int) (random() % 1024));
                const std::array<size_t, 2> both { (size_t) with.getWritePointer (0, at), (size_t) with.getWritePointer (1, at) };
                ears.rt_hear (rust::Slice<const size_t> (both.data(), 2), (uint32_t) n, rate);
                at += n;
            }
            CHECK (apart (with, without) == 0.0f);
            CHECK (! ears.is_shut() && ! ears.wants_a_look (0, false));
        }
    });
}

void guardingTests()
{
    itScreams();
    levelChangesNothing();
    musicIsLeftAlone();
}
