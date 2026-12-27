// SPDX-License-Identifier: GPL-3.0-or-later
// DspPlugin: one of Backline's own built-in plugins (bl-dsp, Rust) on a
// track or bus. The binder sets its kind and values; the audio thread runs
// the Rust processor in place. Its delay is reported, so the engine lines
// everything up (PDC).
#pragma once

#include <atomic>
#include "BacklineEngine.h"

namespace bl
{

class DspPlugin : public tracktion::Plugin
{
public:
    static const char* getPluginName() { return "Built-in"; }
    static inline const char* xmlTypeName = "bl_dsp";

    explicit DspPlugin (tracktion::PluginCreationInfo info) : tracktion::Plugin (info) {}
    ~DspPlugin() override { notifyListenersOfDeletion(); }

    /** What to run and its values (catalogue order). Message thread, before
        the plugin joins a track; values may change later with setValue. */
    void setup (const juce::String& kind, std::vector<float> values);
    void setValue (size_t index, float value);
    float getValue (size_t index) const { return index < values.size() ? values[index] : 0.0f; }
    /** Everything set on it, in words (EditBinder::describeAll). */
    juce::String describe() const;
    /** What moves its settings by itself (plan §2d). Message thread, before
        the plugin joins a track. */
    void setModulators (std::vector<BridgeModulator>);
    /** The song's time, which it follows from then on wherever it changes.
        Message thread, before the plugin joins a track. */
    void setClock (const SongClock& c) { clock.emplace (c.share()); }
    /** The automation lanes it follows; new ones go in here while it plays. */
    SettingLanes& getLanes() noexcept { return *lanes; }
    /** Where setting `index` stands on its travel (0..1), or -1 if nothing
        moves it. Any thread. */
    float getModulated (size_t index) const { return dsp ? (*dsp)->modulated ((uint32_t) index) : -1.0f; }
    /** How much of it is heard beside the sound going in, in percent
        (plan §2v). Any time. */
    void setMix (float percent);
    /** Auto gain-match and delta listen (plan §2l). Any time. */
    void setMatching (bool gainMatch, bool delta);
    /** Pass the dry sound, as late as the processed one, so the track stays
        in time with the rest (Tracktion's own bypass doesn't delay it). */
    void setBypassed (bool);
    bool isBypassed() const { return bypassed; }
    /** Not in the playback graph at all, so without its delay. The caller
        restarts playback. */
    void setLeftOut (bool b) { leftOut = b; }
    bool isLeftOut() const { return leftOut; }
    bool isDisabled() override { return leftOut; }
    /** The gain-match trim now, dB. */
    float getMatchTrimDb() const { return dsp ? (*dsp)->match_trim_db() : 0.0f; }
    juce::String getKind() const { return kind; }
    /** Gain reduction now (dB, 0 or below), for a GR meter. */
    float getReductionDb() const { return dsp ? (*dsp)->reduction_db() : 0.0f; }

    juce::String getName() const override           { return displayName; }
    juce::String getPluginType() override            { return xmlTypeName; }
    juce::String getSelectableDescription() override { return getName(); }
    bool canBeAddedToClip() override                 { return false; }
    bool needsConstantBufferSize() override          { return false; }
    double getLatencySeconds() override;
    /** A compressor or gate takes a sidechain key on inputs 3 and 4. */
    void getChannelNames (juce::StringArray* ins, juce::StringArray* outs) override;
    bool isKeyable() const { return kind == "compressor" || kind == "gate"; }
    /** Channels the last block arrived with, and whether it was keyed (tests, diagnostics). */
    int getLastChannels() const { return lastChannels.load (std::memory_order_relaxed); }
    bool wasKeyed() const { return keyedNow.load (std::memory_order_relaxed); }

    void initialise (const tracktion::PluginInitialisationInfo&) override;
    void deinitialise() override {}
    void reset() override;
    void applyToBuffer (const tracktion::PluginRenderContext&) override;

private:
    juce::String kind, displayName { getPluginName() };
    std::vector<float> values;
    std::vector<BridgeModulator> modulators;
    std::optional<rust::Box<SongClock>> clock;
    rust::Box<SettingLanes> lanes { setting_lanes_new() };
    float mix = 100.0f;
    bool gainMatch = false, deltaListen = false, bypassed = false, leftOut = false;
    std::optional<rust::Box<Dsp>> dsp;
    double rate = 0, expectedLatency = 0;
    std::atomic<int> lastChannels { 0 };
    std::atomic<bool> keyedNow { false };
};

} // namespace bl
