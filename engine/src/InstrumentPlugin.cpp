// SPDX-License-Identifier: GPL-3.0-or-later
#include "InstrumentPlugin.h"

namespace bl
{

void InstrumentPlugin::setup (const juce::String& k, std::vector<float> v,
                              std::vector<MidiFx> fx, double tempo)
{
    kind = k;
    displayName = k.substring (0, 1).toUpperCase() + k.substring (1);
    values = std::move (v);
    midiFx = std::move (fx);
    bpm = tempo;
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
        auto made = instrument_new (kind.toStdString(), rate);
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
        made->set_tempo (bpm);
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

void InstrumentPlugin::applyToBuffer (const tracktion::PluginRenderContext& fc)
{
    // Audio thread: no allocation, locks or logging; the Rust side never
    // panics. Output replaces whatever is in the buffer.
    if (fc.destBuffer == nullptr || fc.bufferNumSamples <= 0)
        return;
    auto& b = *fc.destBuffer;
    if (! instr)
    {
        b.clear (fc.bufferStartSample, fc.bufferNumSamples);
        return;
    }

    size_t n = 0;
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
            }
            else if (m.isAllSoundOff() || m.isResetAllControllers())
                (*instr)->silence_soon();
            else if (m.isAllNotesOff())
                (*instr)->all_notes_off_soon();
        }
    }

    float* left = b.getNumChannels() > 0 ? b.getWritePointer (0, fc.bufferStartSample) : nullptr;
    float* right = b.getNumChannels() > 1 ? b.getWritePointer (1, fc.bufferStartSample) : nullptr;
    (*instr)->rt_render (rust::Slice<const BridgeNoteEvent> (events.data(), n), left, right,
                         (uint32_t) fc.bufferNumSamples);
}

} // namespace bl
