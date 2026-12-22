// Backline C++ tests: the Rust bridge, the CRDT → Tracktion binding (golden),
// the real-time allocation guard, the crash reporter and metrics.
// Run: BacklineTests [--update-golden]
// SPDX-License-Identifier: GPL-3.0-or-later

#include "BacklineEngine.h"
#include "BuiltInPlugins.h"
#include "CrashReporter.h"
#include "EditBinder.h"
#include "InstrumentPlugin.h"
#include "MidiInputs.h"
#include "MatchPlugin.h"
#include "RealtimeGuard.h"
#include "SessionState.h"
#include "Transport.h"
#include "DevNotes.h"
#include "ClipGainPlugin.h"
#include "DspPlugin.h"
#include "PreviewPlugin.h"

#include <atomic>
#include <functional>
#include <iostream>
#include <limits>
#include <thread>

namespace te = tracktion;

namespace
{
int failures = 0;
int checks = 0;
bool updateGolden = false;
/** `--only text`: just the tests with this in their name (while working). */
juce::String only;

void check (bool ok, const char* what, const char* file, int line)
{
    ++checks;
    if (! ok)
    {
        ++failures;
        std::cerr << "  FAIL " << file << ":" << line << ": " << what << "\n";
    }
}
#define CHECK(x) check ((x), #x, __FILE__, __LINE__)

void run (const char* name, const std::function<void()>& fn)
{
    if (only.isNotEmpty() && ! juce::String (name).containsIgnoreCase (only))
        return;
    std::cout << "[ RUN  ] " << name << "\n";
    const int before = failures;
    try { fn(); }
    catch (const std::exception& e) { ++failures; std::cerr << "  EXCEPTION: " << e.what() << "\n"; }
    std::cout << (failures == before ? "[  OK  ] " : "[ FAIL ] ") << name << "\n";
}

struct HeadlessBehaviour : bl::EngineBehaviour
{
    bool autoInitialiseDeviceManager() override { return false; }
};


/** A test plugin: delays by `delay` samples (and says so, so the engine
    compensates), and can flip polarity. */
class DelayInvertPlugin : public te::Plugin
{
public:
    static const char* getPluginName() { return "BL test delay"; }
    static inline const char* xmlTypeName = "bl_test_delay";

    explicit DelayInvertPlugin (te::PluginCreationInfo info) : te::Plugin (info) {}
    ~DelayInvertPlugin() override { notifyListenersOfDeletion(); }

    juce::String getName() const override              { return getPluginName(); }
    juce::String getPluginType() override               { return xmlTypeName; }
    juce::String getSelectableDescription() override    { return getName(); }
    int delaySamples() const                            { return (int) state.getProperty ("delay", 0); }
    bool inverts() const                                { return (bool) state.getProperty ("invert", false); }
    double getLatencySeconds() override                 { return rate > 0 ? delaySamples() / rate : 0.0; }

    void initialise (const te::PluginInitialisationInfo& info) override
    {
        rate = info.sampleRate;
        line.setSize (2, juce::jmax (1, delaySamples()));
        line.clear();
        pos = 0;
    }
    void deinitialise() override {}

    void applyToBuffer (const te::PluginRenderContext& fc) override
    {
        if (fc.destBuffer == nullptr)
            return;
        const int d = delaySamples();
        const float sign = inverts() ? -1.0f : 1.0f;
        for (int ch = 0; ch < fc.destBuffer->getNumChannels(); ++ch)
        {
            auto* x = fc.destBuffer->getWritePointer (ch, fc.bufferStartSample);
            auto* l = line.getWritePointer (juce::jmin (ch, 1));
            int p = pos;
            for (int i = 0; i < fc.bufferNumSamples; ++i)
            {
                float in = x[i];
                if (d > 0)
                {
                    float out = l[p];
                    l[p] = in;
                    p = (p + 1) % d;
                    in = out; // a line of d cells: exactly d samples late
                }
                x[i] = sign * in;
            }
            if (ch == fc.destBuffer->getNumChannels() - 1)
                pos = p;
        }
    }

private:
    double rate = 0;
    juce::AudioBuffer<float> line;
    int pos = 0;
};

/** A mono test tone, written as a WAV file. */
void writeTone (const juce::File& f, double rate, double hz, double seconds, double phase = 0.0)
{
    juce::WavAudioFormat wav;
    std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (f), rate, 1, 24, {}, 0));
    juce::AudioBuffer<float> b (1, (int) (rate * seconds));
    for (int i = 0; i < b.getNumSamples(); ++i)
        b.setSample (0, i, 0.25f * (float) std::sin (2.0 * juce::MathConstants<double>::pi * hz * i / rate + phase));
    w->writeFromAudioSampleBuffer (b, 0, b.getNumSamples());
}

/** A stereo test tone with sound on the left only, written as a WAV file. */
void writeLeftOnly (const juce::File& f, double rate, double hz, double seconds)
{
    juce::WavAudioFormat wav;
    std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (f), rate, 2, 24, {}, 0));
    juce::AudioBuffer<float> b (2, (int) (rate * seconds));
    b.clear();
    for (int i = 0; i < b.getNumSamples(); ++i)
        b.setSample (0, i, 0.25f * (float) std::sin (2.0 * juce::MathConstants<double>::pi * hz * i / rate));
    w->writeFromAudioSampleBuffer (b, 0, b.getNumSamples());
}

/** The biggest difference between left and right. */
float sideOf (const juce::AudioBuffer<float>& b)
{
    float m = 0;
    if (b.getNumChannels() >= 2)
        for (int i = 0; i < b.getNumSamples(); ++i)
            m = juce::jmax (m, std::abs (b.getSample (0, i) - b.getSample (1, i)));
    return m;
}

/** The sample rate of the last offline render. */
double lastRenderRate = 0;

/** Render the whole Edit offline and read it back. */
juce::AudioBuffer<float> render (te::Edit& edit, double& millis)
{
    juce::TemporaryFile out (".wav");
    const auto t0 = juce::Time::getMillisecondCounterHiRes();
    te::Renderer::renderToFile (edit, out.getFile(), false);
    millis = juce::Time::getMillisecondCounterHiRes() - t0;
    juce::AudioFormatManager fm;
    fm.registerBasicFormats();
    std::unique_ptr<juce::AudioFormatReader> r (fm.createReaderFor (out.getFile()));
    juce::AudioBuffer<float> b;
    if (r != nullptr)
    {
        lastRenderRate = r->sampleRate;
        b.setSize ((int) r->numChannels, (int) r->lengthInSamples);
        r->read (&b, 0, (int) r->lengthInSamples, 0, true, true);
    }
    return b;
}

float peakOf (const juce::AudioBuffer<float>& b)
{
    float m = 0;
    for (int c = 0; c < b.getNumChannels(); ++c)
        m = juce::jmax (m, b.getMagnitude (c, 0, b.getNumSamples()));
    return m;
}

int nodeIndex (const bl::Project& p, const char* name)
{
    auto nodes = p.nodes();
    for (size_t i = 0; i < nodes.size(); ++i)
        if (bl::toJuce (nodes[i].name) == name)
            return (int) i;
    return -1;
}

juce::File goldenDir()  { return juce::File (BL_GOLDEN_DIR); }

void compareGolden (const juce::String& name, const juce::String& actual)
{
    auto f = goldenDir().getChildFile (name);
    if (updateGolden || ! f.existsAsFile())
    {
        const bool missing = ! f.existsAsFile();
        f.replaceWithText (actual);
        std::cout << "  wrote golden " << f.getFullPathName() << "\n----- golden begin -----\n" << actual << "----- golden end -----\n";

        // On CI a missing golden is a failure: review the uploaded file and commit it.
        if (missing && ! updateGolden && juce::SystemStats::getEnvironmentVariable ("CI", {}).isNotEmpty())
            check (false, "golden file exists (new one written; review and commit it)", __FILE__, __LINE__);
        return;
    }
    auto expected = f.loadFileAsString().replace ("\r\n", "\n");
    if (expected != actual)
    {
        std::cerr << "  golden mismatch for " << name << "\n--- expected\n" << expected << "--- actual\n" << actual;
        check (false, "golden matches", __FILE__, __LINE__);
    }
    else
    {
        check (true, "golden matches", __FILE__, __LINE__);
    }
}
} // namespace

int main (int argc, char** argv)
{
    for (int i = 1; i < argc; ++i)
    {
        if (juce::String (argv[i]) == "--update-golden")
            updateGolden = true;
        if (juce::String (argv[i]) == "--only" && i + 1 < argc)
            only = argv[++i];
    }

    juce::ScopedJuceInitialiser_GUI juceInit;
    bl::metrics_warm_up();

    run ("bridge: demo project round trip", []
    {
        auto p = bl::project_demo();
        auto nodes = p->nodes();
        CHECK (nodes.size() == 11);
        CHECK (bl::toJuce (nodes[0].name) == "Drums");
        CHECK (nodes[4].depth == 2 && nodes[4].parent == 3);

        p->set_fader_db (rust::Str (nodes[1].id.data(), nodes[1].id.size()), -6.0);
        p->save_version ("first", 1);
        auto bytes = p->save();
        auto q = bl::project_load (rust::Slice<const uint8_t> (bytes.data(), bytes.size()));
        CHECK (q->nodes()[1].fader_db == -6.0);
        CHECK (q->version_names().size() == 1);
        CHECK (q->undo() == false); // a freshly loaded project has no undo history for this user
    });

    run ("bridge: project folder save, crash, recover, save as", []
    {
        juce::TemporaryFile tmp (".backline");
        auto folder = tmp.getFile();
        auto path = folder.getFullPathName();

        auto p = bl::project_create_at (bl::toRust (path), "Song");
        CHECK (p->is_on_disk());
        CHECK (folder.getChildFile ("Audio Files").isDirectory());
        auto stack = p->add_node ("", "summing_stack", "Drums");
        p->add_node (rust::Str (stack.data(), stack.size()), "audio_track", "Kick");
        p->save_to_disk();

        bool threw = false;
        try { p->add_node ("", "kazoo", "x"); } catch (const std::exception&) { threw = true; }
        CHECK (threw); // Rust errors arrive as C++ exceptions

        juce::Thread::sleep (20);
        p->add_node ("", "audio_track", "Late idea");
        p->autosave (juce::Time::currentTimeMillis());

        // While it's open, a second copy of Backline is refused.
        bool refused = false;
        try { bl::project_open_at (bl::toRust (path)); } catch (const std::exception&) { refused = true; }
        CHECK (refused);

        p->abandon_session(); // simulate a crash: the OS drops the lock, the lock file stays

        auto q = bl::project_open_at (bl::toRust (path));
        CHECK (q->previous_session_unclean());
        auto autosave = q->newer_autosave();
        CHECK (! autosave.empty());
        CHECK (q->nodes().size() == 2);
        q->recover_autosave (rust::Str (autosave.data(), autosave.size()));
        CHECK (q->nodes().size() == 3);
        q->close_session();

        auto r = bl::project_open_at (bl::toRust (path));
        CHECK (! r->previous_session_unclean());
        CHECK (r->nodes().size() == 3);
        r->close_session();

        // Save As on an untitled project keeps its contents.
        juce::TemporaryFile tmp2 (".backline");
        auto demo = bl::project_demo();
        demo->save_as (bl::toRust (tmp2.getFile().getFullPathName()));
        CHECK (demo->is_on_disk());
        demo->close_session();
        CHECK (bl::project_open_at (bl::toRust (tmp2.getFile().getFullPathName()))->nodes().size() == 11);

        folder.deleteRecursively();
        tmp2.getFile().deleteRecursively();
    });

    run ("binder: demo project builds the expected Tracktion edit (golden)", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto edit = bl::createBindableEdit (engine);
        bl::EditBinder binder (*edit);

        auto p = bl::project_demo();
        auto nodes = p->nodes();
        p->set_fader_db (rust::Str (nodes[10].id.data(), nodes[10].id.size()), -3.5);
        binder.rebuild (*p);

        CHECK (binder.getNumBoundTracks() == 11);
        CHECK (dynamic_cast<te::FolderTrack*> (binder.trackForNode (0)) != nullptr);
        CHECK (dynamic_cast<te::FolderTrack*> (binder.trackForNode (0))->isSubmixFolder());
        CHECK (binder.trackForNode (4)->getParentFolderTrack() == binder.trackForNode (3));

        compareGolden ("demo_edit.txt", bl::EditBinder::describe (*edit));

        // Rebuilding is idempotent.
        auto first = bl::EditBinder::describe (*edit);
        binder.rebuild (*p);
        CHECK (bl::EditBinder::describe (*edit) == first);
    });

    run ("binder: clip fades and gain reach the engine", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto edit = bl::createBindableEdit (engine);
        bl::EditBinder binder (*edit);

        auto p = bl::project_demo();
        const double rate = (double) p->sample_rate();
        p->run_command ("clip.fade \"Kick In#1\" in 4800 --shape linear", 0);
        p->run_command ("clip.fade \"Kick In#1\" out 9600 --shape s-curve", 0);
        p->run_command ("clip.gain \"Kick In#1\" -4", 0);

        // Thirty seconds of silence stands in for every asset.
        juce::TemporaryFile wav (".wav");
        {
            juce::WavAudioFormat format;
            std::unique_ptr<juce::AudioFormatWriter> w (format.createWriterFor (
                new juce::FileOutputStream (wav.getFile()), rate, 1, 16, {}, 0));
            CHECK (w != nullptr);
            juce::AudioBuffer<float> silence (1, (int) rate);
            silence.clear();
            for (int s = 0; s < 30; ++s)
                w->writeFromAudioSampleBuffer (silence, 0, silence.getNumSamples());
        }
        binder.rebuild (*p, [&] (const juce::String&) { return wav.getFile(); });
        CHECK (binder.getNumBoundClips() > 0);

        auto kick = dynamic_cast<te::AudioTrack*> (binder.trackForNode (1));
        CHECK (kick != nullptr && kick->getClips().size() >= 1);
        auto clip = dynamic_cast<te::AudioClipBase*> (kick->getClips().getFirst());
        CHECK (clip != nullptr);
        CHECK (std::abs (clip->getFadeIn().inSeconds() - 4800.0 / rate) < 1.0e-6);
        CHECK (std::abs (clip->getFadeOut().inSeconds() - 9600.0 / rate) < 1.0e-6);
        CHECK (clip->getFadeInType() == te::AudioFadeCurve::linear);
        CHECK (clip->getFadeOutType() == te::AudioFadeCurve::sCurve);
        CHECK (std::abs (clip->getGainDB() + 4.0f) < 1.0e-4f);

        CHECK (bl::EditBinder::fadeCurve ("convex") == te::AudioFadeCurve::convex);
        CHECK (bl::EditBinder::fadeCurve ("concave") == te::AudioFadeCurve::concave);
        CHECK (bl::EditBinder::fadeCurve ("") == te::AudioFadeCurve::convex);
        CHECK (bl::EditBinder::fadeCurve ("logarithmic?") == te::AudioFadeCurve::convex);
    });

    run ("mono on a track and on the master sums left and right", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile a (".wav");
        writeLeftOnly (a.getFile(), 48000, 440, 1.0);
        auto resolve = [&] (const juce::String&) { return a.getFile(); };
        auto p = bl::project_new();
        for (auto line : { "track.add audio A", "clip.add A a 0 48000" })
            p->run_command (line, 0);

        auto renderNow = [&] (juce::String& described)
        {
            auto e = bl::createBindableEdit (engine);
            bl::EditBinder b (*e);
            b.rebuild (*p, resolve);
            described = bl::EditBinder::describe (*e);
            double ms = 0;
            return render (*e, ms);
        };
        juce::String d;
        auto stereo = renderNow (d);
        CHECK (sideOf (stereo) > 0.1f); // left only: plainly not mono
        CHECK (! d.contains ("mono"));

        p->run_command ("mono A on", 0);
        auto trackMono = renderNow (d);
        CHECK (sideOf (trackMono) < 1.0e-6f);
        CHECK (peakOf (trackMono) > 0.05f);
        CHECK (d.contains (" mono |fader|")); // before the fader, so pan still places it

        // Pan the mono track hard left: the master mono puts it back in the middle.
        p->run_command ("pan.set A -1", 0);
        auto panned = renderNow (d);
        CHECK (sideOf (panned) > 0.05f);
        p->run_command ("master.mono on", 0);
        auto masterMono = renderNow (d);
        CHECK (sideOf (masterMono) < 1.0e-6f);
        CHECK (d.contains ("master mono\n"));

        // Off again: the master's mono goes away on the next rebuild.
        p->run_command ("master.mono off", 0);
        renderNow (d);
        CHECK (! d.contains ("master mono"));
    });

    run ("smart meters read a track and the master after a render", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile a (".wav");
        writeTone (a.getFile(), 48000, 1000, 2.0); // 0.25 peak: -12 dBFS
        auto p = bl::project_new();
        for (auto line : { "track.add audio Tone", "track.add audio Silent", "clip.add Tone a 0 96000" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        CHECK (! b.meterForNode (0).live);
        b.rebuild (*p, [&] (const juce::String&) { return a.getFile(); });
        double ms = 0;
        render (*e, ms);

        const auto tone = b.meterForNode ((size_t) nodeIndex (*p, "Tone"));
        const auto silent = b.meterForNode ((size_t) nodeIndex (*p, "Silent"));
        const auto master = b.masterMeter();
        std::cout << "  meters: tone peak " << tone.peak_db << " dB, " << tone.momentary_lufs << " LUFS; master true peak max "
                  << master.true_peak_max_db << " dBTP, integrated " << master.integrated_lufs << " LUFS\n";
        CHECK (tone.live && master.live);
        CHECK (tone.peak_hold_db > -20.0 && tone.peak_hold_db < -6.0); // -12 dBFS less the centre pan law
        CHECK (tone.integrated_lufs > -30.0 && tone.integrated_lufs < -10.0);
        CHECK (silent.peak_hold_db < -100.0);
        CHECK (master.true_peak_max_db > -20.0 && master.true_peak_max_db < -6.0);
        CHECK (! b.meterForNode (99).live);
        CHECK (! bl::EditBinder::describe (*e).contains ("Meter")); // taps stay out of the golden description

        // The master fader comes before the master's meter: -6 dB reads 6 dB lower.
        p->run_command ("master.fader -6", 0);
        b.rebuild (*p, [&] (const juce::String&) { return a.getFile(); });
        render (*e, ms);
        const auto quieter = b.masterMeter();
        std::cout << "  master at -6 dB: true peak max " << quieter.true_peak_max_db << " dBTP\n";
        CHECK (std::abs ((master.true_peak_max_db - quieter.true_peak_max_db) - 6.0) < 0.3);

        // Pre-fader: the track's meter ignores its fader; post (the default) follows it.
        const auto ti = (size_t) nodeIndex (*p, "Tone");
        auto peakAt = [&] (const char* fader, const char* where)
        {
            p->run_command (fader, 0);
            p->run_command (where, 0);
            b.rebuild (*p, [&] (const juce::String&) { return a.getFile(); });
            render (*e, ms);
            return b.meterForNode (ti).peak_hold_db;
        };
        const auto post0 = peakAt ("fader.set Tone 0", "track.meter Tone post");
        const auto post10 = peakAt ("fader.set Tone -10", "track.meter Tone post");
        const auto pre10 = peakAt ("fader.set Tone -10", "track.meter Tone pre");
        const auto pre0 = peakAt ("fader.set Tone 0", "track.meter Tone pre");
        const auto back = peakAt ("fader.set Tone -10", "track.meter Tone post");
        std::cout << "  track meter: post " << post0 << " / " << post10 << " dB at 0 / -10; pre " << pre0 << " / " << pre10 << "\n";
        CHECK (std::abs ((post0 - post10) - 10.0) < 0.3);
        CHECK (std::abs (pre0 - pre10) < 0.3);
        CHECK (std::abs (back - post10) < 0.3);
        CHECK (! bl::EditBinder::describe (*e).contains ("Meter"));
    });

    run ("built-in inserts change the sound, bypass, and generate", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile a (".wav");
        writeTone (a.getFile(), 48000, 1000, 2.0); // -12 dBFS peak
        auto p = bl::project_new();
        for (auto line : { "track.add audio Tone", "track.add audio Gen", "clip.add Tone a 0 96000",
                           "insert.add Tone utility", "insert.set Tone 1 gain -6",
                           "insert.add Tone limiter", "insert.set Tone 2 gain 18", "insert.set Tone 2 ceiling -3",
                           "insert.add Gen tone", "insert.set Gen 1 level -20" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [&] (const juce::String&) { return a.getFile(); };
        b.rebuild (*p, resolve);
        const auto described = bl::EditBinder::describe (*e);
        CHECK (described.contains ("utility limiter |fader|"));
        double ms = 0;
        render (*e, ms);
        const int tone = nodeIndex (*p, "Tone"), gen = nodeIndex (*p, "Gen");
        auto r = b.meterForNode ((size_t) tone);
        auto g = b.meterForNode ((size_t) gen);
        std::cout << "  inserts: -12 tone, -6 dB then +18 into a -3 ceiling: " << r.peak_hold_db
                  << " dB; generator at -20: " << g.peak_hold_db << " dB\n";
        CHECK (r.peak_hold_db < -3.0 && r.peak_hold_db > -4.5);
        CHECK (g.peak_hold_db > -21.0 && g.peak_hold_db < -19.0);
        // The limiter's gain reduction reaches the strip's readout.
        std::cout << "  limiter GR: " << b.reductionFor ((size_t) tone, 1) << " dB\n";
        CHECK (b.reductionFor ((size_t) tone, 1) < -1.0f);
        CHECK (b.reductionFor ((size_t) tone, 0) == 0.0f);
        CHECK (b.reductionFor ((size_t) tone, 99) == 0.0f && b.reductionFor (9999, 0) == 0.0f);

        // Bypass the limiter: just the utility's -6 dB, so -18 at the meter.
        p->run_command ("insert.bypass Tone 2 on", 0);
        b.rebuild (*p, resolve);
        CHECK (bl::EditBinder::describe (*e).contains ("limiter(bypassed)"));
        render (*e, ms);
        r = b.meterForNode ((size_t) tone);
        std::cout << "  limiter bypassed: " << r.peak_hold_db << " dB\n";
        CHECK (std::abs (r.peak_hold_db + 18.0) < 0.5);

        // Plain folder stacks get no inserts (Tracktion would make them sum).
        p->run_command ("track.add folder Box", 0);
        p->run_command ("insert.add Box utility", 0);
        b.rebuild (*p, resolve);
        CHECK (! bl::EditBinder::describe (*e).contains ("folder \"Box\" utility"));
    });

    run ("engine effects take their settings; a missing Stripline passes sound through", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile a (".wav");
        writeTone (a.getFile(), 48000, 1000, 2.0); // -12 dBFS peak
        auto p = bl::project_new();
        for (auto line : { "track.add audio Eq", "clip.add Eq a 0 96000",
                           "insert.add Eq eq", "insert.set Eq 1 midFreq1 1000", "insert.set Eq 1 midGain1 6",
                           "track.add audio Strip", "clip.add Strip a 0 96000", "insert.add Strip stripline",
                           "track.add audio Verb", "clip.add Verb a 0 96000", "insert.add Verb reverb",
                           "insert.add Verb delay", "insert.add Verb chorus", "insert.add Verb phaser" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [&] (const juce::String&) { return a.getFile(); };
        b.rebuild (*p, resolve);
        double ms = 0;
        render (*e, ms);
        const auto eq = b.meterForNode ((size_t) nodeIndex (*p, "Eq"));
        const auto strip = b.meterForNode ((size_t) nodeIndex (*p, "Strip"));
        const auto verb = b.meterForNode ((size_t) nodeIndex (*p, "Verb"));
        std::cout << "  -12 tone through a +6 dB bell at 1 kHz: " << eq.peak_hold_db
                  << " dB; Stripline not installed: " << strip.peak_hold_db
                  << " dB; reverb, delay, chorus, phaser: " << verb.peak_hold_db << " dB\n";
        CHECK (eq.peak_hold_db > -7.5 && eq.peak_hold_db < -4.5);
        CHECK (std::abs (strip.peak_hold_db + 12.0) < 0.3);
        CHECK (verb.live && std::isfinite (verb.peak_hold_db) && verb.peak_hold_db > -40.0);
    });

    run ("gain match trims a louder insert back to the dry loudness; delta of a gain is silence", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile a (".wav");
        writeTone (a.getFile(), 48000, 1000, 14.0); // -12 dBFS peak
        auto p = bl::project_new();
        for (auto line : { "track.add audio Up", "clip.add Up a 0 672000",
                           "insert.add Up utility", "insert.set Up 1 gain 6", "insert.match Up 1 on",
                           "track.add audio Delta", "clip.add Delta a 0 672000",
                           "track.add audio Dry", "clip.add Dry a 0 672000",
                           "insert.add Delta utility", "insert.set Delta 1 gain 6",
                           "insert.match Delta 1 on", "insert.delta Delta 1 on" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        b.rebuild (*p, [&] (const juce::String&) { return a.getFile(); });
        double ms = 0;
        render (*e, ms);
        const auto up = b.meterForNode ((size_t) nodeIndex (*p, "Up"));
        const auto delta = b.meterForNode ((size_t) nodeIndex (*p, "Delta"));
        const auto dry = b.meterForNode ((size_t) nodeIndex (*p, "Dry"));
        std::cout << "  +6 dB insert, matched, after 14 s: " << up.rms_db
                  << " dB RMS (dry " << dry.rms_db << "); its delta: " << delta.rms_db << " dB RMS\n";
        CHECK (std::abs (up.rms_db - dry.rms_db) < 0.5);
        CHECK (delta.rms_db < -40.0);
    });

    run ("M4: gain match works around a plugin Backline doesn't run (the engine's EQ stands in for a third-party one)", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile a (".wav");
        writeTone (a.getFile(), 48000, 1000, 14.0); // -12 dBFS peak
        auto p = bl::project_new();
        for (auto line : { "track.add audio Up", "clip.add Up a 0 672000", "insert.add Up eq",
                           "insert.set Up 1 midFreq1 1000", "insert.set Up 1 midGain1 6", "insert.match Up 1 on",
                           "track.add audio Loud", "clip.add Loud a 0 672000", "insert.add Loud eq",
                           "insert.set Loud 1 midFreq1 1000", "insert.set Loud 1 midGain1 6",
                           "track.add audio Off", "clip.add Off a 0 672000", "insert.add Off eq",
                           "insert.set Off 1 midFreq1 1000", "insert.set Off 1 midGain1 6",
                           "insert.match Off 1 on", "insert.bypass Off 1 on",
                           "track.add audio Dry", "clip.add Dry a 0 672000" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        b.rebuild (*p, [&] (const juce::String&) { return a.getFile(); });
        int taps = 0;
        for (auto* t : te::getAudioTracks (*e))
            for (auto* pl : t->pluginList)
                taps += dynamic_cast<bl::MatchPlugin*> (pl) != nullptr;
        CHECK (taps == 4); // a tap and a trim on Up and on Off, none on Loud
        double ms = 0;
        render (*e, ms);
        const auto up = b.meterForNode ((size_t) nodeIndex (*p, "Up")).rms_db;
        const auto loud = b.meterForNode ((size_t) nodeIndex (*p, "Loud")).rms_db;
        const auto off = b.meterForNode ((size_t) nodeIndex (*p, "Off")).rms_db;
        const auto dry = b.meterForNode ((size_t) nodeIndex (*p, "Dry")).rms_db;
        std::cout << "  engine EQ +6 dB at 1 kHz: unmatched " << loud << ", matched " << up
                  << ", bypassed " << off << ", dry " << dry << " dB RMS\n";
        CHECK (loud - dry > 4.0);
        CHECK (std::abs (up - dry) < 0.5);
        CHECK (std::abs (off - dry) < 0.1);
    });

    run ("ADR-0006: an installed plugin keeps its state and window across edits, saves and reopening (the engine's EQ stands in)", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto dir = juce::File::createTempFile ("") .getSiblingFile ("bl-state-" + juce::String (juce::Random::getSystemRandom().nextInt64()));
        auto p = bl::project_create_at (bl::toRust (dir.getFullPathName()), "State");
        for (auto line : { "track.add audio Vox", "insert.add Vox utility", "insert.add Vox eq", "insert.add master eq" })
            p->run_command (line, 0);
        const auto vox = bl::toJuce (p->nodes()[(size_t) nodeIndex (*p, "Vox")].id);
        auto loadFrom = [&] (bl::Project& proj)
        {
            return [&proj] (const juce::String& hash)
            {
                juce::MemoryBlock mb;
                try { auto v = proj.plugin_state (bl::toRust (hash)); mb.append (v.data(), v.size()); } catch (...) {}
                return mb;
            };
        };
        auto gain = [] (te::Plugin* pl)
        {
            return pl != nullptr ? (float) (double) pl->state.getProperty ("midGain1", 0.0) : -999.0f;
        };
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        b.keepEngineEffectStates = true;
        b.setStateLoader (loadFrom (*p));
        b.rebuild (*p);
        CHECK (b.getNumKeptPlugins() == 2);
        // Turned in its own window: not in the song.
        auto* eq = b.keptPlugin (vox, 1);
        CHECK (eq != nullptr);
        CHECK (b.keptPlugin ("master", 1) != nullptr);
        if (eq == nullptr || b.keptPlugin ("master", 1) == nullptr)
            return;
        eq->state.setProperty ("midGain1", 7.0, nullptr);
        b.keptPlugin ("master", 1)->state.setProperty ("midGain1", -4.0, nullptr);
        // Any edit rebuilds the engine; a new plugin before it doesn't swap states.
        p->run_command ("insert.add Vox eq 1", 0);
        b.rebuild (*p);
        std::cout << "  kept " << b.getNumKeptPlugins() << ": vox 0 " << gain (b.keptPlugin (vox, 0)) << ", vox 2 " << gain (b.keptPlugin (vox, 2))
                  << ", master " << gain (b.keptPlugin ("master", 1)) << "\n";
        CHECK (std::abs (gain (b.keptPlugin (vox, 2)) - 7.0f) < 0.01f);
        CHECK (std::abs (gain (b.keptPlugin (vox, 0))) < 0.01f); // the new one is at its defaults
        CHECK (std::abs (gain (b.keptPlugin ("master", 1)) + 4.0f) < 0.01f);
        // Saved: kept in the song by hash, not as an undo step.
        int kept = 0;
        for (const auto& s : b.collectPluginStates())
        {
            auto h = p->save_plugin_state (bl::toRust (s.nodeId), s.slot,
                rust::Slice<const std::uint8_t> ((const std::uint8_t*) s.bytes.getData(), s.bytes.getSize()));
            b.noteKeptHash (s.nodeId, s.slot, bl::toJuce (h));
            ++kept;
        }
        CHECK (kept == 3);
        CHECK (dir.getChildFile ("Plugin States").getNumberOfChildFiles (juce::File::findFiles) >= 2);
        p->save_to_disk();
        p->undo();
        CHECK (p->nodes()[(size_t) nodeIndex (*p, "Vox")].inserts.size() == 2); // undo took the added EQ, not a state
        p->redo();
        // A Version restored brings back its states, over what's in memory.
        auto keepAll = [&]
        {
            for (const auto& s : b.collectPluginStates())
                b.noteKeptHash (s.nodeId, s.slot, bl::toJuce (p->save_plugin_state (bl::toRust (s.nodeId), s.slot,
                    rust::Slice<const std::uint8_t> ((const std::uint8_t*) s.bytes.getData(), s.bytes.getSize()))));
        };
        b.rebuild (*p);
        const auto version = p->save_version ("seven", 0);
        b.keptPlugin (vox, 2)->state.setProperty ("midGain1", 9.0, nullptr);
        keepAll();
        b.rebuild (*p);
        CHECK (std::abs (gain (b.keptPlugin (vox, 2)) - 9.0f) < 0.01f);
        p->restore_version (version, 0);
        b.rebuild (*p);
        CHECK (std::abs (gain (b.keptPlugin (vox, 2)) - 7.0f) < 0.01f);
        p->save_to_disk();
        p->close_session();
        // Reopened on a fresh engine: states come from the song.
        auto q = bl::project_open_at (bl::toRust (dir.getFullPathName()));
        auto e2 = bl::createBindableEdit (engine);
        bl::EditBinder b2 (*e2);
        b2.keepEngineEffectStates = true;
        b2.setStateLoader (loadFrom (*q));
        b2.rebuild (*q);
        CHECK (std::abs (gain (b2.keptPlugin (vox, 2)) - 7.0f) < 0.01f);
        CHECK (std::abs (gain (b2.keptPlugin ("master", 1)) + 4.0f) < 0.01f);
        // A damaged state file: the plugin opens at its defaults, nothing breaks.
        for (auto f : dir.getChildFile ("Plugin States").findChildFiles (juce::File::findFiles, false))
            f.replaceWithText ("not a state");
        auto e3 = bl::createBindableEdit (engine);
        bl::EditBinder b3 (*e3);
        b3.keepEngineEffectStates = true;
        b3.setStateLoader (loadFrom (*q));
        b3.rebuild (*q);
        CHECK (std::abs (gain (b3.keptPlugin (vox, 2))) < 0.01f);
        // A loader handing back garbage or another plugin's tree is ignored.
        b3.setStateLoader ([] (const juce::String&) { juce::MemoryBlock m; m.append ("\x01\x02garbage", 9); return m; });
        auto e4 = bl::createBindableEdit (engine);
        bl::EditBinder b4 (*e4);
        b4.keepEngineEffectStates = true;
        b4.setStateLoader ([] (const juce::String&)
        {
            juce::MemoryOutputStream mo; juce::ValueTree ("PLUGIN").setProperty ("type", "reverb", nullptr).writeToStream (mo);
            return mo.getMemoryBlock();
        });
        b4.rebuild (*q);
        CHECK (std::abs (gain (b4.keptPlugin (vox, 2))) < 0.01f);
        b3.rebuild (*q);
        CHECK (! b3.openPluginWindow ("nobody", 0));
        dir.deleteRecursively();
    });

    run ("the master's inserts play before its fader; a bypassed one passes", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile a (".wav");
        writeTone (a.getFile(), 48000, 1000, 2.0); // -12 dBFS peak
        auto p = bl::project_new();
        for (auto line : { "track.add audio Tone", "clip.add Tone a 0 96000",
                           "strip.apply master master", "insert.add master utility", "insert.set master 2 gain 6" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [&] (const juce::String&) { return a.getFile(); };
        b.rebuild (*p, resolve);
        double ms = 0;
        render (*e, ms);
        auto m = b.masterMeter();
        std::cout << "  master: limiter bypassed, +6 dB utility: " << m.peak_hold_db << " dB\n";
        CHECK (std::abs (m.peak_hold_db + 6.0) < 0.3);
        // Bring the limiter back with a -9 dBTP ceiling: it now holds the peak.
        p->run_command ("insert.set master 1 ceiling -9", 0);
        p->run_command ("insert.bypass master 1 off", 0);
        p->run_command ("insert.move master 2 1", 0); // utility first, then the limiter
        b.rebuild (*p, resolve);
        b.resetMeters();
        render (*e, ms);
        m = b.masterMeter();
        std::cout << "  master: +6 dB into a -9 dBTP limiter: " << m.true_peak_max_db << " dBTP\n";
        CHECK (m.true_peak_max_db < -8.7);
        // The limiter's gain reduction reaches the master strip.
        std::cout << "  master limiter reduction: " << b.masterReductionFor (1) << " dB\n";
        CHECK (b.masterReductionFor (1) < -1.0f);
        CHECK (b.masterReductionFor (0) == 0.0f && b.masterReductionFor (99) == 0.0f);
        // Rebuilding again doesn't pile up master plugins.
        b.rebuild (*p, resolve);
        b.rebuild (*p, resolve);
        CHECK (e->getMasterPluginList().size() <= 6);
    });

    run ("M3: overlapping clips crossfade; equal gain over the same audio nulls against one clip", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile a (".wav");
        writeTone (a.getFile(), 48000, 440, 3.0);
        auto resolve = [&] (const juce::String&) { return a.getFile(); };
        // One track plays the whole file; the other plays it as two clips
        // overlapping by half a second, the later one with an equal-gain
        // (linear) fade-in, which sets the crossfade's shape. Polarity
        // flipped on the first: the sum must be silence.
        auto p = bl::project_new();
        for (auto line : { "track.add audio Whole", "clip.add Whole a 0 144000",
                           "track.add audio Pieces", "clip.add Pieces a 0 72000",
                           "track.add audio Spare" })
            p->run_command (line, 0);
        // The second piece: starts at 1.0 s, reads the file from 1.0 s.
        p->run_command ("clip.add Pieces a 48000 96000 --offset 48000", 0);
        bool faded = true;
        try { p->run_command ("clip.fade Pieces#2 in 24000 --shape linear", 0); } catch (...) { faded = false; }
        CHECK (faded);
        p->run_command ("insert.add Whole utility", 0);
        p->run_command ("insert.set Whole 1 flip_l on", 0);
        p->run_command ("insert.set Whole 1 flip_r on", 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        b.rebuild (*p, resolve);
        double ms = 0;
        render (*e, ms);
        const auto m = b.masterMeter();
        const auto piecesMeter = b.meterForNode ((size_t) nodeIndex (*p, "Pieces"));
        std::cout << "  pieces alone peak " << piecesMeter.peak_hold_db
                  << " dB; whole minus pieces: " << m.peak_hold_db << " dB\n";
        CHECK (piecesMeter.peak_hold_db < -11.0); // no +6 dB bump where they overlap
        CHECK (m.peak_hold_db < -60.0);
    });

    run ("M3 exit: a summing stack nulls against the same tracks routed to a bus", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile a (".wav"), b (".wav");
        writeTone (a.getFile(), 48000, 440, 2.0);
        writeTone (b.getFile(), 48000, 1370, 2.0);
        auto resolve = [&] (const juce::String& id) { return id == "a" ? a.getFile() : b.getFile(); };

        auto stacked = bl::project_new();
        for (auto line : { "track.add stack Bus", "track.add audio A --in Bus", "track.add audio B --in Bus",
                           "clip.add Bus/A a 0 96000", "clip.add Bus/B b 0 96000",
                           "fader.set Bus/A -3", "pan.set Bus/B L40", "fader.set Bus -2" })
            stacked->run_command (line, 0);
        auto routed = bl::project_new();
        for (auto line : { "track.add aux Bus", "track.add audio A", "track.add audio B",
                           "clip.add A a 0 96000", "clip.add B b 0 96000",
                           "track.output A Bus", "track.output B Bus",
                           "fader.set A -3", "pan.set B L40", "fader.set Bus -2" })
            routed->run_command (line, 0);

        double msStack = 0, msBus = 0;
        auto e1 = bl::createBindableEdit (engine);
        bl::EditBinder b1 (*e1);
        b1.rebuild (*stacked, resolve);
        auto r1 = render (*e1, msStack);
        auto e2 = bl::createBindableEdit (engine);
        bl::EditBinder b2 (*e2);
        b2.rebuild (*routed, resolve);
        auto r2 = render (*e2, msBus);
        std::cout << bl::EditBinder::describe (*e2);
        CHECK (bl::EditBinder::describe (*e2).contains ("audio \"A\" vol=-3.0dB pan=0.00 -> \"Bus\""));

        CHECK (r1.getNumSamples() > 48000 && r1.getNumSamples() == r2.getNumSamples());
        CHECK (peakOf (r1) > 0.1f);
        r1.addFrom (0, 0, r2, 0, 0, r1.getNumSamples(), -1.0f);
        r1.addFrom (1, 0, r2, 1, 0, r1.getNumSamples(), -1.0f);
        const float residue = peakOf (r1);
        std::cout << "  stack vs bus residue " << juce::Decibels::gainToDecibels (residue, -200.0f)
                  << " dB; render " << msStack << " ms (stack) / " << msBus << " ms (bus)\n";
        CHECK (residue < 1.0e-4f); // -80 dB: 24-bit files, so only rounding is left
    });

    run ("M3 exit: paths with different latency stay phase-aligned (PDC)", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        engine.getPluginManager().createBuiltInType<DelayInvertPlugin>();
        juce::TemporaryFile a (".wav");
        writeTone (a.getFile(), 48000, 440, 2.0);
        auto resolve = [&] (const juce::String&) { return a.getFile(); };

        // The same tone twice: one copy delayed (and reported as latency) on
        // its way to an aux bus, the other flipped in polarity inside a
        // summing stack. If the engine lines them up, they cancel.
        auto p = bl::project_new();
        for (auto line : { "track.add aux Verb", "track.add stack Drums", "track.add audio Late", "track.add audio Flip --in Drums",
                           "clip.add Late a 0 96000", "clip.add Drums/Flip a 0 96000", "track.output Late Verb" })
            p->run_command (line, 0);
        auto edit = bl::createBindableEdit (engine);
        bl::EditBinder binder (*edit);
        binder.rebuild (*p, resolve);

        auto insert = [&] (int node, int delay, bool invert)
        {
            auto plugin = edit->getPluginCache().createNewPlugin (DelayInvertPlugin::xmlTypeName, {});
            plugin->state.setProperty ("delay", delay, nullptr);
            plugin->state.setProperty ("invert", invert, nullptr);
            dynamic_cast<te::AudioTrack*> (binder.trackForNode ((size_t) node))->pluginList.insertPlugin (plugin, 0, nullptr);
        };
        insert (nodeIndex (*p, "Late"), 480, false);
        insert (nodeIndex (*p, "Flip"), 0, true);

        double ms = 0;
        auto out = render (*edit, ms);
        // Ignore the very start and end, where one path has started or stopped first.
        const int from = 4800, len = out.getNumSamples() - 2 * from;
        CHECK (len > 48000);
        float residue = 0;
        for (int c = 0; c < out.getNumChannels(); ++c)
            residue = juce::jmax (residue, out.getMagnitude (c, from, len));
        std::cout << "  mixed-latency residue " << juce::Decibels::gainToDecibels (residue, -200.0f)
                  << " dB; render " << ms << " ms\n";
        CHECK (residue < 1.0e-4f);
    });

    run ("M4: an instrument track plays its MIDI clip through the stock synth, from the note's own sample", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto p = bl::project_new();
        // 120 bpm: one beat is half a second. One note on beat 2, a beat
        // long; the clip runs two seconds. Positions below are at the
        // render's own rate.
        for (auto line : { "track.add instrument Keys", "clip.new Keys 0 2s",
                           "note.add Keys#1 A4 1 1 --vel 127", "instrument.param Keys attack 0.5" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [&] (const juce::String&) { return juce::File(); };
        b.rebuild (*p, resolve);
        CHECK (b.getNumBoundClips() == 1);
        double ms = 0;
        auto out = render (*e, ms);
        const int sec = (int) lastRenderRate, beat2 = sec / 2;
        CHECK (sec > 0 && out.getNumSamples() >= 2 * sec);
        int first = -1;
        for (int i = 0; i < out.getNumSamples() && first < 0; ++i)
            if (std::abs (out.getSample (0, i)) > 1.0e-5f)
                first = i;
        std::cout << "  first sound at sample " << first << " (note at " << beat2 << ", "
                  << sec << " Hz); render " << ms << " ms\n";
        CHECK (first >= beat2 && first <= beat2 + 2);
        const auto keys = b.meterForNode ((size_t) nodeIndex (*p, "Keys"));
        std::cout << "  synth peak " << keys.peak_hold_db << " dB\n";
        CHECK (keys.peak_hold_db > -30.0 && keys.peak_hold_db < 0.0);
        // The note ends at one second and releases over 250 ms: the last
        // half-second is silent, so nothing was left sounding.
        if (sec > 0 && out.getNumSamples() >= 2 * sec)
            CHECK (out.getMagnitude (0, sec * 3 / 2, sec / 2) < 1.0e-3f);

        // Bypassed, the instrument is silent; removed, too; back, it plays.
        p->run_command ("instrument.bypass Keys on", 0);
        b.rebuild (*p, resolve);
        CHECK (peakOf (render (*e, ms)) < 1.0e-6f);
        p->run_command ("instrument.bypass Keys off", 0);
        p->run_command ("instrument.remove Keys", 0);
        b.rebuild (*p, resolve);
        CHECK (peakOf (render (*e, ms)) < 1.0e-6f);
        p->run_command ("instrument.set Keys synth", 0);
        b.rebuild (*p, resolve);
        CHECK (peakOf (render (*e, ms)) > 0.01f);
    });

    run ("M4: a split MIDI clip plays each note once; an empty clip is silent", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto p = bl::project_new();
        for (auto line : { "track.add instrument Keys", "clip.new Keys 0 2s", "note.add Keys#1 C4 0 1/2",
                           "note.add Keys#1 E4 2 1/2", "clip.split Keys#1 1s", "track.add instrument Pad",
                           "clip.new Pad 0 1s" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        b.rebuild (*p, [] (const juce::String&) { return juce::File(); });
        CHECK (b.getNumBoundClips() == 3);
        double ms = 0;
        auto out = render (*e, ms);
        // C4 at 0 and E4 at 1 s (beat 3): sound in both halves.
        const int sec = (int) lastRenderRate;
        CHECK (sec > 0 && out.getNumSamples() >= 2 * sec);
        if (sec > 0 && out.getNumSamples() >= 2 * sec)
        {
            CHECK (out.getMagnitude (0, 0, sec / 4) > 0.01f);
            CHECK (out.getMagnitude (0, sec, sec / 4) > 0.01f);
            CHECK (out.getMagnitude (0, sec * 3 / 4, sec / 5) < 1.0e-3f); // between them: released
        }
        CHECK (b.meterForNode ((size_t) nodeIndex (*p, "Pad")).peak_hold_db < -100.0);
    });

    run ("M5: a looped clip plays as one unbroken sound, and a looped MIDI clip plays every note", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile shortTone (".wav"), longTone (".wav");
        // A whole number of cycles in a quarter second: repeated to the
        // sample, it is the long tone.
        // It starts at a peak, so every join is at the loudest moment there
        // is: the worst place for a click.
        const auto peak = juce::MathConstants<double>::halfPi;
        writeTone (shortTone.getFile(), 48000.0, 400.0, 0.25, peak);
        writeTone (longTone.getFile(), 48000.0, 400.0, 2.0, peak);
        auto resolve = [&] (const juce::String& id)
        { return id == "short" ? shortTone.getFile() : longTone.getFile(); };
        double ms = 0;
        // At `rate`, or through the default (a different rate from the song's).
        auto song = [&] (std::vector<const char*> lines, int& clips, double rate = 0)
        {
            auto p = bl::project_new();
            for (auto line : lines)
                p->run_command (line, 0);
            auto e = bl::createBindableEdit (engine);
            bl::EditBinder b (*e);
            b.rebuild (*p, resolve);
            clips = (int) b.getNumBoundClips();
            if (rate <= 0)
                return render (*e, ms);
            juce::TemporaryFile out (".wav");
            juce::String error;
            juce::AudioBuffer<float> sound;
            CHECK (b.renderFreeze (0, out.getFile(), rate, error));
            juce::AudioFormatManager fm;
            fm.registerBasicFormats();
            if (std::unique_ptr<juce::AudioFormatReader> in (fm.createReaderFor (out.getFile())); in != nullptr)
            {
                sound.setSize ((int) in->numChannels, (int) in->lengthInSamples);
                in->read (&sound, 0, (int) in->lengthInSamples, 0, true, true);
            }
            return sound;
        };
        auto differs = [] (const juce::AudioBuffer<float>& a, const juce::AudioBuffer<float>& b, int upTo)
        {
            float m = 0;
            for (int i = 0; i < upTo; ++i)
                m = juce::jmax (m, std::abs (a.getSample (0, i) - b.getSample (0, i)));
            return m;
        };
        int clips = 0;
        const std::vector<const char*> eight { "track.add audio T", "clip.add T short 0 0.25s", "clip.loop T#1 8" };
        const std::vector<const char*> one { "track.add audio T", "clip.add T long 0 2s" };
        const std::vector<const char*> split { "track.add audio T", "clip.add T long 0 2s", "clip.split T#1 24030",
                                               "clip.split T#2 36090", "clip.split T#3 60030" };
        // At the song's rate, and converted to another one.
        for (double rate : { 48000.0, 0.0 })
        {
            auto whole = song (one, clips, rate);
            const int upTo = (int) ((rate > 0 ? rate : lastRenderRate) * 1.95);
            CHECK (whole.getNumSamples() >= upTo && peakOf (whole) > 0.1f);
            for (const auto& lines : { eight, split })
            {
                auto joined = song (lines, clips, rate);
                CHECK (clips == 1 || clips == 4);
                CHECK (joined.getNumSamples() >= upTo);
                const auto off = differs (joined, whole, std::min ({ joined.getNumSamples(), whole.getNumSamples(), upTo }));
                std::cout << "  " << clips << " clips against one long one: " << off << " apart at most ("
                          << (rate > 0 ? "same rate" : "converted") << ")\n";
                // Exact, but for splits converted to another rate: Tracktion
                // rounds each clip's place in its file, so up to one sample
                // of the tone's slope (never a gap).
                CHECK (off < (clips > 1 && rate <= 0 ? 0.0135f : 1.0e-5f));
            }
        }

        // Notes: looped against the same clip copied by hand.
        auto ml = song ({ "track.add instrument Keys", "clip.new Keys 0 1s", "note.add Keys#1 A4 0 1/2",
                          "note.add Keys#1 C5 1 1/2", "clip.loop Keys#1 3" }, clips);
        CHECK (clips == 1);
        auto mc = song ({ "track.add instrument Keys", "clip.new Keys 0 1s", "note.add Keys#1 A4 0 1/2",
                          "note.add Keys#1 C5 1 1/2", "clip.duplicate Keys#1 2" }, clips);
        CHECK (clips == 3);
        const int m = std::min (ml.getNumSamples(), mc.getNumSamples());
        const int sec = (int) lastRenderRate;
        CHECK (m >= sec * 5 / 2);
        // A sound at the start of each of the six notes.
        for (int k = 0; k < 6 && m >= sec * 5 / 2 + sec / 10; ++k)
        {
            CHECK (ml.getMagnitude (0, k * sec / 2, sec / 10) > 0.01f);
            CHECK (std::abs (ml.getMagnitude (0, k * sec / 2, sec / 10) - mc.getMagnitude (0, k * sec / 2, sec / 10)) < 0.02f);
        }
    });

    run ("M4: a typed note reaches the selected track's instrument and sounds from the next block", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto p = bl::project_new();
        for (auto line : { "track.add instrument Lead", "clip.new Lead 0 1s", "track.add audio Vox" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        b.rebuild (*p, [] (const juce::String&) { return juce::File(); });
        const auto nodes = p->nodes();
        const auto lead = juce::String (std::string (nodes[(size_t) nodeIndex (*p, "Lead")].id));
        const auto vox = juce::String (std::string (nodes[(size_t) nodeIndex (*p, "Vox")].id));

        // Drive the plugin as the device callback does (an offline render
        // pre-rolls and resets, which a live key never meets).
        bl::InstrumentPlugin* plug = nullptr;
        for (auto* t : te::getAudioTracks (*e))
            for (auto* pl : t->pluginList)
                if (auto* ip = dynamic_cast<bl::InstrumentPlugin*> (pl); ip != nullptr && t->getName() == "Lead")
                    plug = ip;
        CHECK (plug != nullptr);
        if (plug == nullptr)
            return;
        const double rate = 48000.0;
        const int block = 128;
        plug->initialise ({ te::TimePosition(), rate, block });
        CHECK (! b.playLive (vox, 60, 100));      // an audio track has no instrument
        CHECK (! b.playLive ("no such id", 60, 100));
        CHECK (! b.playLive (lead, 128, 100));    // out of range

        juce::AudioBuffer<float> buf (2, block);
        te::MidiMessageArray midi;
        auto runBlock = [&]
        {
            buf.clear();
            midi.clear();
            te::PluginRenderContext rc (&buf, juce::AudioChannelSet::stereo(), 0, block, &midi, 0.0,
                                        te::TimeRange(), true, false, false, false);
            plug->applyToBuffer (rc);
        };
        runBlock();
        CHECK (buf.getMagnitude (0, 0, block) < 1.0e-6f); // silent before the key
        CHECK (b.playLive (lead, 60, 100));
        runBlock();
        int first = -1;
        // Onset, not loudness: the attack ramps up from the first frame.
        for (int i = 0; i < block && first < 0; ++i)
            if (std::abs (buf.getSample (0, i)) > 1.0e-6f)
                first = i;
        // Worst case: the key lands just after a block starts, so it waits
        // one block, then sounds from that block's first frames.
        const double keyToSoundMs = 1000.0 * (block + juce::jmax (first, 0)) / rate;
        std::cout << "  key to sound: sounds at frame " << first << " of the next block; worst case "
                  << keyToSoundMs << " ms at " << block << " samples, plus the device's own latency\n";
        CHECK (first >= 0 && first < 4);
        CHECK (keyToSoundMs < 10.0);
        CHECK (plug->getHeld() == 1);
        CHECK (b.playLive (lead, 60, 0));
        runBlock();
        CHECK (plug->getHeld() == 0);
    });

    run ("M4: live MIDI inputs route to the listening track only, and nowhere when none listens", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto p = bl::project_new();
        for (auto line : { "track.add instrument Lead", "track.add instrument Pad" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        b.rebuild (*p, [] (const juce::String&) { return juce::File(); });
        bl::MidiInputs inputs (engine);
        const auto lead = juce::String (std::string (p->nodes()[(size_t) nodeIndex (*p, "Lead")].id));
        auto* track = b.trackForNodeId (lead);
        CHECK (track != nullptr);
        CHECK (b.trackForNodeId ("no such id") == nullptr);
        // CI machines have no MIDI devices: switching and routing must
        // still be safe, and whatever exists targets only the listener.
        inputs.apply (0, true);
        inputs.apply (99, false);
        inputs.route (*e, track);
        for (auto* in : e->getAllInputDevices())
            if (in->getInputDevice().isMidi() && dynamic_cast<te::PhysicalMidiInputDevice*> (&in->getInputDevice()))
                for (auto t : in->getTargets())
                    CHECK (t == track->itemID);
        inputs.route (*e, nullptr);
        for (auto* in : e->getAllInputDevices())
            if (dynamic_cast<te::PhysicalMidiInputDevice*> (&in->getInputDevice()))
                CHECK (in->getTargets().isEmpty());
        std::cout << "  MIDI inputs on this machine: " << inputs.list().size() << "\n";
    });

    run ("M4: an instrument track's MIDI FX change its notes before the instrument", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto p = bl::project_new();
        for (auto line : { "track.add instrument Lead", "midifx.add Lead chord", "midifx.add Lead transpose",
                           "midifx.param Lead 2 semis 12", "midifx.add Lead arp", "midifx.bypass Lead 3 on" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        b.rebuild (*p, [] (const juce::String&) { return juce::File(); });
        const auto lead = juce::String (std::string (p->nodes()[(size_t) nodeIndex (*p, "Lead")].id));
        bl::InstrumentPlugin* plug = nullptr;
        for (auto* t : te::getAudioTracks (*e))
            for (auto* pl : t->pluginList)
                if (auto* ip = dynamic_cast<bl::InstrumentPlugin*> (pl))
                    plug = ip;
        CHECK (plug != nullptr);
        if (plug == nullptr)
            return;
        const int block = 128;
        plug->initialise ({ te::TimePosition(), 48000.0, block });
        juce::AudioBuffer<float> buf (2, block);
        te::MidiMessageArray midi;
        auto runBlock = [&]
        {
            buf.clear();
            te::PluginRenderContext rc (&buf, juce::AudioChannelSet::stereo(), 0, block, &midi, 0.0,
                                        te::TimeRange(), true, false, false, false);
            plug->applyToBuffer (rc);
            midi.clear();
        };
        // One key: a triad an octave up (the bypassed arpeggiator passes it).
        CHECK (b.playLive (lead, 60, 100));
        runBlock();
        CHECK (plug->getHeld() == 3);
        // A note from a clip goes the same way (F: no notes shared with C),
        // and its off ends what it started.
        midi.addMidiMessage (juce::MidiMessage::noteOn (1, 65, (juce::uint8) 90), 0.0, {});
        runBlock();
        CHECK (plug->getHeld() == 6);
        midi.addMidiMessage (juce::MidiMessage::noteOff (1, 65), 0.0, {});
        CHECK (b.playLive (lead, 60, 0));
        runBlock();
        CHECK (plug->getHeld() == 0);
    });

    run ("M4 finish: MIDI FX play in front of an installed instrument (a stock synth stands in)", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto e = bl::createBindableEdit (engine);
        auto made = e->getPluginCache().createNewPlugin (bl::InstrumentPlugin::xmlTypeName, {});
        auto synthP = e->getPluginCache().createNewPlugin (bl::InstrumentPlugin::xmlTypeName, {});
        auto* fx = dynamic_cast<bl::InstrumentPlugin*> (made.get());
        auto* synth = dynamic_cast<bl::InstrumentPlugin*> (synthP.get());
        CHECK (fx != nullptr && synth != nullptr);
        if (fx == nullptr || synth == nullptr)
            return;
        fx->setupMidiOnly ({ { "chord", {} } }, 120.0);
        synth->setup ("synth", {});
        CHECK (fx->isMidiOnly() && ! fx->isSynth() && fx->takesAudioInput());
        const int block = 128;
        fx->initialise ({ te::TimePosition(), 48000.0, block });
        synth->initialise ({ te::TimePosition(), 48000.0, block });
        juce::AudioBuffer<float> buf (2, block);
        te::MidiMessageArray midi;
        int controllers = 0, maxMessages = 0;
        auto runBlock = [&]
        {
            buf.clear();
            buf.setSample (0, 5, 0.25f); // the MIDI FX leave audio alone
            te::PluginRenderContext rc (&buf, juce::AudioChannelSet::stereo(), 0, block, &midi, 0.0,
                                        te::TimeRange(), true, false, false, false);
            fx->applyToBuffer (rc);
            CHECK (buf.getSample (0, 5) == 0.25f);
            double last = -1;
            for (auto& m : midi)
            {
                CHECK (m.getTimeStamp() >= last); // still in time order
                last = m.getTimeStamp();
                controllers += m.isController() && ! m.isAllNotesOff() ? 1 : 0;
            }
            maxMessages = std::max (maxMessages, midi.size());
            synth->applyToBuffer (rc);
            midi.clear();
        };
        // One note in, a chord out; a controller passes through.
        midi.addMidiMessage (juce::MidiMessage::controllerEvent (1, 1, 64), 0.0, {});
        midi.addMidiMessage (juce::MidiMessage::noteOn (1, 60, (juce::uint8) 100), 10 / 48000.0, {});
        runBlock();
        CHECK (synth->getHeld() == 3);
        CHECK (controllers == 1);
        midi.addMidiMessage (juce::MidiMessage::noteOff (1, 60), 0.0, {});
        runBlock();
        CHECK (synth->getHeld() == 0);
        // A stop while notes are held: the installed synth gets their offs.
        midi.addMidiMessage (juce::MidiMessage::noteOn (1, 62, (juce::uint8) 100), 0.0, {});
        runBlock();
        CHECK (synth->getHeld() == 3);
        fx->reset();
        runBlock();
        CHECK (synth->getHeld() == 0);
        // A flood: whatever doesn't fit is released, nothing stays held.
        for (int k = 0; k < 900; ++k)
            midi.addMidiMessage (juce::MidiMessage::noteOn (1, 20 + k % 100, (juce::uint8) 100), k / 48000.0 / 8, {});
        for (int k = 0; k < 900; ++k)
            midi.addMidiMessage (juce::MidiMessage::noteOff (1, 20 + k % 100), 0.002 + k / 48000.0 / 8, {});
        runBlock();
        runBlock();
        std::cout << "  flood: at most " << maxMessages << " messages in a block; held after: " << synth->getHeld() << "\n";
        CHECK (synth->getHeld() == 0);
        // Playing allocates nothing once the engine's array has held a block this big.
        if (bl::rt::isEnabled())
        {
            bl::rt::setAssertOnViolation (false);
            const auto before = bl::rt::getViolationCount();
            for (int round = 0; round < 3; ++round)
            {
                midi.addMidiMessage (juce::MidiMessage::controllerEvent (1, 74, round), 0.0, {});
                for (int k = 0; k < 200; ++k)
                    midi.addMidiMessage (juce::MidiMessage::noteOn (1, 30 + k % 60, (juce::uint8) 90), k / 48000.0 / 2, {});
                te::PluginRenderContext rc (&buf, juce::AudioChannelSet::stereo(), 0, block, &midi, 0.0,
                                            te::TimeRange(), true, false, false, false);
                {
                    bl::rt::ScopedNoAlloc guard;
                    fx->applyToBuffer (rc);
                }
                midi.clear();
            }
            const auto made = bl::rt::getViolationCount() - before;
            std::cout << "  allocations while playing MIDI FX in front of an installed synth: " << made << "\n";
            CHECK (made == 0);
            bl::rt::setAssertOnViolation (true);
        }
    });

    run ("M4 finish: an off track loads nothing and plays nothing; a muted clip isn't placed", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile a (".wav");
        writeTone (a.getFile(), 48000, 1000, 2.0);
        auto p = bl::project_new();
        for (auto line : { "track.add stack Band", "track.add audio Gtr --in Band", "clip.add Gtr a 0 48000",
                           "clip.add Gtr a 48000 48000", "insert.add Gtr compressor", "insert.add Gtr eq",
                           "track.add instrument Keys", "instrument.set Keys synth" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [&] (const juce::String&) { return a.getFile(); };
        auto pluginsOn = [&] (const char* name)
        {
            int count = 0;
            if (auto* t = b.trackForNode ((size_t) nodeIndex (*p, name)))
                if (auto* at = dynamic_cast<te::AudioTrack*> (t))
                    for (auto* pl : at->pluginList)
                        count += dynamic_cast<te::VolumeAndPanPlugin*> (pl) == nullptr && dynamic_cast<te::LevelMeterPlugin*> (pl) == nullptr ? 1 : 0;
            return count;
        };
        b.rebuild (*p, resolve);
        CHECK (b.getNumBoundClips() == 2);
        const int gtrOn = pluginsOn ("Gtr");
        CHECK (gtrOn >= 3); // compressor, EQ, meter
        CHECK (pluginsOn ("Keys") >= 2); // synth, meter
        // The stack off: everything in it builds nothing, but stays in the song.
        p->run_command ("track.active Band off", 0);
        p->run_command ("track.active Keys off", 0);
        b.rebuild (*p, resolve);
        CHECK (b.getNumBoundClips() == 0);
        CHECK (pluginsOn ("Gtr") == 0);
        CHECK (pluginsOn ("Keys") == 0);
        CHECK (! b.playLive (bl::toJuce (p->nodes()[(size_t) nodeIndex (*p, "Keys")].id), 60, 100));
        CHECK (p->nodes()[(size_t) nodeIndex (*p, "Gtr")].inserts.size() == 2);
        double ms = 0;
        render (*e, ms);
        CHECK (b.meterForNode ((size_t) nodeIndex (*p, "Gtr")).peak_hold_db < -100.0);
        // Back on, one clip muted: one placed.
        p->run_command ("track.active Band on", 0);
        p->run_command ("clip.mute Gtr#1 on", 0);
        b.rebuild (*p, resolve);
        CHECK (b.getNumBoundClips() == 1);
        CHECK (pluginsOn ("Gtr") == gtrOn);
    });

    run ("M5: a full master keeps every insert, and the preview is heard after them but never rendered", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile home (".library");
        const auto sound = home.getFile().getChildFile ("Sounds/Tone Loop_120.wav");
        sound.getParentDirectory().createDirectory();
        writeTone (sound, 48000, 440, 2.0); // four beats at 120: a loop
        auto p = bl::project_new();
        // In the library, so it's known to be a loop and goes round.
        auto library = bl::library_open (home.getFile().getChildFile ("App").getFullPathName().toStdString(), "");
        p->use_library (*library);
        const auto typed = [] (const juce::File& f) { return ("\"" + f.getFullPathName().replace ("\\", "\\\\") + "\"").toStdString(); };
        p->run_command ("library.add " + typed (sound.getParentDirectory()), 0);
        bool known = false;
        for (int i = 0; i < 1000 && ! known; ++i)
        {
            juce::Thread::sleep (10);
            known = std::string (p->run_command ("find Tone", 0)).find ("120") != std::string::npos;
        }
        CHECK (known);
        while (p->settings().master_inserts.size() < 12) // the default strip has some
            p->run_command ("insert.add master utility", 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        b.rebuild (*p);
        b.rebuild (*p); // the second replaces the first's
        int inserts = 0, previews = 0;
        bl::PreviewPlugin* pre = nullptr;
        for (auto* pl : e->getMasterPluginList())
        {
            inserts += dynamic_cast<bl::DspPlugin*> (pl) != nullptr ? 1 : 0;
            if (auto* x = dynamic_cast<bl::PreviewPlugin*> (pl)) { pre = x; ++previews; }
        }
        CHECK (inserts == 12);
        CHECK (previews == 1);
        CHECK (pre != nullptr && e->getMasterPluginList().getPlugins().getLast().get() == pre);
        if (pre == nullptr)
            return;

        // Asked for through the canvas, as a click in the browser does.
        auto canvas = bl::canvas_new (*p);
        canvas->use_preview (b.getPreview());
        pre->initialise ({ te::TimePosition(), 48000.0, 512 });
        auto send = [&] (juce::uint8 kind, const char* key, const juce::String& text, juce::uint8 mods)
        {
            bl::CanvasEvent ev;
            ev.kind = kind; ev.x = ev.y = ev.dx = ev.dy = 0; ev.button = 0; ev.down = true; ev.mods = mods;
            ev.key = rust::String (key);
            ev.text = rust::String (text.toStdString());
            canvas->push_events (rust::Slice<const bl::CanvasEvent> (&ev, 1));
            canvas->run_frame (*p, 1280, 800, 1.0f, 0);
        };
        canvas->run_frame (*p, 1280, 800, 1.0f, 0);
        send (3, "K", {}, 8);
        send (4, "", "loop.play " + juce::String (typed (sound)), 0);
        send (3, "Enter", {}, 0);

        juce::AudioBuffer<float> buffer (2, 512);
        auto levelOf = [&] (bool rendering)
        {
            buffer.clear();
            te::PluginRenderContext rc (&buffer, juce::AudioChannelSet::stereo(), 0, 512, nullptr, 0.0,
                                        { te::TimePosition(), te::TimePosition::fromSeconds (512.0 / 48000.0) },
                                        false, false, rendering, false);
            pre->applyToBuffer (rc);
            return buffer.getMagnitude (0, 512);
        };
        float heard = 0;
        for (int i = 0; i < 1000 && heard == 0; ++i)
        {
            canvas->run_frame (*p, 1280, 800, 1.0f, 0);
            juce::Thread::sleep (5);
            heard = levelOf (false);
        }
        CHECK (heard > 0.05f);
        CHECK (juce::exactlyEqual (levelOf (true), 0.0f));
        // Playing, stopping and starting again never asks for memory on the audio thread.
        if (bl::rt::isEnabled())
        {
            bl::rt::setAssertOnViolation (false);
            const auto before = bl::rt::getViolationCount();
            int silent = 0, loud = 0;
            auto play = [&] (int blocks)
            {
                for (int i = 0; i < blocks; ++i)
                {
                    float level = 0;
                    {
                        bl::rt::ScopedNoAlloc guard;
                        level = levelOf (false);
                    }
                    ++(level > 0.05f ? loud : silent);
                }
            };
            auto command = [&] (const juce::String& line)
            {
                send (3, "K", {}, 8);
                send (4, "", line, 0);
                send (3, "Enter", {}, 0);
            };
            play (400); // round the two-second loop twice
            command ("loop.stop");
            play (50);
            std::cout << "  preview blocks heard: " << loud << ", silent: " << silent << "\n";
            CHECK (loud > 300 && silent > 10);
            command ("loop.play " + juce::String (typed (sound)));
            loud = 0;
            for (int i = 0; i < 400 && loud == 0; ++i)
            {
                canvas->run_frame (*p, 1280, 800, 1.0f, 0);
                juce::Thread::sleep (5);
                play (1);
            }
            const auto made = bl::rt::getViolationCount() - before;
            std::cout << "  allocations while a preview plays, stops and starts: " << made << "\n";
            CHECK (loud > 0);
            CHECK (made == 0);
            bl::rt::setAssertOnViolation (true);
        }
        // The song changes under it: it plays on.
        p->run_command ("track.add audio More", 0);
        b.rebuild (*p);
        pre = dynamic_cast<bl::PreviewPlugin*> (e->getMasterPluginList().getPlugins().getLast().get());
        CHECK (pre != nullptr);
        if (pre != nullptr)
        {
            pre->initialise ({ te::TimePosition(), 48000.0, 512 });
            CHECK (levelOf (false) > 0.05f);
        }
        home.getFile().deleteRecursively(); // made by this test
    });

    run ("M3 finish: a compressor keyed from another track ducks only while that track plays", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile kick (".wav"), bass (".wav");
        writeTone (kick.getFile(), 48000, 100, 1.0);
        writeTone (bass.getFile(), 48000, 1000, 2.0);
        auto p = bl::project_new();
        // The kick and the bass are told apart by pitch (100 Hz, 1 kHz).
        // (This render helper unmutes every track, as Tracktion's freeze
        // does, so muting can't take the kick out here.)
        for (auto line : { "track.add audio Kick", "track.add audio Bass", "clip.add Kick k 0 48000", "clip.add Bass b 0 96000",
                           "insert.add Bass utility", "insert.set Bass 1 gain -24", "insert.add Bass compressor",
                           "insert.set Bass 2 threshold -20", "insert.set Bass 2 ratio 20", "insert.set Bass 2 auto 0" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [&] (const juce::String& asset) { return asset == "k" ? kick.getFile() : bass.getFile(); };
        // The level of one tone in a window (a single-bin DFT), so the
        // bass and the kick can be told apart in the mix.
        auto toneIn = [] (const juce::AudioBuffer<float>& buf, double hz, double from, double to)
        {
            const int a0 = (int) (from * lastRenderRate), a1 = juce::jmin (buf.getNumSamples(), (int) (to * lastRenderRate));
            double re = 0, im = 0;
            for (int i = a0; i < a1; ++i)
            {
                const double w = 2.0 * juce::MathConstants<double>::pi * hz * i / lastRenderRate;
                re += buf.getSample (0, i) * std::cos (w);
                im += buf.getSample (0, i) * std::sin (w);
            }
            return a1 > a0 ? (float) (2.0 * std::sqrt (re * re + im * im) / (a1 - a0)) : 0.0f;
        };
        auto rmsOf = [&] (const juce::AudioBuffer<float>& buf, double from, double to) { return toneIn (buf, 1000, from, to); };
        double ms = 0;
        b.rebuild (*p, resolve);
        const auto plain = render (*e, ms);
        p->run_command ("insert.sidechain Bass 2 Kick", 0);
        b.rebuild (*p, resolve);
        const auto keyed = render (*e, ms);
        if (auto* d = dynamic_cast<bl::DspPlugin*> (b.insertPlugin ((size_t) nodeIndex (*p, "Bass"), 1)))
            std::cout << "  compressor: " << d->getLastChannels() << " channels, keyed " << (int) d->wasKeyed()
                      << ", source valid " << (int) d->getSidechainSourceID().isValid() << ", wires " << d->getNumWires() << "\n";
        const float plainOn = rmsOf (plain, 0.3, 0.9), keyedOn = rmsOf (keyed, 0.3, 0.9);
        const float plainOff = rmsOf (plain, 1.5, 1.9), keyedOff = rmsOf (keyed, 1.5, 1.9);
        std::cout << "  bass while the kick plays: " << juce::Decibels::gainToDecibels (plainOn) << " dB alone, "
                  << juce::Decibels::gainToDecibels (keyedOn) << " dB keyed; after: "
                  << juce::Decibels::gainToDecibels (plainOff) << " / " << juce::Decibels::gainToDecibels (keyedOff) << " dB\n";
        CHECK (plainOn > 0.001f);
        CHECK (keyedOn < plainOn * 0.5f);                    // ducked by more than 6 dB
        CHECK (std::abs (keyedOff - plainOff) < plainOff * 0.1f); // back once the kick stops
        // The key itself isn't passed on: no more kick in the mix than without it.
        CHECK (toneIn (keyed, 100, 0.3, 0.9) <= toneIn (plain, 100, 0.3, 0.9) * 1.1f + 1.0e-4f);
        // The source gone: the compressor goes back to its own input.
        p->run_command ("track.delete Kick", 0);
        b.rebuild (*p, resolve);
        const auto gone = render (*e, ms);
        CHECK (std::abs (rmsOf (gone, 0.3, 0.9) - plainOn) < plainOn * 0.1f);
    });

    run ("M3 finish: low latency mode bypasses plugins that add delay where you're monitoring", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto p = bl::project_new();
        for (auto line : { "track.add stack Band", "track.add audio Vox --in Band", "track.add audio Gtr",
                           "insert.add Vox limiter", "insert.add Vox compressor", "insert.add Band limiter",
                           "insert.add Gtr limiter", "insert.bypass master 1 off", "arm Band/Vox on" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [] (const juce::String&) { return juce::File(); };
        auto enabled = [&] (const char* name, size_t slot)
        {
            auto* pl = b.insertPlugin ((size_t) nodeIndex (*p, name), slot);
            return pl != nullptr && pl->isEnabled();
        };
        b.rebuild (*p, resolve);
        CHECK (b.getLowLatencyReport().changed.isEmpty());
        b.setLowLatency (true);
        b.rebuild (*p, resolve);
        const auto& r = b.getLowLatencyReport();
        std::cout << "  armed Vox: " << r.beforeMs << " ms -> " << r.afterMs << " ms; bypassed " << r.changed.joinIntoString (", ") << "\n";
        CHECK (r.beforeMs > 1.0 && r.afterMs == 0.0);
        CHECK (! enabled ("Vox", 0) && enabled ("Vox", 1)); // the limiter goes, the compressor stays
        CHECK (! enabled ("Band", 0));                         // the stack above it
        CHECK (enabled ("Gtr", 0));                            // not monitored
        CHECK (r.changed.contains ("Master: Limiter") || r.changed.joinIntoString ("|").contains ("Master"));
        // The song is untouched: off again, everything plays as before.
        CHECK (! p->nodes()[(size_t) nodeIndex (*p, "Vox")].inserts[0].bypass);
        // Nothing armed: every track.
        p->run_command ("arm Band/Vox off", 0);
        b.rebuild (*p, resolve);
        CHECK (! enabled ("Gtr", 0) && ! enabled ("Vox", 0));
        b.setLowLatency (false);
        b.rebuild (*p, resolve);
        CHECK (enabled ("Gtr", 0) && enabled ("Vox", 0) && enabled ("Band", 0));
        CHECK (b.getLowLatencyReport().changed.isEmpty() && b.getLowLatencyReport().beforeMs == 0.0);
    });

    run ("M3 finish: a frozen track sounds the same, keeps its fader live, and plays live once edited", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto dir = juce::File::createTempFile ("").getSiblingFile ("bl-freeze-" + juce::String (juce::Random::getSystemRandom().nextInt64()));
        auto p = bl::project_create_at (bl::toRust (dir.getFullPathName()), "Freeze");
        juce::TemporaryFile tone (".wav");
        writeTone (tone.getFile(), 48000, 1000, 1.0);
        for (auto line : { "track.add audio Gtr", "insert.add Gtr utility", "insert.set Gtr 1 gain 6", "fader.set Gtr -10" })
            p->run_command (line, 0);
        const auto gtr = bl::toJuce (p->nodes()[(size_t) nodeIndex (*p, "Gtr")].id);
        p->import_audio (bl::toRust (gtr), bl::toRust (tone.getFile().getFullPathName()), 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [&] (const juce::String& asset) { return juce::File (bl::toJuce (p->playable_path (bl::toRust (asset)))); };
        auto level = [&]
        {
            double ms = 0;
            const auto buf = render (*e, ms);
            const int a0 = (int) (0.2 * lastRenderRate), n = (int) (0.6 * lastRenderRate);
            return buf.getNumSamples() > a0 + n ? juce::Decibels::gainToDecibels (buf.getRMSLevel (0, a0, n)) : -200.0f;
        };
        const size_t gi = (size_t) nodeIndex (*p, "Gtr");
        b.rebuild (*p, resolve);
        const float live = level();
        // Freeze: the render, kept in the song, played instead of the plugins.
        juce::TemporaryFile out (".wav");
        juce::String error;
        const bool rendered = b.renderFreeze (gi, out.getFile(), 48000.0, error);
        CHECK (rendered);
        p->freeze_track (bl::toRust (gtr), bl::toRust (out.getFile().getFullPathName()));
        b.rebuild (*p, resolve);
        const float frozen = level();
        std::cout << "  live " << live << " dB, frozen " << frozen << " dB\n";
        CHECK (std::abs (frozen - live) < 0.2f);
        CHECK (b.insertPlugin (gi, 0) == nullptr); // no plugins while frozen
        CHECK (b.getNumBoundClips() == 1);
        // The fader is still live.
        p->run_command ("fader.set Gtr -16", 0);
        b.rebuild (*p, resolve);
        CHECK (std::abs (level() - (live - 6.0f)) < 0.3f);
        // Edited: plays live (out of date) until frozen again; undo puts it back.
        p->run_command ("insert.set Gtr 1 gain 0", 0);
        b.rebuild (*p, resolve);
        CHECK (b.insertPlugin (gi, 0) != nullptr);
        CHECK (std::abs (level() - (live - 12.0f)) < 0.3f);
        p->run_command ("undo", 0);
        b.rebuild (*p, resolve);
        CHECK (b.insertPlugin (gi, 0) == nullptr);
        // Unfreeze: live again, the file stays in the folder.
        p->run_command ("track.unfreeze Gtr", 0);
        b.rebuild (*p, resolve);
        CHECK (b.insertPlugin (gi, 0) != nullptr);
        // A muted track still freezes with its sound; bad requests are refused.
        p->run_command ("mute Gtr on", 0);
        b.rebuild (*p, resolve);
        juce::TemporaryFile out2 (".wav");
        CHECK (b.renderFreeze (gi, out2.getFile(), 48000.0, error));
        {
            juce::AudioFormatManager fm;
            fm.registerBasicFormats();
            std::unique_ptr<juce::AudioFormatReader> r (fm.createReaderFor (out2.getFile()));
            CHECK (r != nullptr);
            if (r != nullptr)
            {
                juce::AudioBuffer<float> buf ((int) r->numChannels, (int) r->lengthInSamples);
                r->read (&buf, 0, (int) r->lengthInSamples, 0, true, true);
                CHECK (buf.getMagnitude (0, 0, buf.getNumSamples()) > 0.1f);
            }
        }
        CHECK (! b.renderFreeze (999, out2.getFile(), 48000.0, error));
        CHECK (! b.renderFreeze (gi, out2.getFile(), 0.0, error));
        bool threw = false;
        try { p->freeze_track (bl::toRust (gtr), "/no/such/file.wav"); } catch (const std::exception&) { threw = true; }
        CHECK (threw);
        p->save_to_disk();
        dir.deleteRecursively();
    });

    run ("modulators move a plugin's settings in time with the song, the same live, rebuilt and frozen", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile tone (".wav");
        writeTone (tone.getFile(), 48000, 1000, 2.0); // -12 dBFS peak
        auto p = bl::project_new();
        // The gain swings 9 dB (1/8 of its 72) either side of -12, a cycle a
        // beat: at 120 BPM highest at 1/8 s, lowest at 3/8 s, and so on.
        for (auto line : { "track.add audio Tone", "clip.add Tone a 0 96000", "insert.add Tone utility",
                           "insert.set Tone 1 gain -12", "mod.add Tone 1 lfo gain 12.5",
                           "track.add instrument Keys", "instrument.set Keys synth", "mod.add Keys instrument lfo cutoff 50",
                           "insert.add master utility", "mod.add master 2 follower width -20" })
            p->run_command (line, 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [&] (const juce::String&) { return tone.getFile(); };
        b.rebuild (*p, resolve);
        const auto ti = (size_t) nodeIndex (*p, "Tone"), ki = (size_t) nodeIndex (*p, "Keys");
        double ms = 0;
        const auto first = render (*e, ms);
        auto levelAt = [] (const juce::AudioBuffer<float>& buf, double seconds)
        {
            const int n = 960, at = (int) (seconds * lastRenderRate) - n / 2;
            return at >= 0 && at + n <= buf.getNumSamples()
                       ? juce::Decibels::gainToDecibels (buf.getRMSLevel (0, at, n)) : -200.0f;
        };
        for (double beat : { 0.5, 1.0, 1.5 })
        {
            const float high = levelAt (first, beat + 0.13), low = levelAt (first, beat + 0.38);
            std::cout << "  beat at " << beat << " s: " << high << " dB, then " << low << " dB\n";
            CHECK (high - low > 16.5f && high - low < 18.5f);
        }
        // Where the knobs stand reaches the GUI; what isn't there doesn't.
        const auto at = b.modulationFor (ti, 0, 8);
        CHECK (at.size() == 8 && at[0] >= 0.0f && at[0] <= 1.0f && at[1] == -1.0f && at[7] == -1.0f);
        const auto keys = b.modulationFor (ki, -1, 64);
        CHECK (std::any_of (keys.begin(), keys.end(), [] (float v) { return v >= 0.0f; }));
        const auto master = b.masterModulationFor (1, 8); // after the master preset's limiter
        CHECK (std::any_of (master.begin(), master.end(), [] (float v) { return v >= 0.0f; }));
        for (const auto& none : { b.modulationFor (ti, -1, 4), b.modulationFor (ti, 99, 4), b.modulationFor (9999, 0, 4),
                                  b.modulationFor (ti, -7, 4), b.masterModulationFor (99, 4) })
            CHECK (none == std::vector<float> (4, -1.0f));
        CHECK (b.modulationFor (ti, 0, 0).empty());

        const float highLive = levelAt (first, 1.13), lowLive = levelAt (first, 1.38);

        // Built again, it plays the same; it's timed by the song, not by when
        // it started.
        b.rebuild (*p, resolve);
        const auto again = render (*e, ms);
        float apart = 0;
        for (int i = 4800; i < juce::jmin (first.getNumSamples(), again.getNumSamples()); ++i)
            apart = juce::jmax (apart, std::abs (first.getSample (0, i) - again.getSample (0, i)));
        std::cout << "  rebuilt: " << apart << " apart at most\n";
        CHECK (apart < 1.0e-4f);

        // A freeze keeps the movement, and lets go of the audio device while
        // it renders: the playback that was attached is gone afterwards.
        juce::TemporaryFile out (".wav");
        juce::String error;
        e->getTransport().ensureContextAllocated();
        const juce::WeakReference<te::EditPlaybackContext> attached (e->getTransport().getCurrentPlaybackContext());
        CHECK (attached != nullptr);
        CHECK (b.renderFreeze (ti, out.getFile(), 48000.0, error));
        CHECK (attached == nullptr);
        {
            juce::AudioFormatManager fm;
            fm.registerBasicFormats();
            std::unique_ptr<juce::AudioFormatReader> r (fm.createReaderFor (out.getFile()));
            CHECK (r != nullptr);
            if (r != nullptr)
            {
                juce::AudioBuffer<float> buf ((int) r->numChannels, (int) r->lengthInSamples);
                r->read (&buf, 0, (int) r->lengthInSamples, 0, true, true);
                lastRenderRate = r->sampleRate;
                // Before the fader, pan and master, so only the swing compares.
                const float swing = levelAt (buf, 1.13) - levelAt (buf, 1.38);
                std::cout << "  frozen: " << levelAt (buf, 1.13) << " dB, then " << levelAt (buf, 1.38) << " dB\n";
                CHECK (std::abs (swing - (highLive - lowLive)) < 0.3f);
            }
        }

        // Switched off, the knob stands still.
        p->run_command ("mod.on Tone 1 1 off", 0);
        b.rebuild (*p, resolve);
        const auto still = render (*e, ms);
        CHECK (std::abs (levelAt (still, 1.13) - levelAt (still, 1.38)) < 0.1f);
        CHECK (b.modulationFor (ti, 0, 8) == std::vector<float> (8, -1.0f));
    });

    run ("M3 finish: Airwindows effects take their settings and all 186 play safely", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto dir = juce::File::createTempFile ("").getSiblingFile ("bl-air-" + juce::String (juce::Random::getSystemRandom().nextInt64()));
        auto p = bl::project_create_at (bl::toRust (dir.getFullPathName()), "Air");
        juce::TemporaryFile tone (".wav");
        writeTone (tone.getFile(), 48000, 1000, 1.0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [&] (const juce::String& asset) { return juce::File (bl::toJuce (p->playable_path (bl::toRust (asset)))); };
        auto level = [&]
        {
            double ms = 0;
            const auto buf = render (*e, ms);
            const int a0 = (int) (0.3 * lastRenderRate), n = (int) (0.5 * lastRenderRate);
            return buf.getNumSamples() > a0 + n ? juce::Decibels::gainToDecibels (buf.getRMSLevel (0, a0, n)) : -200.0f;
        };
        p->run_command ("track.add audio G", 0);
        p->import_audio (bl::toRust (bl::toJuce (p->nodes()[(size_t) nodeIndex (*p, "G")].id)), bl::toRust (tone.getFile().getFullPathName()), 0);
        // The master preset's limiter would hold the boost back.
        try { while (true) p->run_command ("insert.remove master 1", 0); } catch (const std::exception&) {}
        b.rebuild (*p, resolve);
        const float dry = level();
        // By name or kind; settings by position: Purest Gain 0.6 = +8 dB.
        p->run_command ("insert.add G \"Purest Gain\"", 0);
        p->run_command ("insert.set G 1 gain 0.6", 0);
        b.rebuild (*p, resolve);
        CHECK (b.insertPlugin ((size_t) nodeIndex (*p, "G"), 0) != nullptr);
        const float boosted = level();
        std::cout << "  Purest Gain: " << dry << " dB dry, " << boosted << " dB at 0.6\n";
        CHECK (std::abs (boosted - dry - 8.0f) < 0.3f);
        p->run_command ("insert.set G 1 gain 0.5", 0);
        b.rebuild (*p, resolve);
        CHECK (std::abs (level() - dry) < 0.3f);
        // Every one, twelve to a track, on a tone: nothing breaks.
        const auto list = bl::toJuce (p->run_command ("plugins", 0));
        juce::StringArray kinds;
        for (auto line : juce::StringArray::fromLines (list))
            if (line.startsWith ("airwindows_"))
                kinds.add (line.upToFirstOccurrenceOf (" ", false, false));
        CHECK (kinds.size() == 186);
        int made = 0;
        for (int i = 0; i < kinds.size(); ++i)
        {
            const auto name = "A" + juce::String (i / 12);
            if (i % 12 == 0)
            {
                p->run_command (bl::toRust ("track.add audio " + name), 0);
                p->import_audio (bl::toRust (bl::toJuce (p->nodes()[(size_t) nodeIndex (*p, name.toRawUTF8())].id)),
                                 bl::toRust (tone.getFile().getFullPathName()), 0);
            }
            p->run_command (bl::toRust ("insert.add " + name + " " + kinds[i]), 0);
        }
        b.rebuild (*p, resolve);
        for (int i = 0; i < kinds.size(); ++i)
            made += b.insertPlugin ((size_t) nodeIndex (*p, ("A" + juce::String (i / 12)).toRawUTF8()), (size_t) (i % 12)) != nullptr ? 1 : 0;
        CHECK (made == 186);
        double ms = 0;
        const auto all = render (*e, ms);
        bool finite = true;
        for (int c = 0; c < all.getNumChannels(); ++c)
            for (int k = 0; k < all.getNumSamples(); ++k)
                finite = finite && std::isfinite (all.getSample (c, k));
        std::cout << "  all 186: " << made << " built, peak " << all.getMagnitude (0, all.getNumSamples()) << ", " << ms << " ms\n";
        CHECK (finite);
        CHECK (all.getMagnitude (0, all.getNumSamples()) < 1000.0f);
        // Hostile: unknown kind, setting out of range (clamped), a name.
        bool threw = false;
        try { p->run_command ("insert.add G airwindows_nothing", 0); } catch (const std::exception&) { threw = true; }
        CHECK (threw);
        p->run_command ("insert.set G 1 gain 7", 0);
        b.rebuild (*p, resolve);
        CHECK (std::isfinite (level()));
        dir.deleteRecursively();
    });

    run ("M3 finish: overlapping clips: the top one plays, an equal-gain join nulls, nothing doubles", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile a (".wav");
        // At the rate the test engine renders (44.1 kHz), as the app runs
        // the device at the song's rate (ADR-0003): a clip resampled on the
        // way in starts its converter cold at a join, which a 10 ms
        // crossfade is too short to hide.
        writeTone (a.getFile(), 44100, 1000, 2.0); // 2 s of a -12 dBFS tone
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [&] (const juce::String&) { return a.getFile(); };
        double ms = 0;
        auto renderSong = [&] (std::initializer_list<const char*> lines)
        {
            auto p = bl::project_new();
            p->run_command ("track.add audio A", 0);
            try { while (true) p->run_command ("insert.remove master 1", 0); } catch (const std::exception&) {}
            for (auto line : lines)
                p->run_command (line, 0);
            b.rebuild (*p, resolve);
            return render (*e, ms);
        };
        const auto one = renderSong ({ "clip.add A a 0 96000" });
        // The same audio cut at 1 s and laid back over itself, the second
        // half on top with a 10 ms equal-gain (linear) fade in: the join's
        // crossfade must sum back to the one clip.
        const auto spliced = renderSong ({ "clip.add A a 0 60000", "clip.add A a 48000 48000 --offset 48000",
                                           "clip.fade A#2 in 480 --shape linear" });
        // Overlapping, default (equal power) 10 ms join: no doubling where
        // they overlap, only the top clip's level.
        const auto overlap = renderSong ({ "clip.add A a 0 96000", "clip.add A a 24000 48000 --offset 24000" });
        const int n = juce::jmin (one.getNumSamples(), spliced.getNumSamples(), overlap.getNumSamples());
        float worst = 0.0f;
        for (int c = 0; c < one.getNumChannels(); ++c)
            for (int k = 0; k < juce::jmin (n, 95000); ++k)
                worst = juce::jmax (worst, std::abs (one.getSample (c, k) - spliced.getSample (c, k)));
        const auto rms = [&] (const juce::AudioBuffer<float>& buf, double from, double secs)
        {
            return juce::Decibels::gainToDecibels (buf.getRMSLevel (0, (int) (from * 48000), (int) (secs * 48000)));
        };
        std::cout << "  splice null: " << juce::Decibels::gainToDecibels (worst, -200.0f) << " dB; overlap level "
                  << rms (overlap, 0.6, 0.3) << " dB vs one clip " << rms (one, 0.6, 0.3) << " dB\n";
        CHECK (juce::Decibels::gainToDecibels (worst, -200.0f) < -60.0f);
        CHECK (std::abs (rms (overlap, 0.6, 0.3) - rms (one, 0.6, 0.3)) < 0.1f);
        CHECK (std::abs (rms (overlap, 0.2, 0.2) - rms (one, 0.2, 0.2)) < 0.1f);
    });

    run ("M1 gap: the metronome plays its whole level range, -60 to +6 dB", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [] (const juce::String&) { return juce::File(); };
        auto p = bl::project_new();
        const auto peakOfFile = [] (const juce::File& f)
        {
            juce::WavAudioFormat wav;
            std::unique_ptr<juce::AudioFormatReader> r (wav.createReaderFor (f.createInputStream().release(), true));
            if (r == nullptr)
                return -1.0f;
            juce::AudioBuffer<float> buf ((int) r->numChannels, (int) r->lengthInSamples);
            r->read (&buf, 0, buf.getNumSamples(), 0, true, true);
            return buf.getMagnitude (0, buf.getNumSamples());
        };
        const auto stock = [] (bool big)
        {
            juce::WavAudioFormat wav;
            std::unique_ptr<juce::AudioFormatReader> r (wav.createReaderFor (
                new juce::MemoryInputStream (big ? te::TracktionBinaryData::bigclick_wav : te::TracktionBinaryData::littleclick_wav,
                                             (size_t) (big ? te::TracktionBinaryData::bigclick_wavSize : te::TracktionBinaryData::littleclick_wavSize), false), true));
            juce::AudioBuffer<float> buf ((int) r->numChannels, (int) r->lengthInSamples);
            r->read (&buf, 0, buf.getNumSamples(), 0, true, true);
            return buf.getMagnitude (0, buf.getNumSamples());
        };
        struct Case { const char* cmd; float volumeDb; float soundDb; };
        for (const auto& c : { Case { "click.level -30", -14.0f, -16.0f }, Case { "click.level -60", -14.0f, -46.0f },
                               Case { "click.level 6", 0.0f, 6.0f }, Case { "click.level -6", -6.0f, 0.0f } })
        {
            p->run_command (c.cmd, 0);
            b.rebuild (*p, resolve);
            const auto vol = juce::Decibels::gainToDecibels (e->getClickTrackVolume());
            const auto big = bl::EditBinder::clickSound (engine, true);
            const auto little = bl::EditBinder::clickSound (engine, false);
            float heard = vol;
            if (c.soundDb != 0.0f)
            {
                CHECK (big.isNotEmpty() && little.isNotEmpty());
                heard += juce::Decibels::gainToDecibels (peakOfFile (juce::File (big)) / stock (true));
                CHECK (std::abs (juce::Decibels::gainToDecibels (peakOfFile (juce::File (little)) / stock (false)) - c.soundDb) < 0.05f);
            }
            else
            {
                CHECK (big.isEmpty() && little.isEmpty());
            }
            std::cout << "  " << c.cmd << ": volume " << vol << " dB, heard at " << heard << " dB\n";
            CHECK (std::abs (vol - c.volumeDb) < 0.05f);
            CHECK (std::abs (heard - juce::jlimit (-60.0f, 6.0f, c.volumeDb + c.soundDb)) < 0.005f || c.soundDb == 0.0f);
            CHECK (std::abs (heard - (c.volumeDb + c.soundDb)) < 0.05f);
        }
        // A deleted cache file is written again at the next rebuild.
        p->run_command ("click.level -40", 0);
        b.rebuild (*p, resolve);
        juce::File (bl::EditBinder::clickSound (engine, true)).deleteFile();
        b.rebuild (*p, resolve);
        CHECK (juce::File (bl::EditBinder::clickSound (engine, true)).existsAsFile());
        p->run_command ("click.level 0", 0);
        b.rebuild (*p, resolve);
        CHECK (bl::EditBinder::clickSound (engine, true).isEmpty());
    });

    run ("M3 finish: a clip's gain line is heard, in every piece of it", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile a (".wav");
        writeTone (a.getFile(), 44100, 1000, 3.0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        auto resolve = [&] (const juce::String&) { return a.getFile(); };
        double ms = 0;
        auto p = bl::project_new();
        p->run_command ("track.add audio A", 0);
        try { while (true) p->run_command ("insert.remove master 1", 0); } catch (const std::exception&) {}
        p->run_command ("clip.add A a 0 144000", 0);
        const auto rms = [&] (const juce::AudioBuffer<float>& buf, double from, double secs)
        {
            const double r = lastRenderRate;
            return juce::Decibels::gainToDecibels (buf.getRMSLevel (0, (int) (from * r), (int) (secs * r)));
        };
        b.rebuild (*p, resolve);
        const auto flat = render (*e, ms);
        // Down 12 dB over the first second, then level; back up at the end.
        p->run_command ("clip.line A#1 0=0 1s=-12 2s=-12 3s=0", 0);
        b.rebuild (*p, resolve);
        const auto lined = render (*e, ms);
        const float start = rms (lined, 0.0, 0.02) - rms (flat, 0.0, 0.02);
        const float held = rms (lined, 1.2, 0.6) - rms (flat, 1.2, 0.6);
        std::cout << "  gain line: " << start << " dB at the start, " << held << " dB held\n";
        CHECK (std::abs (start) < 0.6f);
        CHECK (std::abs (held + 12.0f) < 0.1f);
        // Split in the held part: both pieces keep the line.
        p->run_command ("clip.split A#1 1.5s", 0);
        b.rebuild (*p, resolve);
        const auto split = render (*e, ms);
        CHECK (std::abs (rms (split, 1.6, 0.3) - rms (lined, 1.6, 0.3)) < 0.1f);
        CHECK (std::abs (rms (split, 1.2, 0.25) - rms (lined, 1.2, 0.25)) < 0.1f);
        // Flatten it: no plugin, as before.
        p->run_command ("clip.line A#1", 0);
        p->run_command ("clip.line A#2", 0);
        b.rebuild (*p, resolve);
        const auto again = render (*e, ms);
        CHECK (std::abs (rms (again, 1.2, 0.6) - rms (flat, 1.2, 0.6)) < 0.05f);
        // The table read stays sane at its ends and with junk in it.
        bl::ClipGainPlugin* probe = nullptr;
        auto made = e->getPluginCache().createNewPlugin (bl::ClipGainPlugin::xmlTypeName, {});
        probe = dynamic_cast<bl::ClipGainPlugin*> (made.get());
        CHECK (probe != nullptr);
        if (probe != nullptr)
        {
            CHECK (probe->gainAt (5.0) == 1.0f); // no table: unity
            probe->setLine ({ 1.0f, std::numeric_limits<float>::quiet_NaN(), 0.5f, 1.0e9f }, 0, 100, 48000.0);
            CHECK (probe->gainAt (-1.0e12) == 1.0f);
            CHECK (std::isfinite (probe->gainAt (101.5)) && probe->gainAt (102.0) == 0.5f);
            CHECK (probe->gainAt (1.0e12) == 16.0f);
        }
    });

    run ("M6: the transport plays, stops and moves; refuses in words; and keeps what was recorded", []
    {
        te::Engine engine { "BacklineTests", nullptr, std::make_unique<HeadlessBehaviour>() };
        bl::registerBuiltInPlugins (engine);
        juce::TemporaryFile tmp (".backline");
        auto p = bl::project_create_at (bl::toRust (tmp.getFile().getFullPathName()), "Transport");
        p->run_command ("track.add audio Vox", 0);
        auto e = bl::createBindableEdit (engine);
        bl::EditBinder b (*e);
        b.rebuild (*p, [] (const juce::String&) { return juce::File(); });
        bl::Recorder rec (*e, b);
        bl::Transport t (*e, rec);
        juce::StringArray lost;
        t.onLost = [&] (const juce::String& why) { lost.add (why); };
        const double rate = 48000.0;
        auto& dm = engine.getDeviceManager();

        // No device: said, not silently ignored.
        dm.deviceManager.closeAudioDevice();
        CHECK (t.play().contains ("audio device"));
        CHECK (! t.poll (rate).playing);
        // Nothing armed comes before the missing device.
        CHECK (t.record (*p).contains ("Arm a track"));

        // Any place at all is somewhere in the song.
        const auto longest = (int64_t) (te::Edit::getMaximumEditEnd().inSeconds() * rate);
        for (auto at : { std::numeric_limits<int64_t>::min(), (int64_t) -1, (int64_t) 0, (int64_t) 96000,
                         std::numeric_limits<int64_t>::max() })
        {
            CHECK (t.moveTo (at, rate).isEmpty());
            CHECK (t.poll (rate).position == juce::jlimit ((int64_t) 0, longest, at));
        }
        CHECK (t.moveTo (5, 0.0).isEmpty()); // no rate: nothing to do, no fall
        t.moveTo (96000, rate);

        // A device run by hand.
        te::HostedAudioDeviceInterface::Parameters params;
        params.sampleRate = rate;
        params.blockSize = 256;
        auto& io = dm.getHostedAudioDeviceInterface();
        io.initialise (params);
        io.prepareToPlay (rate, params.blockSize);
        dm.dispatchPendingUpdates();
        for (auto in : dm.getWaveInputDevices())
            in->setEnabled (true);
        dm.dispatchPendingUpdates();
        juce::AudioBuffer<float> buf (2, params.blockSize);
        auto sound = [&] (int blocks)
        {
            for (int i = 0; i < blocks; ++i)
            {
                for (int c = 0; c < 2; ++c)
                    for (int n = 0; n < params.blockSize; ++n)
                        buf.setSample (c, n, 0.25f);
                juce::MidiBuffer midi;
                io.processBlock (buf, midi);
                if (i % 16 == 0)
                    juce::MessageManager::getInstance()->runDispatchLoopUntil (5);
            }
        };

        CHECK (t.play().isEmpty());
        // With no settings saved yet, as on a first launch, the engine finds
        // its MIDI devices about now and stops for them.
        for (int i = 0; i < 100; ++i)
        {
            sound (1);
            CHECK (t.poll (rate).playing);
        }
        auto s = t.poll (rate);
        std::cout << "  after 100 blocks from 96000: " << s.position << "\n";
        CHECK (s.playing && ! s.recording && s.position > 96000 && s.position <= 96000 + 101 * 256);
        CHECK (t.play().isEmpty()); // again: still playing

        // The list of devices changes while playing (a keyboard plugged in):
        // the engine stops for it, and the song carries on from there.
        for (int turn = 0; turn < 3; ++turn)
        {
            const auto before = t.poll (rate).position;
            auto ins = dm.getWaveInputDevices();
            CHECK (ins.size() == 2);
            ins.back()->setEnabled (turn % 2 == 1);
            bool dropped = false;
            for (int i = 0; i < 40; ++i)
            {
                sound (8);
                juce::MessageManager::getInstance()->runDispatchLoopUntil (10);
                const auto now = t.poll (rate);
                dropped = dropped || ! now.playing || now.position < before;
            }
            CHECK (! dropped);
            CHECK (e->getTransport().isPlaying() && t.poll (rate).position > before + 40 * 256);
        }
        CHECK (lost.isEmpty());
        // Stopped by something else, with no change of devices: it stays so.
        juce::MessageManager::getInstance()->runDispatchLoopUntil (400);
        t.poll (rate);
        e->getTransport().stop (false, false);
        for (int i = 0; i < 20; ++i)
        {
            juce::MessageManager::getInstance()->runDispatchLoopUntil (20);
            t.poll (rate);
        }
        CHECK (! t.poll (rate).playing && ! e->getTransport().isPlaying() && lost.isEmpty());
        CHECK (t.play().isEmpty());
        t.stop();
        CHECK (! t.poll (rate).playing);
        t.stop();

        // A take, handed over at once when the song is about to close.
        p->run_command ("arm Vox", 0);
        b.rebuild (*p, [] (const juce::String&) { return juce::File(); });
        std::vector<bl::Recorder::Take> takes;
        rec.onTakes = [&] (std::vector<bl::Recorder::Take> got) { for (auto& x : got) takes.push_back (x); };
        t.moveTo (48000, rate);
        std::atomic<bool> running { true };
        // Recording waits for the device's next block, so the device needs a
        // thread of its own here.
        auto feed = [&]
        {
            juce::AudioBuffer<float> in (2, params.blockSize);
            while (running)
            {
                for (int c = 0; c < 2; ++c)
                    juce::FloatVectorOperations::fill (in.getWritePointer (c), 0.25f, params.blockSize);
                juce::MidiBuffer midi;
                io.processBlock (in, midi);
                std::this_thread::sleep_for (std::chrono::milliseconds (2));
            }
        };
        std::thread device (feed);
        auto wait = [&] (int ms)
        {
            for (int i = 0; i < ms; i += 20)
            {
                juce::MessageManager::getInstance()->runDispatchLoopUntil (20);
                t.poll (rate);
            }
        };
        // A new song counts in for a bar. Stopped before it's over, nothing
        // was played: no take, and the playhead is back where it was.
        CHECK (t.record (*p).isEmpty());
        wait (200);
        CHECK (t.poll (rate).recording && t.poll (rate).position < 48000);
        t.stop();
        rec.flush();
        CHECK (takes.empty() && ! t.poll (rate).recording);
        wait (100);
        CHECK (std::abs (t.poll (rate).position - 48000) < 480);

        p->run_command ("countin 0", 0);
        b.rebuild (*p, [] (const juce::String&) { return juce::File(); });
        t.moveTo (48000, rate);
        CHECK (t.record (*p).isEmpty());
        wait (400);
        CHECK (t.poll (rate).recording);
        CHECK (t.moveTo (0, rate).contains ("Stop recording"));
        CHECK (t.poll (rate).recording);
        t.stop();
        CHECK (takes.empty()); // not in the middle of the engine's own stop
        rec.flush();
        CHECK (takes.size() == 1);
        rec.flush();
        CHECK (takes.size() == 1);
        if (takes.size() == 1)
        {
            std::cout << "  take at " << takes[0].startSample << "\n";
            CHECK (takes[0].file.existsAsFile());
            CHECK (std::abs (takes[0].startSample - 48000) < 4800);
            CHECK (p->add_recorded_take (bl::toRust (takes[0].nodeId), bl::toRust (takes[0].file.getFullPathName()),
                                         takes[0].startSample, "2026-12-22", "10:00:00").length > 0);
        }
        // The rest of the takes' handover finds nothing left.
        juce::MessageManager::getInstance()->runDispatchLoopUntil (20);
        CHECK (takes.size() == 1);

        // The audio device restarts in the middle of a take: the take ends
        // there and is kept, though the engine would have deleted it.
        const int usualScan = dm.getMidiDeviceScanIntervalSeconds();
        CHECK (usualScan > 0);
        takes.clear();
        t.moveTo (48000, rate);
        CHECK (t.record (*p).isEmpty());
        wait (400);
        CHECK (t.poll (rate).recording);
        CHECK (dm.getMidiDeviceScanIntervalSeconds() == 0); // no rescan now
        running = false;
        device.join();
        io.prepareToPlay (rate, 128);
        wait (100);
        CHECK (! t.poll (rate).recording);
        CHECK (dm.getMidiDeviceScanIntervalSeconds() == usualScan);
        CHECK (takes.size() == 1 && takes[0].file.existsAsFile() && takes[0].file.getSize() > 10000);
        CHECK (lost.size() == 1 && lost[0].contains ("restarted") && lost[0].contains ("kept"));
        lost.clear();
        io.prepareToPlay (rate, params.blockSize);
        wait (100);
        running = true;
        device = std::thread (feed);

        // The device goes away while playing: stopped, and said once.
        CHECK (t.play().isEmpty());
        juce::MessageManager::getInstance()->runDispatchLoopUntil (50);
        CHECK (t.poll (rate).playing);
        running = false;
        device.join();
        dm.deviceManager.closeAudioDevice();
        CHECK (! t.poll (rate).playing);
        t.poll (rate);
        CHECK (lost.size() == 1 && lost[0].contains ("went away"));
        CHECK (! e->getTransport().isPlaying());
        CHECK (t.play().contains ("audio device"));

        p->close_session();
        dm.removeHostedAudioDeviceInterface();
        tmp.getFile().deleteRecursively();
    });

    run ("session state survives a restart, tolerates bad files", []
    {
        bl::SessionState s;
        s.projectPath = "C:/Songs/My Song.backline";
        s.playheadSeconds = 83.25;
        s.pixelsPerSecond = 120.0;
        s.scroll = { 400, 88 };
        s.collapsedNodes = { "1@42", "3@7" };
        s.diagnosticsVisible = true;
        s.streamSafe = true;
        s.actionOverlay = true;
        s.windowState = "10 20 1280 800";
        s.canvasState = "tab=mixer\nzoom=12.5\n";
        s.writtenByVersion = "0.1.0";

        juce::TemporaryFile tmp (".json");
        CHECK (s.save (tmp.getFile()));
        CHECK (bl::SessionState::load (tmp.getFile()) == s);

        bl::SessionState out;
        CHECK (! bl::SessionState::fromJson ("not json", out));
        CHECK (out == bl::SessionState {});
        CHECK (bl::SessionState::load (juce::File()) == bl::SessionState {});

        // Bad values are clamped; unknown keys and wrong types are ignored.
        CHECK (bl::SessionState::fromJson (R"({"px_per_s": -5, "scroll_x": -9, "playhead_s": "x", "future_key": 1, "collapsed": [1, "a"]})", out));
        CHECK (out.pixelsPerSecond == 1.0);
        CHECK (out.scroll.x == 0);
        CHECK (out.playheadSeconds == 0.0);
        CHECK (out.collapsedNodes == juce::StringArray { "a" });
    });

    run ("bridge: commands run from C++ and mistakes arrive as exceptions", []
    {
        auto p = bl::project_new();
        auto said = p->run_command ("track.add audio \"Lead Vox\"", 0);
        CHECK (std::string (said).find ("Lead Vox") != std::string::npos);
        p->run_command ("fader.set \"Lead Vox\" -4.5", 0);
        CHECK (p->nodes()[0].fader_db == -4.5);

        bool threw = false;
        try { p->run_command ("fader.set Nobody 0", 0); }
        catch (const std::exception& e) { threw = std::string (e.what()).find ("Nobody") != std::string::npos; }
        CHECK (threw);

        CHECK (std::string (bl::command_help ("")).find ("fader.set") != std::string::npos);
        CHECK (std::string (p->command_log()).find ("fader.set") != std::string::npos);
    });

    run ("dev notes write a readable bundle", []
    {
        CHECK (bl::devNoteSlug ("The fader jumps when I undo!! twice") == "the-fader-jumps-when-i-undo");
        CHECK (bl::devNoteSlug ("???") == "note");

        auto dir = juce::File::createTempFile ("devnotes");
        bl::DevNote n;
        n.text = "Fader jumps after undo";
        n.buildVersion = "0.1.0";
        n.projectTitle = "Song";
        n.playheadSeconds = 75.5;
        n.recentLog = { "a", "b" };
        juce::Image img (juce::Image::RGB, 8, 8, true);
        auto f = bl::writeDevNote (dir, n, img);
        CHECK (f.isDirectory());
        auto md = f.getChildFile ("note.md").loadFileAsString();
        CHECK (md.contains ("Fader jumps after undo"));
        CHECK (md.contains ("1:15.500"));
        CHECK (md.contains ("(not saved)"));
        CHECK (f.getChildFile ("log.txt").loadFileAsString() == "a\nb\n");
        CHECK (f.getChildFile ("screen.png").getSize() > 0);
        auto g = bl::writeDevNote (dir, n);
        CHECK (g.isDirectory() && g != f); // same second: a second folder, not an overwrite
        dir.deleteRecursively();
    });

    run ("realtime guard catches allocations on the audio thread", []
    {
        if (! bl::rt::isEnabled())
        {
            std::cout << "  (guard compiled out in this configuration; skipped)\n";
            return;
        }
        bl::rt::setAssertOnViolation (false);
        auto before = bl::rt::getViolationCount();
        {
            auto* outside = new int (1);
            delete outside;
        }
        CHECK (bl::rt::getViolationCount() == before);
        {
            bl::rt::ScopedNoAlloc guard;
            auto* inside = new int (2);
            delete inside;
        }
        CHECK (bl::rt::getViolationCount() == before + 1);
    });

    run ("crash reporter writes a readable report", []
    {
        juce::TemporaryFile tmpDir;
        auto dir = tmpDir.getFile();
        dir.createDirectory();
        bl::CrashReporter::install (dir);
        bl::log_info ("before the crash");
        auto f = bl::CrashReporter::writeReport ("test", "frame 0\nframe 1");
        auto text = f.loadFileAsString();
        CHECK (text.contains ("Backline crash report"));
        CHECK (text.contains ("before the crash"));
        CHECK (bl::CrashReporter::pendingReports().size() == 1);
        bl::CrashReporter::markSeen (f);
        CHECK (bl::CrashReporter::pendingReports().isEmpty());
        dir.deleteRecursively();
    });

    run ("metrics: audio-thread reports reach the snapshot", []
    {
        auto before = bl::metrics_snapshot().xruns;
        bl::rt_xrun (1234);
        bl::rt_audio_load (0.25f);
        CHECK (bl::metrics_snapshot().xruns == before + 1);
        CHECK (bl::metrics_snapshot().audio_load == 0.25f);
    });

    std::cout << "\n" << checks << " checks, " << failures << " failed\n";
    return failures == 0 ? 0 : 1;
}
