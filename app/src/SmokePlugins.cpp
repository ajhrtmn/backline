// The smoke test's part about installed plugins: a made-up one is found, its
// window comes up in front, and it's switched off and given back.
// SPDX-License-Identifier: GPL-3.0-or-later
#include "SmokeTest.h"
#include "BacklineApplication.h"

namespace bl
{
namespace
{
struct MadeUpPlugin : juce::AudioPluginInstance
{
    struct Face : juce::AudioProcessorEditor
    {
        explicit Face (MadeUpPlugin& p) : AudioProcessorEditor (p) { setSize (320, 160); }
        ~Face() override { processor.editorBeingDeleted (this); }
        void paint (juce::Graphics& g) override
        {
            g.fillAll (Theme::colour (tokens::color::panel));
            g.setColour (Theme::colour (tokens::color::text));
            g.drawText ("Smoke Pad", getLocalBounds(), juce::Justification::centred);
        }
    };
    static juce::PluginDescription about()
    {
        juce::PluginDescription d;
        d.name = "Smoke Pad";
        d.pluginFormatName = "Smoke";
        d.fileOrIdentifier = "smoke-pad";
        d.uniqueId = d.deprecatedUid = 11;
        d.numInputChannels = d.numOutputChannels = 2;
        return d;
    }
    MadeUpPlugin() : AudioPluginInstance (BusesProperties().withInput ("In", juce::AudioChannelSet::stereo()).withOutput ("Out", juce::AudioChannelSet::stereo())) {}
    void fillInPluginDescription (juce::PluginDescription& d) const override { d = about(); }
    const juce::String getName() const override { return "Smoke Pad"; }
    void prepareToPlay (double, int) override {}
    void releaseResources() override {}
    void processBlock (juce::AudioBuffer<float>&, juce::MidiBuffer&) override {}
    double getTailLengthSeconds() const override { return 0; }
    bool acceptsMidi() const override { return false; }
    bool producesMidi() const override { return false; }
    juce::AudioProcessorEditor* createEditor() override { return new Face (*this); }
    bool hasEditor() const override { return true; }
    int getNumPrograms() override { return 1; }
    int getCurrentProgram() override { return 0; }
    void setCurrentProgram (int) override {}
    const juce::String getProgramName (int) override { return {}; }
    void changeProgramName (int, const juce::String&) override {}
    void getStateInformation (juce::MemoryBlock& m) override { m.append ("pad", 3); }
    void setStateInformation (const void*, int) override {}
};

struct MadeUpFormat : juce::AudioPluginFormat
{
    juce::String getName() const override { return "Smoke"; }
    void findAllTypesForFile (juce::OwnedArray<juce::PluginDescription>& all, const juce::String&) override { all.add (new juce::PluginDescription (MadeUpPlugin::about())); }
    bool fileMightContainThisPluginType (const juce::String& f) override { return f == "smoke-pad"; }
    juce::String getNameOfPluginFromIdentifier (const juce::String& f) override { return f; }
    bool pluginNeedsRescanning (const juce::PluginDescription&) override { return false; }
    bool doesPluginStillExist (const juce::PluginDescription&) override { return true; }
    bool canScanForPlugins() const override { return false; }
    bool isTrivialToScan() const override { return true; }
    juce::StringArray searchPathsForPlugins (const juce::FileSearchPath&, bool, bool) override { return {}; }
    juce::FileSearchPath getDefaultLocationsToSearch() override { return {}; }
    void createPluginInstance (const juce::PluginDescription&, double, int, PluginCreationCallback done) override { done (std::make_unique<MadeUpPlugin>(), {}); }
    bool requiresUnblockedMessageThreadDuringCreation (const juce::PluginDescription&) const override { return false; }
};

juce::DocumentWindow* padsWindow()
{
    for (int i = juce::TopLevelWindow::getNumTopLevelWindows(); --i >= 0;)
        if (auto* w = dynamic_cast<PluginWindow*> (juce::TopLevelWindow::getTopLevelWindow (i)))
            return w;
    return nullptr;
}
} // namespace

void SmokeTest::addPluginSteps()
{
    step ("a plugin is found", [this]
    {
        auto& pm = app.engine->getPluginManager();
        pm.pluginFormatManager.addFormat (new MadeUpFormat());
        pm.knownPluginList.addType (MadeUpPlugin::about());
    }, {});
    type ("track.add audio Padded");
    type ("insert.add Padded \"ext:Smoke:Smoke Pad\"");
    step ("it's in the song", {}, [this] { return app.binder->getNumKeptPlugins() == 1; });
    type ("insert.open Padded 1");
    step ("its window is up", {}, [this]
    {
        auto* w = padsWindow();
        return w != nullptr && w->isVisible() && w->getWidth() >= 320 && PluginWindow::open() == juce::StringArray { "Smoke:Smoke Pad" };
    });
    // Over Backline, not over other programs: a Mac on CI has another in front.
    step ("it's in front of Backline", {}, [this]
    {
        auto* w = padsWindow();
        return w != nullptr && (w->isAlwaysOnTop() || ! juce::Process::isForegroundProcess());
    });
    step ("a picture of it", [] { if (auto* w = padsWindow()) saveImage ("plugin-window", w->createComponentSnapshot (w->getLocalBounds())); }, {});
    type ("plugin.off \"Smoke Pad\"");
    step ("switched off, it's gone with its window, and the slot stays", {}, [this]
    {
        return padsWindow() == nullptr && app.binder->getNumKeptPlugins() == 0 && PluginWatch::run()->off().size() == 1;
    });
    type ("plugins.check on");
    picture ("plugins-off");
    type ("plugin.on \"Smoke Pad\"");
    step ("given back, it plays again", {}, [this] { return app.binder->getNumKeptPlugins() == 1 && PluginWatch::run()->off().empty(); });
    type ("plugins.check off");
    type ("track.delete Padded");
}
} // namespace bl
