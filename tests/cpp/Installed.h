// A plugin as an installed one is, for the tests that need one.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include "PluginCalls.h"
#include "Stage.h"

namespace
{
inline void lines (Stage& s, std::initializer_list<const char*> all)
{
    for (const char* l : all)
        s.run (l);
}

/** A plugin as an installed one is: found by a scan, run by the engine. Its
    first parameter is its gain, the same for a whole block. It's `late` frames
    late, and says it's `says`. */
struct Hosted : juce::AudioPluginInstance
{
    Hosted() : juce::AudioPluginInstance (BusesProperties().withInput ("In", juce::AudioChannelSet::stereo()).withOutput ("Out", juce::AudioChannelSet::stereo()))
    {
        static_cast<juce::AudioProcessor&> (*this).addParameter (gain = new juce::AudioParameterFloat (juce::ParameterID { "gain", 1 }, "Gain", juce::NormalisableRange<float> (0.0f, 1.0f), 0.25f));
        static_cast<juce::AudioProcessor&> (*this).addParameter (new juce::AudioParameterBool (juce::ParameterID { "flip", 1 }, "Flip", false));
    }
    ~Hosted() override { now (bl::Doing::close); }
    /** Called as it does each thing, to make it go wrong there. */
    static inline std::function<void (bl::Doing)> at;
    static void now (bl::Doing d) { if (at) at (d); }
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
    static inline std::atomic<int> late { 0 }, says { 0 };
    /** From here on, in every one there is, as it plays. */
    static void setLate (int frames, int said) { late = frames; says = said; }

    void prepareToPlay (double, int) override
    {
        now (bl::Doing::prepare);
        line.setSize (2, 1 << 17);
        line.clear();
        setLatencySamples (says);
    }
    void releaseResources() override {}
    void processBlock (juce::AudioBuffer<float>& b, juce::MidiBuffer&) override
    {
        now (bl::Doing::play);
        const auto mask = line.getNumSamples() - 1;
        for (int c = 0; late > 0 && c < b.getNumChannels(); ++c)
            for (int i = 0; i < b.getNumSamples(); ++i)
            {
                auto* l = line.getWritePointer (juce::jmin (c, 1));
                l[(pos + i) & mask] = b.getSample (c, i);
                b.setSample (c, i, l[(pos + i - late) & mask]);
            }
        pos = (pos + b.getNumSamples()) & mask;
        b.applyGain (gain->get());
        if (broken)
            b.applyGain (std::numeric_limits<float>::quiet_NaN());
    }
    /** Tracktion delays what's bypassed itself. */
    void processBlockBypassed (juce::AudioBuffer<float>&, juce::MidiBuffer&) override {}
    static inline double tail = 0;
    double getTailLengthSeconds() const override { return tail; }
    bool acceptsMidi() const override { return false; }
    bool producesMidi() const override { return false; }
    juce::AudioProcessorEditor* createEditor() override { now (bl::Doing::window); return nullptr; }
    bool hasEditor() const override { return at != nullptr; }
    int getNumPrograms() override { return 1; }
    int getCurrentProgram() override { return 0; }
    void setCurrentProgram (int) override {}
    const juce::String getProgramName (int) override { return {}; }
    void changeProgramName (int, const juce::String&) override {}
    /** What it says its settings are, besides its gain. */
    void getStateInformation (juce::MemoryBlock& m) override
    {
        now (bl::Doing::keep);
        const float g = gain->get();
        m.append (&stated, sizeof stated);
        m.append (&g, sizeof g);
    }
    void setStateInformation (const void* d, int size) override
    {
        now (bl::Doing::settings);
        float g = 0;
        if (size != (int) (sizeof stated + sizeof g))
            return;
        std::memcpy (&g, (const char*) d + sizeof stated, sizeof g);
        gain->setValueNotifyingHost (g);
    }

    juce::AudioParameterFloat* gain;
    static inline std::atomic<bool> broken { false };
    juce::AudioBuffer<float> line;
    int pos = 0;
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
    void createPluginInstance (const juce::PluginDescription&, double, int, PluginCreationCallback done) override { Hosted::now (bl::Doing::load); done (std::make_unique<Hosted>(), {}); }
    bool requiresUnblockedMessageThreadDuringCreation (const juce::PluginDescription&) const override { return false; }
};

inline void install (Stage& s)
{
    auto& pm = s.engine.getPluginManager();
    pm.pluginFormatManager.addFormat (new HostedFormat());
    pm.knownPluginList.addType (Hosted::about());
}

/** What plugins say comes by message, and some of those send another: until
    the ones waiting now have come, a few times over. */
inline void messages()
{
    for (int i = 0; i < 4; ++i)
    {
        auto come = std::make_shared<bool> (false);
        juce::MessageManager::callAsync ([come] { *come = true; });
        while (! *come)
            juce::MessageManager::getInstance()->runDispatchLoopUntil (1);
    }
}
} // namespace
