// What the C++ tests share: checks and named runs, a test plugin with a
// delay, test tones, an offline render, and golden files.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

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
#include "GainPlugin.h"
#include "DspPlugin.h"
#include "PreviewPlugin.h"

#include <atomic>
#include <functional>
#include <iostream>
#include <limits>
#include <thread>

namespace te = tracktion;

inline int failures = 0;
inline int checks = 0;
inline bool updateGolden = false;
/** `--only text`: just the tests with this in their name (while working). */
inline juce::String only;
/** `--part 2/4`: every fourth test, from the second. All four at once, each
    with a HOME of its own, take a quarter of the time. */
inline int part = 1, parts = 1;

inline void check (bool ok, const char* what, const char* file, int line)
{
    ++checks;
    if (! ok)
    {
        ++failures;
        std::cerr << "  FAIL " << file << ":" << line << ": " << what << "\n";
    }
}
#define CHECK(x) check ((x), #x, __FILE__, __LINE__)

inline void run (const char* name, const std::function<void()>& fn)
{
    if (only.isNotEmpty() && ! juce::String (name).containsIgnoreCase (only))
        return;
    static int number = 0;
    if (number++ % parts != part - 1)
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
inline void writeTone (const juce::File& f, double rate, double hz, double seconds, double phase = 0.0)
{
    juce::WavAudioFormat wav;
    std::unique_ptr<juce::AudioFormatWriter> w (wav.createWriterFor (new juce::FileOutputStream (f), rate, 1, 24, {}, 0));
    juce::AudioBuffer<float> b (1, (int) (rate * seconds));
    for (int i = 0; i < b.getNumSamples(); ++i)
        b.setSample (0, i, 0.25f * (float) std::sin (2.0 * juce::MathConstants<double>::pi * hz * i / rate + phase));
    w->writeFromAudioSampleBuffer (b, 0, b.getNumSamples());
}

/** A stereo test tone with sound on the left only, written as a WAV file. */
inline void writeLeftOnly (const juce::File& f, double rate, double hz, double seconds)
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
inline float sideOf (const juce::AudioBuffer<float>& b)
{
    float m = 0;
    if (b.getNumChannels() >= 2)
        for (int i = 0; i < b.getNumSamples(); ++i)
            m = juce::jmax (m, std::abs (b.getSample (0, i) - b.getSample (1, i)));
    return m;
}

/** The sample rate of the last offline render. */
inline double lastRenderRate = 0;

/** Render the whole Edit offline and read it back. */
inline juce::AudioBuffer<float> render (te::Edit& edit, double& millis)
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

inline float peakOf (const juce::AudioBuffer<float>& b)
{
    float m = 0;
    for (int c = 0; c < b.getNumChannels(); ++c)
        m = juce::jmax (m, b.getMagnitude (c, 0, b.getNumSamples()));
    return m;
}

inline int nodeIndex (const bl::Project& p, const char* name)
{
    auto nodes = p.nodes();
    for (size_t i = 0; i < nodes.size(); ++i)
        if (bl::toJuce (nodes[i].name) == name)
            return (int) i;
    return -1;
}

inline juce::File goldenDir()  { return juce::File (BL_GOLDEN_DIR); }

inline void compareGolden (const juce::String& name, const juce::String& actual)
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
