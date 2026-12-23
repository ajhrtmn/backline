// SPDX-License-Identifier: GPL-3.0-or-later
#include "InstrumentPlugin.h"

namespace bl
{

void InstrumentPlugin::setup (const juce::String& k, std::vector<float> v,
                              std::vector<MidiFx> fx)
{
    kind = k;
    displayName = k.substring (0, 1).toUpperCase() + k.substring (1);
    values = std::move (v);
    midiFx = std::move (fx);
}

void InstrumentPlugin::setupMidiOnly (std::vector<MidiFx> fx)
{
    midiOnly = true;
    kind = {};
    displayName = "MIDI FX";
    midiFx = std::move (fx);
}

void InstrumentPlugin::setModulators (std::vector<BridgeModulator> m)
{
    modulators = std::move (m);
}

juce::String describeModulators (const std::vector<BridgeModulator>&); // DspPlugin.cpp

juce::String InstrumentPlugin::describe() const
{
    juce::String out (midiOnly ? juce::String ("midi only") : kind);
    for (auto v : values)
        out << " " << juce::String (v, 4);
    for (const auto& f : midiFx)
    {
        out << " fx " << f.kind;
        for (auto v : f.values)
            out << " " << juce::String (v, 4);
    }
    out << describeModulators (modulators) << toJuce (lanes->describe());
    return out;
}

void InstrumentPlugin::setFxValue (size_t slot, size_t index, float value)
{
    const std::lock_guard<std::mutex> hold (lifetime);
    if (slot >= midiFx.size() || index >= midiFx[slot].values.size() || midiFx[slot].values[index] == value)
        return;
    midiFx[slot].values[index] = value;
    if (instr)
        (*instr)->set_fx_param ((uint32_t) slot, (uint32_t) index, value);
}

void InstrumentPlugin::setValue (size_t index, float value)
{
    const std::lock_guard<std::mutex> hold (lifetime);
    if (index < values.size())
        values[index] = value;
    if (instr)
        (*instr)->set_param ((uint32_t) index, value);
}

void InstrumentPlugin::initialise (const tracktion::PluginInitialisationInfo& info)
{
    // Allocates: here, while the audio for it is set up, never while it plays.
    const std::lock_guard<std::mutex> hold (lifetime);
    if (instr && rate == info.sampleRate)
        return;
    rate = info.sampleRate;
    instr.reset();
    try
    {
        outMidi.reserve (4096);
        auto made = midiOnly ? midi_fx_new (rate) : instrument_new (kind.toStdString(), rate);
        for (const auto& fx : midiFx)
        {
            try
            {
                made->add_midi_fx (fx.kind.toStdString(),
                                   rust::Slice<const float> (fx.values.data(), fx.values.size()));
            }
            catch (const std::exception& e)
            {
                // An unknown MIDI FX (a newer song): its notes pass untouched.
                log_warn (("MIDI FX \"" + fx.kind + "\": " + e.what()).toStdString());
            }
        }
        if (clock)
            made->set_clock (**clock);
        made->set_lanes (*lanes);
        for (const auto& m : modulators)
        {
            try { made->add_modulator (m); }
            catch (const std::exception& e)
            {
                // From a newer song: its settings stay where they're set.
                log_warn (("modulator on \"" + kind + "\": " + e.what()).toStdString());
            }
        }
        instr.emplace (std::move (made));
        for (size_t i = 0; i < values.size(); ++i)
            (*instr)->set_param ((uint32_t) i, values[i]);
    }
    catch (const std::exception& e)
    {
        // An unknown kind (a newer song): the track stays silent.
        log_warn (("instrument \"" + kind + "\": " + e.what()).toStdString());
    }
}

bool InstrumentPlugin::playLive (int pitch, int velocity)
{
    const std::lock_guard<std::mutex> hold (lifetime);
    if (! instr || pitch < 0 || pitch > 127)
        return false;
    return (*instr)->play_live ((uint8_t) pitch, (uint8_t) juce::jlimit (0, 127, velocity));
}

void InstrumentPlugin::reset()
{
    // A transport jump: whatever was sounding stops.
    if (instr)
        (*instr)->silence_soon();
}

void InstrumentPlugin::midiPanic()
{
    if (instr)
        (*instr)->silence_soon();
}

size_t InstrumentPlugin::gather (const tracktion::PluginRenderContext& fc)
{
    size_t n = 0;
    releaseAfterBlock = false;
    if (auto* midi = fc.bufferForMidiMessages)
    {
        if (midi->isAllNotesOff)
            (*instr)->all_notes_off_soon();
        for (auto& m : *midi)
        {
            // Timestamps are seconds from the block's start (as Tracktion's
            // own plugin host reads them).
            const auto at = (int64_t) std::llround (m.getTimeStamp() * rate);
            const auto frame = (uint32_t) juce::jlimit<int64_t> (0, fc.bufferNumSamples - 1, at);
            if (m.isNoteOn() || m.isNoteOff())
            {
                if (n < events.size())
                    events[n++] = BridgeNoteEvent { frame, (uint8_t) m.getNoteNumber(),
                                                    (uint8_t) (m.isNoteOn() ? m.getVelocity() : 0) };
                else if (m.isNoteOff())
                    releaseAfterBlock = true; // a lost off must not leave a note held
            }
            // Before any of the block's notes, a stop applies first; after
            // them, once the block has played (they'd otherwise stay held).
            else if (m.isAllSoundOff() || m.isResetAllControllers())
            {
                if (n == 0) (*instr)->silence_soon(); else releaseAfterBlock = true;
            }
            else if (m.isAllNotesOff())
            {
                if (n == 0) (*instr)->all_notes_off_soon(); else releaseAfterBlock = true;
            }
        }
    }
    return n;
}

void InstrumentPlugin::applyToBuffer (const tracktion::PluginRenderContext& fc)
{
    // Audio thread: no allocation, locks or logging; the Rust side never
    // panics. Output replaces whatever is in the buffer.
    if (fc.bufferNumSamples <= 0)
        return;
    if (midiOnly)
    {
        applyMidi (fc);
        return;
    }
    if (fc.destBuffer == nullptr)
        return;
    auto& b = *fc.destBuffer;
    if (! instr)
    {
        b.clear (fc.bufferStartSample, fc.bufferNumSamples);
        return;
    }

    // Modulators and MIDI FX keep the song's time where it is; stopped,
    // modulators run on freely.
    (*instr)->rt_place ((int64_t) std::llround (fc.editTime.getStart().inSeconds() * rate), fc.isPlaying || fc.isRendering);
    const auto n = gather (fc);
    float* left = b.getNumChannels() > 0 ? b.getWritePointer (0, fc.bufferStartSample) : nullptr;
    float* right = b.getNumChannels() > 1 ? b.getWritePointer (1, fc.bufferStartSample) : nullptr;
    (*instr)->rt_render (rust::Slice<const BridgeNoteEvent> (events.data(), n), left, right,
                         (uint32_t) fc.bufferNumSamples);
    if (releaseAfterBlock)
        (*instr)->all_notes_off_soon();
}

void InstrumentPlugin::applyMidi (const tracktion::PluginRenderContext& fc)
{
    // The engine's MIDI array is rebuilt in `outMidi` (reserved) and copied
    // back message by message: it only grows if it never held this many
    // before, as it does for clips.
    auto* midi = fc.bufferForMidiMessages;
    if (! instr || midi == nullptr)
        return;
    (*instr)->rt_place ((int64_t) std::llround (fc.editTime.getStart().inSeconds() * rate), fc.isPlaying || fc.isRendering);
    const auto n = gather (fc);
    const auto r = (*instr)->rt_midi (rust::Slice<const BridgeNoteEvent> (events.data(), n),
                                      rust::Slice<BridgeNoteEvent> (outEvents.data(), outEvents.size()),
                                      (uint32_t) fc.bufferNumSamples);
    const bool allOff = midi->isAllNotesOff;
    outMidi.clear();
    auto releaseAll = [this] (double t)
    {
        for (int k = 0; k < 128; ++k)
            if (downHeld[(size_t) k])
            {
                outMidi.addMidiMessage (juce::MidiMessage::noteOff (1, k), t, {});
                downHeld[(size_t) k] = false;
            }
        outMidi.addMidiMessage (juce::MidiMessage::allNotesOff (1), t, {});
    };
    if (r.release_first)
        releaseAll (0.0);
    const auto count = std::min<size_t> (r.count, outEvents.size());
    size_t next = 0;
    auto notesUpTo = [&] (double t)
    {
        for (; next < count && outEvents[next].frame / rate <= t; ++next)
        {
            const auto& e = outEvents[next];
            const auto pitch = (int) juce::jmin<uint8_t> (e.pitch, 127);
            if (e.velocity > 0)
                outMidi.addMidiMessage (juce::MidiMessage::noteOn (1, pitch, (juce::uint8) juce::jmin<uint8_t> (e.velocity, 127)),
                                        e.frame / rate, {});
            else
                outMidi.addMidiMessage (juce::MidiMessage::noteOff (1, pitch), e.frame / rate, {});
            downHeld[(size_t) pitch] = e.velocity > 0;
        }
    };
    for (auto& m : *midi)
    {
        if (m.isNoteOnOrOff())
            continue;
        notesUpTo (m.getTimeStamp());
        const auto t = m.getTimeStamp();
        outMidi.add (std::move (m), t);
    }
    notesUpTo (1.0e30);
    if (r.release_after || releaseAfterBlock)
        releaseAll ((fc.bufferNumSamples - 1) / rate);
    if (releaseAfterBlock)
        (*instr)->all_notes_off_soon(); // the MIDI FX forget what they hold too
    midi->clear();
    for (auto& m : outMidi)
        midi->add (std::move (m));
    midi->isAllNotesOff = allOff;
    outMidi.clear();
}

} // namespace bl
