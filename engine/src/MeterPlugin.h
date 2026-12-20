// SPDX-License-Identifier: GPL-3.0-or-later
// MeterPlugin: the smart-meter tap on a track or the master. It passes audio
// through untouched and feeds one slot of a MeterBank (bl-meters, Rust) on
// the audio thread; the GUI reads the bank.
#pragma once

#include "BacklineEngine.h"

namespace bl
{

/** Owns a MeterBank; shared by the binder and every MeterPlugin it placed,
    so a plugin still running after a rebuild never meters into freed memory. */
struct MeterTap
{
    explicit MeterTap (uint32_t slots) : bank (meter_bank_new (slots)) {}
    rust::Box<MeterBank> bank;
};

class MeterPlugin : public tracktion::Plugin
{
public:
    static const char* getPluginName() { return "Meter"; }
    static inline const char* xmlTypeName = "bl_meter";

    explicit MeterPlugin (tracktion::PluginCreationInfo info) : tracktion::Plugin (info) {}
    ~MeterPlugin() override { notifyListenersOfDeletion(); }

    /** Which bank and slot to feed. Call before the plugin joins a track. */
    void setTap (std::shared_ptr<MeterTap>, uint32_t slot, bool truePeak);

    juce::String getName() const override           { return getPluginName(); }
    juce::String getPluginType() override            { return xmlTypeName; }
    juce::String getSelectableDescription() override { return getName(); }
    bool canBeAddedToClip() override                 { return false; }
    bool needsConstantBufferSize() override          { return false; }

    void initialise (const tracktion::PluginInitialisationInfo&) override;
    void deinitialise() override {}
    void applyToBuffer (const tracktion::PluginRenderContext&) override;

private:
    std::shared_ptr<MeterTap> tap;
    uint32_t slot = 0;
    bool truePeak = false;
};

} // namespace bl
