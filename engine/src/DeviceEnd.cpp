// SPDX-License-Identifier: GPL-3.0-or-later
#include "DeviceEnd.h"
#include "RealtimeGuard.h"

namespace te = tracktion;

namespace tracktion { inline namespace engine
{
/** The last plugin that made what isn't a number (cmake/TracktionFixes.cmake). */
extern std::atomic<uint64_t> blNotANumber;
}} // namespace tracktion { inline namespace engine

namespace bl
{

namespace
{
/** Tracktion's place for something on all of a device's outputs. */
struct DeviceEnd : juce::AudioProcessor
{
    explicit DeviceEnd (const Ears& e) : ears (e.share()) {}

    void processBlock (juce::AudioBuffer<float>& b, juce::MidiBuffer&) override
    {
        const rt::ScopedNoAlloc noAlloc;
        std::array<size_t, 256> at {};
        const auto channels = juce::jmin ((int) at.size(), b.getNumChannels());
        for (int c = 0; c < channels; ++c)
            at[(size_t) c] = (size_t) b.getWritePointer (c);
        ears->rt_hear (rust::Slice<const size_t> (at.data(), (size_t) channels), (uint32_t) b.getNumSamples(), rate);
    }

    void prepareToPlay (double r, int) override { rate = r > 0 ? r : 48000.0; }
    void releaseResources() override {}
    const juce::String getName() const override { return "Ears"; }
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
    void getStateInformation (juce::MemoryBlock&) override {}
    void setStateInformation (const void*, int) override {}

    rust::Box<Ears> ears;
    std::atomic<double> rate { 48000.0 };
};
}

void guardDevice (te::Engine& engine, const Ears& ears)
{
    engine.getDeviceManager().setGlobalOutputAudioProcessor (std::make_unique<DeviceEnd> (ears));
}

BridgeBlame followGuard (Project& project, const EditBinder& binder, int64_t nowMs)
{
    const auto& ears = binder.getEars();
    if (! ears.wants_a_look (nowMs, te::blNotANumber.load() != 0))
        return {};
    const auto sick = te::EditItemID::fromRawID (te::blNotANumber.exchange (0));
    const auto& song = binder.getSong();
    const auto rows = juce::jmin (binder.getNumBoundTracks(), song.nodes().size());
    std::vector<double> peaks (rows);
    std::unique_ptr<bool[]> shut (new bool[rows + 1]);
    for (size_t i = 0; i < rows; ++i)
    {
        // What leaves the strip, wherever its meter reads.
        const auto& n = song.nodes()[i];
        peaks[i] = binder.meterForNode (i).peak_hold_db + (n.meter_pre ? n.fader_db : 0.0);
        shut[i] = binder.isShut ((int) i, sick);
    }
    shut[rows] = binder.isShut (-1, sick);
    return project.who_was_it (ears, song, rust::Slice<const double> (peaks.data(), rows),
                               rust::Slice<const bool> (shut.get(), rows + 1), nowMs);
}

bool wouldHowl (te::Engine& engine)
{
    const auto setup = engine.getDeviceManager().deviceManager.getAudioDeviceSetup();
    return would_howl (setup.outputDeviceName.toStdString(), setup.inputDeviceName.toStdString());
}

} // namespace bl
