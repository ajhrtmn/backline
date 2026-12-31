// SPDX-License-Identifier: GPL-3.0-or-later
#include "MidiInputs.h"

namespace te = tracktion;

namespace bl
{

/** On one device, for as long as either of them is there. */
struct MidiInputs::Listening : te::PhysicalMidiInputDevice::Listener
{
    Listening (MidiInputs& o, std::shared_ptr<te::PhysicalMidiInputDevice> d) : owner (o), device (std::move (d)) { device->addListener (this); }
    ~Listening() override { device->removeListener (this); }
    void handleIncomingMidiMessage (const juce::MidiMessage& m) override { owner.hear (m); }

    MidiInputs& owner;
    const std::shared_ptr<te::PhysicalMidiInputDevice> device;
};

MidiInputs::MidiInputs (te::Engine& e) : engine (e)
{
    engine.getDeviceManager().addChangeListener (this);
    listen();
}

void MidiInputs::listen()
{
    std::vector<std::shared_ptr<te::PhysicalMidiInputDevice>> there;
    for (auto& d : physical())
        there.push_back (std::dynamic_pointer_cast<te::PhysicalMidiInputDevice> (d));
    std::erase_if (listening, [&] (const auto& l) { return std::find (there.begin(), there.end(), l->device) == there.end(); });
    for (auto& d : there)
        if (std::none_of (listening.begin(), listening.end(), [&] (const auto& l) { return l->device == d; }))
            listening.push_back (std::make_unique<Listening> (*this, d));
}

void MidiInputs::hear (const juce::MidiMessage& m)
{
    if (! m.isNoteOnOrOff())
        return;
    // Stamped as it came in; one that isn't, or by another clock, is now.
    const auto now = juce::Time::getMillisecondCounterHiRes();
    const auto stamp = m.getTimeStamp() * 1000.0;
    const auto at = stamp > now - 1000.0 && stamp <= now ? stamp : now;
    const juce::ScopedLock sl (lock);
    if (keys.size() < 4096)
        keys.push_back ({ (uint8_t) m.getNoteNumber(), (uint8_t) (m.isNoteOn() ? m.getVelocity() : 0), at });
}

std::vector<MidiInputs::Key> MidiInputs::takeKeys()
{
    const juce::ScopedLock sl (lock);
    return std::exchange (keys, {});
}

MidiInputs::~MidiInputs()
{
    listening.clear();
    engine.getDeviceManager().removeChangeListener (this);
}

std::vector<std::shared_ptr<te::MidiInputDevice>> MidiInputs::physical() const
{
    std::vector<std::shared_ptr<te::MidiInputDevice>> out;
    for (auto& d : engine.getDeviceManager().getMidiInDevices())
        if (d != nullptr && dynamic_cast<te::PhysicalMidiInputDevice*> (d.get()) != nullptr)
            out.push_back (d);
    return out;
}

std::vector<std::pair<juce::String, bool>> MidiInputs::list() const
{
    std::vector<std::pair<juce::String, bool>> out;
    for (auto& d : physical())
        out.emplace_back (d->getName(), d->isEnabled());
    return out;
}

void MidiInputs::apply (int device, bool on)
{
    auto all = physical();
    for (size_t i = 0; i < all.size(); ++i)
        if (device == 0 || (size_t) device == i + 1)
            all[i]->setEnabled (on);
    changed = true;
}

void MidiInputs::route (te::Edit& edit, te::Track* track)
{
    edit.getTransport().ensureContextAllocated();
    for (auto* in : edit.getAllInputDevices())
    {
        auto& dev = in->getInputDevice();
        if (! dev.isMidi() || dynamic_cast<te::PhysicalMidiInputDevice*> (&dev) == nullptr)
            continue;
        // Every change makes a new playback graph: only when it's another
        // track, for this is asked after every edit.
        const bool wanted = track != nullptr && dev.isEnabled();
        const auto targets = in->getTargets();
        if (wanted ? targets.size() == 1 && targets[0] == track->itemID && dev.getMonitorMode() == te::InputDevice::MonitorMode::on
                   : targets.isEmpty())
            continue;
        for (auto target : targets)
            (void) in->removeTarget (target, nullptr);
        if (! wanted)
            continue;
        // Heard while not recording: the selected track plays what you play.
        dev.setMonitorMode (te::InputDevice::MonitorMode::on);
        if (auto r = in->setTarget (track->itemID, false, nullptr); ! r)
            log_warn (("MIDI input \"" + dev.getName() + "\": " + r.error()).toStdString());
    }
}

} // namespace bl
