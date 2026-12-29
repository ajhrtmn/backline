// SPDX-License-Identifier: GPL-3.0-or-later
#include "GainPlugin.h"

namespace te = tracktion;

namespace bl
{

void GainPlugin::initialise (const te::PluginInitialisationInfo& info)
{
    // Allocates: here, while the audio for it is set up, never while it plays.
    if (role != Role::rideOff)
    {
        if (! fader || rate != info.sampleRate)
            fader.emplace (fader_new (*gains, info.sampleRate));
        else
            (*fader)->reset_soon();
        rate = info.sampleRate;
    }
    if (dry != nullptr && role == Role::rideOn)
        dry->sound.setSize (2, juce::jmax (64, info.blockSizeSamples), false, true);
}

void GainPlugin::applyToBuffer (const te::PluginRenderContext& fc)
{
    // Audio thread: no allocation, no locks.
    if (fc.destBuffer == nullptr || fc.bufferNumSamples <= 0)
        return;
    auto& b = *fc.destBuffer;
    const int frames = fc.bufferNumSamples, channels = juce::jmin (2, b.getNumChannels());
    if (channels <= 0)
        return;
    if (role == Role::rideOff)
    {
        if (dry != nullptr && std::exchange (dry->frames, 0) == frames)
            for (int c = 0; c < channels; ++c)
                b.copyFrom (c, fc.bufferStartSample, dry->sound, c, 0, frames);
        return;
    }
    if (! fader)
        return;
    if (role == Role::rideOn)
    {
        // Never longer than it was set up for; then it goes out as it is.
        if (dry == nullptr || dry->sound.getNumSamples() < frames)
            return;
        for (int c = 0; c < channels; ++c)
            dry->sound.copyFrom (c, 0, b, c, fc.bufferStartSample, frames);
        dry->frames = frames;
    }
    if (guard)
        checkStrip (**guard, fc, rate);
    (*fader)->rt_fade (b.getWritePointer (0, fc.bufferStartSample),
                       channels > 1 ? b.getWritePointer (1, fc.bufferStartSample) : nullptr,
                       (uint32_t) frames,
                       (int64_t) std::llround (fc.editTime.getStart().inSeconds() * rate),
                       fc.isPlaying || fc.isRendering);
    // Tracks are stereo; nothing goes round the fader on a third channel.
    if (role == Role::fader)
        for (int c = 2; c < b.getNumChannels(); ++c)
            b.clear (c, fc.bufferStartSample, frames);
}

te::AutomatableParameter* parameterFor (te::Plugin& p, int index, const juce::String& name)
{
    if (index >= 0)
    {
        auto* aw = dynamic_cast<te::AirWindowsPlugin*> (&p);
        return aw != nullptr && index < aw->parameters.size() ? aw->parameters[index].get() : nullptr;
    }
    return p.getAutomatableParameterByID (name).get();
}

void leaveLine (te::AutomatableParameter& a)
{
    auto state = a.getCurve().state;
    const auto at = a.getCurrentValue();
    if (state.getParent().isValid())
        state.getParent().removeChild (state, nullptr);
    state.removeAllChildren (nullptr);
    a.updateStream();
    a.setParameter (at, juce::dontSendNotification);
}

void followLines (te::Plugin& p, const rust::Vec<BridgeLine>& lines)
{
    std::map<te::AutomatableParameter*, const BridgeLine*> want;
    for (const auto& l : lines)
        if (auto* a = parameterFor (p, l.index, toJuce (l.param)))
            want.emplace (a, &l);
    for (auto* a : p.getAutomatableParameters())
    {
        const auto it = want.find (a);
        auto& curve = a->getCurve();
        if (it == want.end() && curve.getNumPoints() == 0)
            continue;
        // Filled while it's out of the plugin's state: told of each point,
        // Tracktion would start its timer thousands of times.
        auto state = curve.state;
        if (state.getParent().isValid())
            state.getParent().removeChild (state, nullptr);
        state.removeAllChildren (nullptr);
        if (it != want.end())
        {
            const auto& l = *it->second;
            for (size_t k = 0; k < l.times.size() && k < l.values.size(); ++k)
                state.appendChild (te::AutomationCurve::AutomationPoint (te::TimePosition::fromSeconds (l.times[k]), l.values[k], 0.0f).toValueTree(), nullptr);
            curve.parentState.appendChild (state, nullptr);
        }
        // Now, not when its timer comes round: a render may be next.
        a->updateStream();
    }
}

void addMissingAutomation (te::Plugin& p)
{
    const auto add = [&p] (const char* id, float from, float to, auto& value)
    {
        p.addParam (id, id, { from, to })->attachToCurrentValue (value);
    };
    // In the order TracktionFixes.cmake reads them, after Tracktion's own.
    if (auto* c = dynamic_cast<te::ChorusPlugin*> (&p))
    {
        add ("depthMs", 0.1f, 20.0f, c->depthMs);
        add ("speedHz", 0.05f, 10.0f, c->speedHz);
        add ("width", 0.0f, 1.0f, c->width);
        add ("mixProportion", 0.0f, 1.0f, c->mixProportion);
    }
    else if (auto* ph = dynamic_cast<te::PhaserPlugin*> (&p))
    {
        add ("depth", 1.0f, 12.0f, ph->depth);
        add ("rate", 0.05f, 5.0f, ph->rate);
        add ("feedback", 0.0f, 0.95f, ph->feedbackGain);
    }
    else if (auto* d = dynamic_cast<te::DelayPlugin*> (&p))
        add ("length", 1.0f, 2000.0f, d->lengthMs);
    else if (auto* e = dynamic_cast<te::EqualiserPlugin*> (&p))
        add ("phaseInvert", 0.0f, 1.0f, e->phaseInvert);
}

} // namespace bl
