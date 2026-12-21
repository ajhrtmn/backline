// SPDX-License-Identifier: GPL-3.0-or-later
// InstrumentPlugin: one of Backline's stock instruments (bl-dsp, Rust) in
// an instrument track's instrument slot, first on the track. It takes the
// block's MIDI (from clips and live input), turns it into note events in a
// fixed array, and has the Rust instrument render the block on the audio
// thread; nothing here allocates while it plays.

#pragma once
#include <mutex>

#include "BacklineEngine.h"

#include <array>

namespace bl
{

class InstrumentPlugin : public tracktion::Plugin
{
public:
    static const char* getPluginName() { return "Instrument"; }
    static inline const char* xmlTypeName = "bl_instrument";

    explicit InstrumentPlugin (tracktion::PluginCreationInfo info) : tracktion::Plugin (info) {}
    ~InstrumentPlugin() override { notifyListenersOfDeletion(); }

    /** A MIDI FX before the instrument: its kind and values (catalogue order). */
    struct MidiFx
    {
        juce::String kind;
        std::vector<float> values;
    };

    /** What to play and its values (catalogue order), the MIDI FX before it
        and the song's tempo. Message thread, before the plugin joins a
        track; values may change later with setValue. */
    void setup (const juce::String& kind, std::vector<float> values,
                std::vector<MidiFx> midiFx = {}, double bpm = 120.0);
    void setValue (size_t index, float value);
    juce::String getKind() const { return kind; }

    /** Voices sounding and notes held after the last block (tests, meters). */
    uint32_t getSounding() const { return instr ? (*instr)->sounding() : 0; }
    uint32_t getHeld() const     { return instr ? (*instr)->held() : 0; }
    /** Not the audio thread: play (velocity > 0) or release a note at the
        start of the next block. False if there's no instrument or its
        queue is full. */
    bool playLive (int pitch, int velocity);

    juce::String getName() const override           { return displayName; }
    juce::String getPluginType() override            { return xmlTypeName; }
    juce::String getSelectableDescription() override { return getName(); }
    bool canBeAddedToClip() override                 { return false; }
    bool needsConstantBufferSize() override          { return false; }
    bool takesMidiInput() override                   { return true; }
    bool takesAudioInput() override                  { return false; }
    bool isSynth() override                          { return true; }
    bool producesAudioWhenNoAudioInput() override    { return true; }
    int getNumOutputChannelsGivenInputs (int) override { return 2; }

    void initialise (const tracktion::PluginInitialisationInfo&) override;
    void deinitialise() override {}
    void reset() override;
    void midiPanic() override;
    void applyToBuffer (const tracktion::PluginRenderContext&) override;

private:
    juce::String kind, displayName { getPluginName() };
    std::vector<float> values;
    std::vector<MidiFx> midiFx;
    double bpm = 120.0;
    std::optional<rust::Box<Instr>> instr;
    /** Keeps `instr` alive while another thread hands it a live note; the
        audio thread never takes it. */
    std::mutex lifetime;
    double rate = 0;
    /** This block's note events; audio thread only. */
    std::array<BridgeNoteEvent, 1024> events {};
};

} // namespace bl
