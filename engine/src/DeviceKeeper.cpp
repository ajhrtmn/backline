// SPDX-License-Identifier: GPL-3.0-or-later
#include "DeviceKeeper.h"

namespace bl
{

static constexpr double lookEveryMs = 250.0, scanEveryMs = 2000.0;

BridgeDevice DeviceKeeper::described (const juce::String& driver, const juce::AudioDeviceManager::AudioDeviceSetup& s)
{
    BridgeDevice d;
    d.driver = driver.toStdString();
    d.input = s.inputDeviceName.toStdString();
    d.output = s.outputDeviceName.toStdString();
    d.rate = (uint32_t) juce::jlimit (0.0, 1.0e6, s.sampleRate);
    return d;
}

DeviceKeeper::DeviceKeeper (juce::AudioDeviceManager& d, bool a) : devices (d), announced (a)
{
    // What was chosen the last time, though it may not be there now: then
    // something else is open.
    if (const auto xml = devices.createStateXml())
    {
        driver = xml->getStringAttribute ("deviceType");
        const auto both = xml->getStringAttribute ("audioDeviceName");
        setup.inputDeviceName = both.isNotEmpty() ? both : xml->getStringAttribute ("audioInputDeviceName");
        setup.outputDeviceName = both.isNotEmpty() ? both : xml->getStringAttribute ("audioOutputDeviceName");
        setup.bufferSize = juce::jlimit (0, 8192, xml->getIntAttribute ("audioDeviceBufferSize"));
        const auto hz = xml->getDoubleAttribute ("audioDeviceRate");
        setup.sampleRate = hz >= 8000.0 && hz <= 768000.0 ? hz : 0.0;
        const auto channels = [&] (const char* name, juce::BigInteger& in, bool& usual)
        {
            in.parseString (xml->getStringAttribute (name, "11"), 2);
            usual = ! xml->hasAttribute (name);
        };
        channels ("audioDeviceInChans", setup.inputChannels, setup.useDefaultInputChannels);
        channels ("audioDeviceOutChans", setup.outputChannels, setup.useDefaultOutputChannels);
        rule->choose (described (driver, setup));
    }
    else
        chosen();
}

void DeviceKeeper::chosen()
{
    driver = devices.getCurrentAudioDeviceType();
    setup = {};
    if (devices.getCurrentAudioDevice() != nullptr)
        setup = devices.getAudioDeviceSetup();
    rule->choose (described (driver, setup));
}

juce::AudioIODeviceType* DeviceKeeper::type() const
{
    for (auto* t : devices.getAvailableDeviceTypes())
        if (t->getTypeName() == driver)
            return t;
    return nullptr;
}

BridgeDevice DeviceKeeper::open() const
{
    auto* d = devices.getCurrentAudioDevice();
    if (d == nullptr || ! d->isOpen())
        return {};
    auto s = devices.getAudioDeviceSetup();
    s.sampleRate = d->getCurrentSampleRate();
    return described (devices.getCurrentAudioDeviceType(), s);
}

void DeviceKeeper::doubt()
{
    auto* t = type();
    auto* d = devices.getCurrentAudioDevice();
    if (announced || t == nullptr || d == nullptr)
        return;
    t->scanForDevices();
    scannedAt = juce::Time::getMillisecondCounterHiRes();
    if (! t->getDeviceNames (true).contains (d->getName()) && ! t->getDeviceNames (false).contains (d->getName()))
    {
        devices.closeAudioDevice();
        closed = true;
    }
}

juce::String DeviceKeeper::look (bool busy, double nowMs, bool changed)
{
    if (! std::exchange (closed, false) && ! changed && ! (rule->waits() && nowMs - lookedAt >= lookEveryMs))
        return {};
    lookedAt = nowMs;
    // Nothing is chosen until there has been something.
    if (driver.isEmpty() || (setup.inputDeviceName.isEmpty() && setup.outputDeviceName.isEmpty()))
    {
        chosen();
        return {};
    }
    BridgeSeen seen;
    seen.open = open();
    seen.busy = busy;
    if (auto* t = type())
    {
        if (! announced && ! busy && rule->waits() && nowMs - scannedAt >= scanEveryMs)
        {
            scannedAt = nowMs;
            t->scanForDevices();
        }
        for (const auto& n : t->getDeviceNames (true))
            seen.inputs.push_back (rust::String (n.toStdString()));
        for (const auto& n : t->getDeviceNames (false))
            seen.outputs.push_back (rust::String (n.toStdString()));
    }
    const auto act = rule->look ((int64_t) nowMs, seen);
    if (act.opens)
    {
        // Not as if it had been chosen now: that stays as it was.
        if (devices.getCurrentAudioDeviceType() != driver)
            devices.setCurrentAudioDeviceType (driver, false);
        if (const auto why = devices.setAudioDeviceSetup (setup, false); why.isNotEmpty())
            log_info (toRust ("the audio device didn't open again: " + why));
    }
    return toJuce (act.says);
}

} // namespace bl
