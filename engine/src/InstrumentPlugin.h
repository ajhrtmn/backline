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

    /** What to play and its values (catalogue order), and the MIDI FX before it.
        Message thread, before the plugin joins a
        track; values may change later with setValue. */
    void setup (const juce::String& kind, std::vector<float> values,
                std::vector<MidiFx> midiFx = {});
    /** MIDI FX alone, in front of an instrument Backline doesn't run (an
        installed plugin): the block's notes go through them and on to it;
        other MIDI (controllers, pitch bend) passes untouched; the audio
        isn't touched. */
    void setupMidiOnly (std::vector<MidiFx> midiFx);
    bool isMidiOnly() const noexcept { return midiOnly; }
    void setValue (size_t index, float value);
    /** Setting `index` of MIDI FX `slot`, while it plays. */
    void setFxValue (size_t slot, size_t index, float value);
    /** Everything set on it, in words (EditBinder::describeAll). */
    juce::String describe() const;
    /** What moves its settings by itself (plan §2d). Message thread, before
        the plugin joins a track. */
    void setModulators (std::vector<BridgeModulator>);
    /** The song's time, which it follows from then on wherever it changes.
        Message thread, before the plugin joins a track. */
    void setClock (const SongClock& c) { clock.emplace (c.share()); }
    /** The automation lanes it and its MIDI FX follow; new ones go in here
        while it plays. */
    SettingLanes& getLanes() noexcept { return *lanes; }
    /** Where setting `index` stands on its travel (0..1), or -1 if nothing
        moves it. Message thread, as the note counts are. */
    float getModulated (size_t index) const { return instr ? (*instr)->modulated ((uint32_t) index) : -1.0f; }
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
    bool takesAudioInput() override                  { return midiOnly; }
    bool isSynth() override                          { return ! midiOnly; }
    bool producesAudioWhenNoAudioInput() override    { return ! midiOnly; }
    int getNumOutputChannelsGivenInputs (int n) override { return midiOnly ? n : 2; }

    void initialise (const tracktion::PluginInitialisationInfo&) override;
    void deinitialise() override {}
    void reset() override;
    void midiPanic() override;
    void applyToBuffer (const tracktion::PluginRenderContext&) override;

private:
    juce::String kind, displayName { getPluginName() };
    std::vector<float> values;
    std::vector<MidiFx> midiFx;
    std::vector<BridgeModulator> modulators;
    std::optional<rust::Box<SongClock>> clock;
    rust::Box<SettingLanes> lanes { setting_lanes_new() };
    std::optional<rust::Box<Instr>> instr;
    /** Keeps `instr` alive while another thread hands it a live note; the
        audio thread never takes it. */
    std::mutex lifetime;
    double rate = 0;
    /** This block's note events; audio thread only. */
    std::array<BridgeNoteEvent, 1024> events {};
    /** MIDI-only mode, audio thread only: the MIDI FX's notes, the block's
        MIDI being rebuilt (reserved when set up, so it never grows while
        playing) and the notes the instrument after it is holding. */
    bool midiOnly = false;
    std::array<BridgeNoteEvent, 1024> outEvents {};
    tracktion::MidiMessageArray outMidi;
    std::array<bool, 128> downHeld {};
    /** A note-off didn't fit, or "all notes off" came after this block's
        notes: release everything once the block has played. */
    bool releaseAfterBlock = false;
    size_t gather (const tracktion::PluginRenderContext&);
    void applyMidi (const tracktion::PluginRenderContext&);
};

} // namespace bl
