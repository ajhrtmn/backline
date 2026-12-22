// SPDX-License-Identifier: GPL-3.0-or-later
#include "MidiInputs.h"

namespace te = tracktion;

namespace bl
{

MidiInputs::MidiInputs (te::Engine& e) : engine (e)
{
    engine.getDeviceManager().addChangeListener (this);
}

MidiInputs::~MidiInputs()
{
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
