// Automation that plays (ADR-0014): our own fader against Tracktion's, lanes
// at any buffer size, and how closely Tracktion's effects and installed
// plugins follow theirs.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "Stage.h"

namespace
{
/** -120 dB. */
constexpr float nothing = 1.0e-6f;

void lines (Stage& s, std::initializer_list<const char*> all)
{
    for (const char* l : all)
        s.run (l);
}

/** The song from `from` to `to` seconds, made offline in blocks this long. */
juce::AudioBuffer<float> made (Stage& s, int blockSize, double from, double to)
{
    s.settle();
    te::TransportControl::stopAllTransports (s.engine, false, true);
    const te::Edit::ScopedRenderStatus offTheDevice (*s.edit, true);
    juce::TemporaryFile out (".wav");
    juce::Array<te::Track*> all;
    s.edit->visitAllTracksRecursive ([&] (te::Track& t) { all.add (&t); return true; });
    te::Renderer::Parameters r (*s.edit);
    r.destFile = out.getFile();
    r.audioFormat = s.engine.getAudioFileFormatManager().getWavFormat();
    r.bitDepth = 32;
    r.sampleRateForAudio = rate;
    r.blockSizeForAudio = blockSize;
    r.time = { te::TimePosition::fromSeconds (from), te::TimePosition::fromSeconds (to) };
    r.tracksToDo = te::toBitSet (all);
    r.usePlugins = r.useMasterPlugins = true;
    r.canRenderInMono = false;
    auto task = te::render_utils::createRenderTask (r, "Test", nullptr, nullptr);
    CHECK (task != nullptr);
    while (task != nullptr && task->runJob() == juce::ThreadPoolJob::jobNeedsRunningAgain)
        ;
    juce::WavAudioFormat wav;
    std::unique_ptr<juce::AudioFormatReader> reader (wav.createReaderFor (out.getFile().createInputStream().release(), true));
    CHECK (reader != nullptr && reader->numChannels == 2);
    juce::AudioBuffer<float> b (2, reader != nullptr ? (int) reader->lengthInSamples : 0);
    if (reader != nullptr)
        reader->read (&b, 0, b.getNumSamples(), 0, true, true);
    return b;
}

juce::AudioBuffer<float> stretchOf (const juce::AudioBuffer<float>& b, int from, int count)
{
    juce::AudioBuffer<float> out (2, juce::jmax (0, juce::jmin (count, b.getNumSamples() - from)));
    for (int c = 0; c < 2; ++c)
        out.copyFrom (c, 0, b, c, from, out.getNumSamples());
    return out;
}

float db (float x) { return juce::Decibels::gainToDecibels (x, -200.0f); }

/** A plugin as an installed one is: found by a scan, run by the engine. Its
    first parameter is its gain, the same for a whole block. */
struct Hosted : juce::AudioPluginInstance
{
    Hosted() : juce::AudioPluginInstance (BusesProperties().withInput ("In", juce::AudioChannelSet::stereo()).withOutput ("Out", juce::AudioChannelSet::stereo()))
    {
        static_cast<juce::AudioProcessor&> (*this).addParameter (gain = new juce::AudioParameterFloat (juce::ParameterID { "gain", 1 }, "Gain", juce::NormalisableRange<float> (0.0f, 1.0f), 0.25f));
        static_cast<juce::AudioProcessor&> (*this).addParameter (new juce::AudioParameterBool (juce::ParameterID { "flip", 1 }, "Flip", false));
    }
    static juce::PluginDescription about()
    {
        juce::PluginDescription d;
        d.name = "Test Gain";
        d.pluginFormatName = "BLTest";
        d.fileOrIdentifier = "test-gain";
        d.uniqueId = d.deprecatedUid = 7;
        d.numInputChannels = d.numOutputChannels = 2;
        return d;
    }
    void fillInPluginDescription (juce::PluginDescription& d) const override { d = about(); }
    const juce::String getName() const override { return "Test Gain"; }
    void prepareToPlay (double, int) override {}
    void releaseResources() override {}
    void processBlock (juce::AudioBuffer<float>& b, juce::MidiBuffer&) override { b.applyGain (gain->get()); }
    double getTailLengthSeconds() const override { return 0; }
    bool acceptsMidi() const override { return false; }
    bool producesMidi() const override { return false; }
    juce::AudioProcessorEditor* createEditor() override { return nullptr; }
    bool hasEditor() const override { return false; }
    int getNumPrograms() override { return 1; }
    int getCurrentProgram() override { return 0; }
    void setCurrentProgram (int) override {}
    const juce::String getProgramName (int) override { return {}; }
    void changeProgramName (int, const juce::String&) override {}
    void getStateInformation (juce::MemoryBlock& m) override { m.append (&stated, sizeof stated); }
    void setStateInformation (const void*, int) override {}

    juce::AudioParameterFloat* gain;
    int stated = 1;
};

struct HostedFormat : juce::AudioPluginFormat
{
    juce::String getName() const override { return "BLTest"; }
    void findAllTypesForFile (juce::OwnedArray<juce::PluginDescription>& all, const juce::String&) override { all.add (new juce::PluginDescription (Hosted::about())); }
    bool fileMightContainThisPluginType (const juce::String& f) override { return f == "test-gain"; }
    juce::String getNameOfPluginFromIdentifier (const juce::String& f) override { return f; }
    bool pluginNeedsRescanning (const juce::PluginDescription&) override { return false; }
    bool doesPluginStillExist (const juce::PluginDescription&) override { return true; }
    bool canScanForPlugins() const override { return false; }
    bool isTrivialToScan() const override { return true; }
    juce::StringArray searchPathsForPlugins (const juce::FileSearchPath&, bool, bool) override { return { "test-gain" }; }
    juce::FileSearchPath getDefaultLocationsToSearch() override { return {}; }
    void createPluginInstance (const juce::PluginDescription&, double, int, PluginCreationCallback done) override { done (std::make_unique<Hosted>(), {}); }
    bool requiresUnblockedMessageThreadDuringCreation (const juce::PluginDescription&) const override { return false; }
};

void install (Stage& s)
{
    auto& pm = s.engine.getPluginManager();
    pm.pluginFormatManager.addFormat (new HostedFormat());
    pm.knownPluginList.addType (Hosted::about());
}
} // namespace

static void ourFader()
{
    run ("our fader plays what Tracktion's did, below -120 dB apart, wherever it stands", []
    {
        Stage s;
        lines (s, { "clip.trim Tone#1 end 1s", "track.add stack Band", "track.add audio Two --in Band", "clip.add Two tone 0s 1s",
                    "track.add aux Room", "send.set Two Room -7", "send.set Tone Room -3 --pre", "insert.add Two compressor" });
        s.bind();
        std::mt19937 random (3);
        float worst = 0.0f, loudest = 0.0f;
        for (int turn = 0; turn < 8; ++turn)
        {
            for (const char* t : { "Tone", "Two", "Band", "Room" })
            {
                const auto fader = turn == 0 ? 0.0 : random() % 9 == 0 ? -100.0 : 6.0 - 0.01 * (double) (random() % 5000);
                const auto pan = turn == 0 ? 0 : (int) (random() % 201) - 100;
                s.run ("fader.set " + juce::String (t) + " " + juce::String (fader, 2));
                s.run ("pan.set " + juce::String (t) + " " + (pan == 0 ? juce::String ("C") : (pan < 0 ? "L" : "R") + juce::String (std::abs (pan))));
            }
            s.run ("master.fader " + juce::String (-0.5 * turn));
            s.apply();
            const auto ours = made (s, 512, 0.0, 1.0);
            // Tracktion's own in every place of ours.
            struct Swap { te::PluginList* list; int at; te::Plugin::Ptr ours; };
            std::vector<Swap> swaps;
            const auto swap = [&] (te::PluginList& list)
            {
                for (int k = 0; k < list.size(); ++k)
                    if (auto* g = dynamic_cast<bl::GainPlugin*> (list[k]))
                    {
                        auto theirs = s.edit->getPluginCache().createNewPlugin (te::VolumeAndPanPlugin::xmlTypeName, {});
                        auto* v = dynamic_cast<te::VolumeAndPanPlugin*> (theirs.get());
                        v->setVolumeDb ((float) g->getGains().level_db());
                        v->setPan ((float) g->getGains().pan());
                        swaps.push_back ({ &list, k, g });
                        list.insertPlugin (theirs, k, nullptr);
                        g->removeFromParent();
                    }
            };
            s.edit->visitAllTracksRecursive ([&] (te::Track& t)
            {
                if (auto* at = dynamic_cast<te::AudioTrack*> (&t)) swap (at->pluginList);
                if (auto* ft = dynamic_cast<te::FolderTrack*> (&t)) swap (ft->pluginList);
                return true;
            });
            swap (s.edit->getMasterPluginList());
            CHECK (swaps.size() == 5);
            const auto theirs = made (s, 512, 0.0, 1.0);
            CHECK (ours.getNumSamples() == theirs.getNumSamples() && ours.getNumSamples() >= (int) rate);
            worst = juce::jmax (worst, apart (ours, theirs));
            loudest = juce::jmax (loudest, peakOf (ours));
            s.bind();
        }
        std::cout << "  " << db (worst) << " dB apart at most, playing at up to " << db (loudest) << " dB\n";
        CHECK (loudest > 0.2f && worst < nothing);
    });

    run ("a full-range fader jump makes no click, by lane, by hand or by mute", []
    {
        // A steady tone never moves more in a sample than this.
        const auto steepest = [] (const juce::AudioBuffer<float>& b, int from, int to)
        {
            float most = 0;
            for (int i = from + 1; i < to; ++i)
                most = juce::jmax (most, std::abs (b.getSample (0, i) - b.getSample (0, i - 1)));
            return most;
        };
        for (const char* lane : { "auto.draw Tone fader 0s=-inf:hold,0.5s=0:hold,1s=-inf", "auto.draw Tone mute 0s=on,0.5s=off,1s=on",
                                  "auto.draw master fader 0s=-inf:hold,0.5s=0:hold,1s=-inf" })
        {
            Stage s;
            lines (s, { "clip.trim Tone#1 end 2s", lane });
            s.bind();
            const auto b = made (s, 512, 0.0, 1.5);
            const int half = (int) rate / 2;
            const auto steady = steepest (b, half + 4800, 2 * half - 480);
            const auto jumps = juce::jmax (steepest (b, half - 480, half + 4800), steepest (b, 2 * half - 480, 2 * half + 4800));
            // The same jump made in one sample, to see that this would tell.
            auto hard = b;
            for (int i = 0; i < half; ++i)
                hard.setSample (0, 2 * half - 110 + i, 0.0f);
            const auto clicks = steepest (hard, 2 * half - 480, 2 * half);
            std::cout << "  " << juce::String (lane).fromFirstOccurrenceOf (" ", false, false).upToFirstOccurrenceOf (" 0s", false, false)
                      << ": " << jumps / steady << " of the tone's own steepest; cut off, " << clicks / steady << "\n";
            CHECK (b.getMagnitude (0, 0, half - 480) == 0.0f && b.getMagnitude (0, 2 * half + 4800, 4800) == 0.0f);
            CHECK (steady > 0.01f && jumps <= steady * 1.05f && clicks > steady * 1.5f);
        }
    });
}

static void lanesPlay()
{
    // No clip at the very start: there a plugin with latency has Tracktion
    // begin its first block differently at each size, lanes or not.
    static const auto song = { "clip.move Tone#1 0.04266666666s", "clip.trim Tone#1 end 3s", "track.add audio Two", "clip.add Two tone 0.04266666666s 2.9s",
                               "track.add instrument Keys", "instrument.set Keys synth", "midifx.add Keys transpose", "clip.new Keys 0.04266666666s 2.9s",
                               "note.add Keys#1 C3 0 1", "note.add Keys#1 E3 1 1", "note.add Keys#1 G3 2 3", "track.add aux Room", "insert.add Room utility",
                               "send.set Two Room -60", "send.set Tone Room -6 --pre", "insert.add Two compressor", "insert.add Two limiter",
                               "insert.remove master 1", "insert.add master utility",
                               // Everything Backline runs, all shapes, some moves within one block.
                               "auto.draw Tone fader 0s=-40,0.7s=0:s-curve,0.701s=-20:hold,1.5s=6:fast:60,2.5s=-inf",
                               "auto.draw Tone pan 0s=L100,3s=R100:stairs", "auto.draw Tone mute 0s=off,1.1s=on,1.2s=off",
                               "auto.draw Two send:Room 0s=-inf,1.3s=0,2s=-30:slow:-40", "auto.draw Two 1.threshold 0s=-60,3s=0",
                               "auto.draw Two pan 0s=C,0.33s=L30,0.34s=R30", "auto.draw Keys instrument.cutoff 0s=200,2s=9000",
                               "auto.draw Keys midi1.semitones 0s=0,1.2s=12", "auto.draw Room 1.gain 0s=0,3s=-24",
                               "auto.draw Room fader 0s=0,1s=-12,2s=0", "auto.draw master fader 0s=0,3s=-9", "auto.draw master 1.width 0s=0,3s=200" };

    run ("lanes sound the same at 32, 512 and 2,048 samples, and after a jump", []
    {
        Stage s;
        lines (s, song);
        s.bind();
        const auto whole = made (s, 512, 0.0, 3.0);
        CHECK (peakOf (whole) > 0.1f);
        for (int size : { 32, 2048 })
        {
            const auto other = made (s, size, 0.0, 3.0);
            const auto off = apart (whole, other);
            std::cout << "  " << size << " samples: " << db (off) << " dB apart\n";
            CHECK (off < nothing);
        }
        // From the middle on, what remembers what came before left out.
        lines (s, { "insert.remove Two 2", "insert.remove Two 1", "instrument.remove Keys" });
        s.apply();
        const auto again = made (s, 512, 0.0, 3.0);
        const int at = 2048 * 30; // 1.28 s, all kinds of moves later
        const auto late = made (s, 512, at / rate, 3.0);
        const auto off = apart (stretchOf (again, at + 4800, 100000), stretchOf (late, 4800, 100000));
        std::cout << "  from the middle: " << db (off) << " dB apart\n";
        CHECK (off < nothing && peakOf (late) > 0.05f);
    });

    run ("a frozen track has its plugins' lanes in it, and its fader's still play", []
    {
        Stage s;
        lines (s, { "clip.trim Tone#1 end 2s", "insert.add Tone utility", "auto.draw Tone 1.gain 0s=-30,1s=0,1.5s=-12:hold,1.7s=0" });
        s.bind();
        const auto live = made (s, 512, 0.0, 2.0);
        lines (s, { "auto.draw Tone fader 0s=-inf,2s=0", "auto.draw Tone mute 0s=on" });
        s.apply();
        juce::TemporaryFile out (".wav");
        juce::String error;
        CHECK (s.binder->renderFreeze (0, out.getFile(), rate, error));
        juce::WavAudioFormat wav;
        std::unique_ptr<juce::AudioFormatReader> r (wav.createReaderFor (out.getFile().createInputStream().release(), true));
        juce::AudioBuffer<float> frozen (2, (int) r->lengthInSamples);
        r->read (&frozen, 0, frozen.getNumSamples(), 0, true, true);
        const auto off = apart (live, frozen);
        std::cout << "  " << db (off) << " dB apart\n";
        CHECK (peakOf (frozen) > 0.2f && off < nothing);
        // The fader and mute are back in charge.
        CHECK (peakOf (made (s, 512, 0.0, 2.0)) == 0.0f);
        s.run ("auto.on Tone mute off");
        s.apply();
        const auto b = made (s, 512, 0.0, 2.0);
        CHECK (b.getMagnitude (0, 0, 2400) < 0.001f && b.getMagnitude (0, 90000, 4800) > 0.1f);
    });

    run ("a lane can go in, change and go while the song plays, and nothing is made again", []
    {
        Stage s;
        lines (s, { "insert.add Tone utility", "insert.add Tone eq", "track.add aux Room", "send.set Tone Room -20" });
        s.play();
        s.sound (20);
        auto* const track = s.binder->trackForNode (0);
        auto* const ours = s.binder->insertPlugin (0, 0);
        auto* const theirs = s.binder->insertPlugin (0, 1);
        for (const char* l : { "auto.draw Tone fader 0s=-6,30s=0", "auto.draw Tone 1.gain 0s=-3", "auto.draw Tone 2.midGain1 0s=-9,30s=9",
                               "auto.draw Tone pan 0s=L20", "auto.point Tone fader #1 --value -12", "auto.on Tone fader off", "auto.remove Tone 1.gain",
                               "auto.draw Tone send:Room 0s=0", "auto.remove Tone 2.midGain1", "undo", "undo", "undo" })
        {
            s.run (l);
            const auto wanted = s.song->engine_song (s.binder->getSong());
            CHECK (! bl::engine_plan (s.binder->getSong(), *wanted).full);
            s.apply();
            s.settle();
            s.sound (10);
            CHECK (s.binder->trackForNode (0) == track && s.binder->insertPlugin (0, 0) == ours && s.binder->insertPlugin (0, 1) == theirs);
        }
        CHECK (s.soundsYet());
    });
}

static void othersFollow()
{
    struct Setting { const char* id; double low, high; };
    static const std::vector<std::pair<const char*, std::vector<Setting>>> effects {
        { "eq", { { "loFreq", 20, 2000 }, { "loGain", -20, 20 }, { "loQ", 0.1, 4 }, { "midFreq1", 40, 16000 }, { "midGain1", -20, 20 }, { "midQ1", 0.1, 4 } } },
        { "eq", { { "midFreq2", 40, 16000 }, { "midGain2", -20, 20 }, { "midQ2", 0.1, 4 }, { "hiFreq", 1000, 20000 }, { "hiGain", -20, 20 }, { "hiQ", 0.1, 4 },
                  { "phaseInvert", 0, 1 } } },
        { "reverb", { { "roomSize", 0, 1 }, { "damp", 0, 1 }, { "wet", 0, 1 }, { "dry", 0, 1 }, { "width", 0, 1 }, { "mode", 0, 1 } } },
        { "delay", { { "length", 1, 2000 }, { "feedback", -30, 0 }, { "mix", 0, 1 } } },
        { "chorus", { { "depthMs", 0.1, 20 }, { "speedHz", 0.05, 10 }, { "width", 0, 1 }, { "mixProportion", 0, 1 } } },
        { "phaser", { { "depth", 1, 12 }, { "rate", 0.05, 5 }, { "feedback", 0, 0.95 } } },
        { "pitch", { { "semitonesUp", -24, 24 } } } };
    for (const auto& effect : effects)
        run ((juce::String ("every setting of Tracktion's ") + effect.first + " follows a lane, and goes back when it's gone").toRawUTF8(), [&]
        {
            const juce::String kind (effect.first);
            Stage s;
            lines (s, { "clip.trim Tone#1 end 0.4s" });
            // None is forgotten above.
            size_t listed = 0;
            for (const auto& e : effects)
                listed += kind == e.first ? e.second.size() : 0;
            CHECK (listed == bl::catalogue_settings (bl::toRust (kind)));
            s.run ("insert.add Tone " + kind);
            if (kind == "eq")
                for (const char* g : { "loGain", "midGain1", "midGain2", "hiGain" })
                    s.run ("insert.set Tone 1 " + juce::String (g) + " 6");
            for (const auto& x : effect.second)
            {
                const auto heard = [&] (const juce::String& line)
                {
                    s.run (line);
                    s.apply();
                    return made (s, 512, 0.0, 0.4);
                };
                const auto id = juce::String (x.id), set = "insert.set Tone 1 " + id + " ";
                // High first: the pitch shifter still has something of what it
                // played before, so each two compared come after the same.
                heard (set + juce::String (x.high));
                const auto low = heard (set + juce::String (x.low)), high = heard (set + juce::String (x.high));
                // The lane says low from the start on; the knob says high.
                const auto lane = heard ("auto.draw Tone 1." + id + " 0s=" + juce::String (x.low));
                const auto after = heard ("auto.remove Tone 1." + id);
                // Not the start: some glide from where the knob was.
                const int from = (int) (0.2 * rate);
                const auto moved = apart (low, high, from), off = apart (low, lane, from), back = apart (high, after, from);
                const bool ok = moved > 1.0e-3f && off < 0.02f * moved && back < nothing;
                if (! ok)
                    std::cerr << "  " << kind << " " << id << ": moves " << moved << ", off by " << off << ", back within " << back << "\n";
                CHECK (ok);
                // As it was, for the next.
                for (int i = 0; i < 5; ++i)
                    s.run ("undo");
            }
        });

    run ("Airwindows' settings follow a lane, by their order", []
    {
        Stage s;
        lines (s, { "clip.trim Tone#1 end 1s", "insert.add Tone airwindows_purestgain", "auto.draw Tone 1.gain 0s=0,1s=1" });
        s.apply();
        auto* p = s.binder->insertPlugin (0, 0);
        CHECK (p != nullptr && p->isAutomationNeeded());
        const auto b = made (s, 512, 0.0, 1.0);
        CHECK (b.getMagnitude (0, 40000, 4000) > 4.0f * b.getMagnitude (0, 2000, 4000));
    });

    run ("an installed plugin follows its lane every 128 samples, along a straight line", []
    {
        Stage s;
        install (s);
        lines (s, { "clip.trim Tone#1 end 2s", "insert.add Tone \"ext:BLTest:Test Gain\"" });
        s.bind();
        CHECK (s.binder->insertPlugin (0, 0) != nullptr);
        const auto plain = made (s, 512, 0.0, 2.0); // at its own 0.25
        s.run ("auto.draw Tone 1.gain 0s=0,1s=1,1.5s=0.5:hold,1.801s=0.1");
        s.apply();
        const auto b = made (s, 512, 0.0, 2.0);
        // What its gain was, block by block, against what the lane says there.
        double worst = 0.0;
        int compared = 0;
        const auto says = [] (double t) { return t < 1.0 ? t : t < 1.5 ? 1.0 - (t - 1.0) : t < 1.801 ? 0.5 : 0.1; };
        for (int i = 0; i < juce::jmin (b.getNumSamples(), plain.getNumSamples()); ++i)
            if (std::abs (plain.getSample (0, i)) > 0.03f)
            {
                const double was = 0.25 * b.getSample (0, i) / plain.getSample (0, i), at = i - i % 128;
                worst = juce::jmax (worst, std::abs (was - says (at / rate)));
                ++compared;
            }
        std::cout << "  within " << worst << " of the lane at each 128 samples, over " << compared << " samples\n";
        CHECK (compared > 40000 && worst < 0.002);
        // Gone, it's where it was; its kept state never has a lane in it.
        for (const auto& kept : s.binder->collectPluginStates())
            CHECK (! juce::ValueTree::readFromData (kept.bytes.getData(), kept.bytes.getSize()).getChildWithName (te::IDs::AUTOMATIONCURVE).isValid());
        s.run ("auto.on Tone 1.gain off");
        s.apply();
        CHECK (apart (made (s, 512, 0.0, 2.0), plain) < nothing);
    });

    run ("a lane waits while its plugin is gone, and plays again when it's back", []
    {
        Stage s;
        s.engine.getPluginManager().knownPluginList.clear(); // Tracktion keeps it from one test to the next
        lines (s, { "insert.add Tone \"ext:BLTest:Test Gain\"", "auto.draw Tone 1.gain 0s=1", "clip.trim Tone#1 end 1s" });
        s.bind(); // not installed: the sound passes
        const auto dry = made (s, 512, 0.0, 1.0);
        CHECK (peakOf (dry) > 0.2f);
        install (s); // a scan finds it
        s.run ("fader.set Tone 0");
        s.run ("track.add audio More");
        s.apply();
        CHECK (s.binder->insertPlugin (0, 0) != nullptr && apart (made (s, 512, 0.0, 1.0), dry) < 0.001f);
        s.run ("auto.draw Tone 1.gain 0s=0");
        s.apply();
        CHECK (peakOf (made (s, 512, 0.0, 1.0)) == 0.0f);
        s.run ("insert.remove Tone 1");
        s.apply();
        CHECK (apart (made (s, 512, 0.0, 1.0), dry) < nothing);
        s.run ("undo");
        s.apply();
        CHECK (peakOf (made (s, 512, 0.0, 1.0)) == 0.0f);
    });

    run ("a plugin that's listed but won't load comes back with its lane once it does", []
    {
        Stage s;
        auto& pm = s.engine.getPluginManager();
        pm.knownPluginList.clear();
        pm.knownPluginList.addType (Hosted::about()); // nothing can load it
        lines (s, { "insert.add Tone \"ext:BLTest:Test Gain\"", "auto.draw Tone 1.gain 0s=0", "clip.trim Tone#1 end 1s" });
        s.bind();
        const auto loaded = [&]
        {
            auto* p = dynamic_cast<te::ExternalPlugin*> (s.binder->insertPlugin (0, 0));
            return p != nullptr && p->getAudioPluginInstance() != nullptr;
        };
        const auto dry = made (s, 512, 0.0, 1.0);
        CHECK (! loaded() && peakOf (dry) > 0.2f);
        // Still broken: looked for again, and the sound still passes.
        const auto edit = [&] (const char* name) { s.run ("track.add audio " + juce::String (name)); s.apply(); };
        s.binder->lookForPluginsAgain();
        edit ("One");
        CHECK (! loaded() && apart (made (s, 512, 0.0, 1.0), dry) < nothing);
        // Mended, and the list as long as it was.
        install (s);
        s.binder->lookForPluginsAgain();
        edit ("Two");
        CHECK (loaded() && peakOf (made (s, 512, 0.0, 1.0)) == 0.0f);
        s.run ("auto.remove Tone 1.gain");
        s.apply();
        CHECK (peakOf (made (s, 512, 0.0, 1.0)) > 0.05f);
    });
}

/** What 64 tracks with 8 lanes of 1,000 points each add to a block, as a
    share of its time: on all the cores, as the app plays, or on one. */
static double lanesAdd (bool oneCore)
{
    const auto make = [oneCore] (bool lanes)
    {
        auto s = oneCore ? std::make_unique<Stage> (std::make_unique<OneThread>()) : std::make_unique<Stage>();
        s->run ("track.delete Tone");
        s->run ("track.add aux Room");
        for (int t = 0; t < 64; ++t)
        {
            const auto on = "T" + juce::String (t);
            for (const juce::String l : { "track.add audio " + on, "clip.add " + on + " tone 0s 8s", "send.set " + on + " Room -12",
                                          "insert.add " + on + " utility", "insert.add " + on + " compressor" })
                s->run (l);
            for (const juce::String k : { "fader", "pan", "mute", "send:Room", "1.gain", "1.width", "2.threshold", "2.ratio" })
            {
                // Points 8 ms apart: hundreds of them go by in what's timed.
                // A command has room for some of them at a time.
                juce::String line;
                for (int i = 0; i < 1000; ++i)
                {
                    const auto v = k == "mute"    ? juce::String (i % 50 == 0 ? "on" : "off")
                                 : k == "pan"     ? "L" + juce::String (i * 13 % 90)
                                 : k == "2.ratio" ? juce::String (1 + i % 9)
                                 : k == "1.width" ? juce::String (i * 7 % 200)
                                                  : "-" + juce::String (i * 7 % 40);
                    line << (i % 200 > 0 ? juce::String (",") : "auto.draw " + on + " " + k + " ") << juce::String (i * 0.008, 3) << "s=" << v << (i % 3 ? ":s-curve" : ":linear");
                    if (i % 200 == 199)
                        s->run (std::exchange (line, {}));
                }
                if (! lanes)
                    s->run ("auto.on " + on + " " + k + " off");
            }
        }
        CHECK (s->song->nodes().size() == 65);
        s->bind();
        s->play (false);
        return s;
    };
    const auto plain = make (false), moving = make (true);
    const auto timed = [] (Stage& s)
    {
        const auto t0 = nowMs();
        s.sound();
        return nowMs() - t0;
    };
    // Block by block in turns: a computer that changes its speed does it
    // to both. The middle one, so a hiccup counts for nothing.
    std::vector<double> without, more;
    for (int i = 0; i < 1200; ++i)
    {
        const bool first = i % 2 == 0;
        const auto a = timed (first ? *plain : *moving), b = timed (first ? *moving : *plain);
        without.push_back (first ? a : b);
        more.push_back (first ? b - a : a - b);
    }
    std::sort (without.begin(), without.end());
    std::sort (more.begin(), more.end());
    const auto of = 1000.0 * block / rate, share = more[more.size() / 2] / of;
    std::cout << "  " << (oneCore ? "one core: " : "all cores: ") << without[without.size() / 2] << " ms a block without lanes, and they add "
              << share * of << " ms, " << 100.0 * share << "% of its " << of << "\n";
    return share;
}

/** ADR-0014's budget: like the others, in an optimised build and alone. */
static void howLittle()
{
    run ("budget: 64 tracks with 8 lanes of 1,000 points each add under 5% of a 256-sample block", []
    {
        CHECK (lanesAdd (false) < 0.05 * perfSlack());
        lanesAdd (true); // to see what they cost, not what's left of a block
    });
}

static void theirNames()
{
    run ("an installed plugin's settings are listed, and the one moved in its window is told", []
    {
        Stage s;
        install (s);
        lines (s, { "insert.add Tone \"ext:BLTest:Test Gain\"" });
        s.bind();
        const auto id = bl::toJuce (s.binder->getSong().nodes()[0].id);
        const auto all = s.binder->pluginSettings (id, 0);
        juce::StringArray names;
        for (const auto& x : all)
            names.add (x.id + "=" + x.name);
        CHECK (names.contains ("gain=Gain") && names.contains ("flip=Flip"));
        CHECK (s.binder->pluginSettings (id, 1).empty() && s.binder->pluginSettings ("nobody", 0).empty());

        juce::StringArray told;
        s.binder->onTouched = [&] (const juce::String& node, int slot, const juce::String& p) { told.add (node + " " + juce::String (slot) + " " + p); };
        auto* const plugin = s.binder->insertPlugin (0, 0);
        auto* const ext = dynamic_cast<te::ExternalPlugin*> (plugin);
        CHECK (ext != nullptr);
        auto* const gain = ext->getAudioPluginInstance()->getParameters()[0];
        // Told by message, some of which send another: until those that are
        // waiting now have come, a few times over.
        const auto messages = []
        {
            for (int i = 0; i < 4; ++i)
            {
                auto come = std::make_shared<bool> (false);
                juce::MessageManager::callAsync ([come] { *come = true; });
                while (! *come)
                    juce::MessageManager::getInstance()->runDispatchLoopUntil (1);
            }
        };
        const auto turn = [&] (float to) { gain->setValueNotifyingHost (to); s.settle(); messages(); };
        // Changed with its window shut, it wasn't anyone's hand.
        turn (0.5f);
        CHECK (told.isEmpty());
        s.binder->isWindowOpen = [] (te::Plugin&) { return true; };
        turn (0.7f);
        CHECK (told.size() > 0 && told[0] == id + " 0 gain");
        // It may say everything again, with nothing moved.
        told.clear();
        for (auto* p : ext->getAudioPluginInstance()->getParameters())
            p->sendValueChangedMessageToListeners (p->getValue());
        messages();
        CHECK (told.isEmpty());
        // A song played from its lane isn't a hand either, even if the
        // plugin says it was moved.
        s.run ("auto.draw Tone 1.gain 0s=0,2s=1");
        s.apply();
        s.start();
        s.sound (40);
        gain->setValueNotifyingHost (gain->getValue());
        messages();
        CHECK (told.isEmpty());
        CHECK (gain->getValue() > 0.0f && gain->getValue() < 0.5f); // it did follow
    });
}

void automatingTests()
{
    ourFader();
    theirNames();
    lanesPlay();
    othersFollow();
    if (fromEnvironment ("BL_BUDGET", 0) > 0)
        howLittle();
}
