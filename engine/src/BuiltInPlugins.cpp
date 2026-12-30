// SPDX-License-Identifier: GPL-3.0-or-later
#include "BuiltInPlugins.h"
#include "ClipGainPlugin.h"
#include "DspPlugin.h"
#include "GainPlugin.h"
#include "GuardPlugin.h"
#include "InstrumentPlugin.h"
#include "MatchPlugin.h"
#include "MeterPlugin.h"
#include "MonoPlugin.h"
#include "SeamPlugin.h"
#include "PreviewPlugin.h"

namespace bl
{

void registerBuiltInPlugins (tracktion::Engine& engine)
{
    engine.getPluginManager().createBuiltInType<MonoPlugin>();
    engine.getPluginManager().createBuiltInType<GainPlugin>();
    engine.getPluginManager().createBuiltInType<GuardPlugin>();
    engine.getPluginManager().createBuiltInType<SeamPlugin>();
    engine.getPluginManager().createBuiltInType<MeterPlugin>();
    engine.getPluginManager().createBuiltInType<PreviewPlugin>();
    engine.getPluginManager().createBuiltInType<DspPlugin>();
    engine.getPluginManager().createBuiltInType<InstrumentPlugin>();
    engine.getPluginManager().createBuiltInType<MatchPlugin>();
    engine.getPluginManager().createBuiltInType<ClipGainPlugin>();
   #if TRACKTION_AIR_WINDOWS
    // Airwindows' effects (MIT): Tracktion wraps them but leaves the
    // registering to the host.
    engine.getPluginManager().initialiseAirWindows();
   #endif
}

/** "Track Wave Inputin_1234_alias", with or without the setting's name before it. */
static bool isTrackInputName (juce::StringRef item)
{
    const juce::String name (item);
    return name.endsWith ("_alias") && (name.contains ("Track Wave Inputin_") || name.contains ("Track MIDI Inputin_"));
}

EngineSettings::EngineSettings (const juce::String& appName, const juce::File& f) : tracktion::PropertyStorage (appName), folder (f)
{
    auto& file = getPropertiesFile();
    // Smoke tests before Dec 28, 2026 saved their device, which has no
    // hardware, as the player's.
    if (const auto setup = PropertyStorage::getXmlProperty (tracktion::SettingID::audio_device_setup);
        setup != nullptr && setup->getStringAttribute ("deviceType") == "Hosted Device")
        PropertyStorage::removeProperty (tracktion::SettingID::audio_device_setup);
    const auto& all = file.getAllProperties();
    juce::StringArray keys, values;
    for (int i = 0; i < all.size(); ++i)
        if (const auto& key = all.getAllKeys()[i]; ! isTrackInputName (key))
        {
            keys.add (key);
            values.add (all.getAllValues()[i]);
        }
    if (keys.size() == all.size())
        return;
    // Emptied and filled again: taking them out one by one looks through all
    // of them each time. It's written to disk once, a moment later.
    file.clear();
    for (int i = 0; i < keys.size(); ++i)
        file.setValue (keys[i], values[i]);
}

juce::File EngineSettings::getAppPrefsFolder()
{
    if (folder == juce::File())
        return PropertyStorage::getAppPrefsFolder();
    folder.createDirectory();
    return folder;
}

std::unique_ptr<juce::XmlElement> EngineSettings::getXmlProperty (tracktion::SettingID setting)
{
    if (standardDevice && setting == tracktion::SettingID::audio_device_setup)
        return {};
    return PropertyStorage::getXmlProperty (setting);
}

void EngineSettings::setXmlProperty (tracktion::SettingID setting, const juce::XmlElement& xml)
{
    if (! standardDevice || setting != tracktion::SettingID::audio_device_setup)
        PropertyStorage::setXmlProperty (setting, xml);
}

juce::var EngineSettings::getProperty (tracktion::SettingID setting, const juce::var& defaultValue)
{
    return setting == tracktion::SettingID::retrospectiveRecord ? juce::var (0) : PropertyStorage::getProperty (setting, defaultValue);
}

juce::var EngineSettings::getPropertyItem (tracktion::SettingID setting, juce::StringRef item, const juce::var& defaultValue)
{
    return isTrackInputName (item) ? defaultValue : PropertyStorage::getPropertyItem (setting, item, defaultValue);
}

void EngineSettings::setPropertyItem (tracktion::SettingID setting, juce::StringRef item, const juce::var& value)
{
    if (! isTrackInputName (item))
        PropertyStorage::setPropertyItem (setting, item, value);
}

void EngineSettings::removePropertyItem (tracktion::SettingID setting, juce::StringRef item)
{
    if (! isTrackInputName (item))
        PropertyStorage::removePropertyItem (setting, item);
}

} // namespace bl
