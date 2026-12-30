// SPDX-License-Identifier: GPL-3.0-or-later
// BuiltInPlugins: Backline's own engine plugins, registered once per Engine.
#pragma once

#include "BacklineEngine.h"
#include "Inputs.h"

namespace bl
{

/** Call once right after making a tracktion::Engine. Without it the binder
    can't place Backline's own plugins (mono) and leaves them out. */
void registerBuiltInPlugins (tracktion::Engine&);

/** What every Backline engine is made with. Tracktion's own limits are lower
    than the song's (4 plugins on the master, 400 tracks), and it drops what
    goes over without a word; the song model already sets the real ones. */
struct EngineBehaviour : tracktion::EngineBehaviour
{
    /** Low latency mode: what's bypassed leaves the playback graph, and its
        delay with it. Otherwise it stays, delay and all, so switching a
        plugin off and on never moves the sound. Message thread. */
    bool bypassedLeaveGraph = false;
    bool shouldBypassedPluginsBeRemovedFromPlaybackGraph() override { return bypassedLeaveGraph; }

    /** For a graph that isn't the device's: so many threads, not every core.
        0 is as usual. Message thread. */
    int fewerCores = 0;
    int getNumberOfCPUsToUseForAudio() override { return fewerCores > 0 ? fewerCores : tracktion::EngineBehaviour::getNumberOfCPUsToUseForAudio(); }

    /** Automation it plays goes along the points it's given, not along a
        copy with a hundred steps a second. */
    bool interpolateAutomation() override { return false; }

    bool isDescriptionOfWaveDevicesSupported() override { return true; }
    void describeWaveDevices (std::vector<tracktion::WaveDeviceDescription>& all, juce::AudioIODevice& device, bool inputs) override
    {
        inputs ? describeInputs (all, device) : describeOutputs (all, device);
    }

    tracktion::EditLimits getEditLimits() override
    {
        tracktion::EditLimits l;
        l.maxNumTracks = 100000;
        l.maxClipsInTrack = 1000000;
        l.maxPluginsOnClip = 64;
        l.maxPluginsOnTrack = 256;
        l.maxNumMasterPlugins = 256;
        return l;
    }
};

/** The settings file every Backline engine is made with. Tracktion saves a
    name for the two inputs it gives each track it makes, and never removes
    them: thousands of lines, all read and written again with every setting.
    A track's name is in the song, so these aren't kept, and what earlier
    versions left goes when the engine starts.

    Tracktion also keeps the last half minute of every input in memory, to be
    recorded afterwards. Our recorder listens for itself (ADR-0013), so that
    is off: with 32 inputs it was half a gigabyte. */
struct EngineSettings : tracktion::PropertyStorage
{
    /** Kept in `folder`, or in the app's own if there's none: a test that
        runs as the app has to leave the player's settings alone. */
    explicit EngineSettings (const juce::String& appName, const juce::File& folder = {});

    /** A safe start: the computer's own sound device, and which one was used
        before is left as it is. */
    bool standardDevice = false;
    std::unique_ptr<juce::XmlElement> getXmlProperty (tracktion::SettingID) override;
    void setXmlProperty (tracktion::SettingID, const juce::XmlElement&) override;

    juce::File getAppPrefsFolder() override;
    juce::var getProperty (tracktion::SettingID, const juce::var& defaultValue) override;
    juce::var getPropertyItem (tracktion::SettingID, juce::StringRef item, const juce::var& defaultValue) override;
    void setPropertyItem (tracktion::SettingID, juce::StringRef item, const juce::var& value) override;
    void removePropertyItem (tracktion::SettingID, juce::StringRef item) override;

private:
    const juce::File folder;
};

} // namespace bl
