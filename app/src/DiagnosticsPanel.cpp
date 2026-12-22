// SPDX-License-Identifier: GPL-3.0-or-later
#include "DiagnosticsPanel.h"
#include "RealtimeGuard.h"

namespace bl
{

using namespace tokens;

juce::File getLogDirectory(); // Main.cpp

DiagnosticsPanel::DiagnosticsPanel (tracktion::Engine& e) : engine (e)
{
    log.setMultiLine (true);
    log.setReadOnly (true);
    log.setScrollbarsShown (true);
    log.setFont (Theme::value (Theme::size (1)));
    addAndMakeVisible (log);

    resetPeak.onClick = [] { metrics_reset_peak(); };
    revealLogs.onClick = [] { getLogDirectory().revealToUser(); };
    addAndMakeVisible (resetPeak);
    addAndMakeVisible (revealLogs);

    startTimerHz (10);
}

void DiagnosticsPanel::refresh()
{
    auto& dm = engine.getDeviceManager();

    // Device dropouts are counted by the driver; forward new ones to the event log.
    if (auto* dev = dm.deviceManager.getCurrentAudioDevice())
    {
        auto x = dev->getXRunCount();
        for (; lastDeviceXruns < x; ++lastDeviceXruns)
            rt_xrun (0);
        stats.deviceName = dev->getName();
    }
    else
    {
        stats.deviceName = "no audio device";
    }

    rt_audio_load (dm.getCpuUsage());

    auto m = metrics_snapshot();
    stats.xruns = m.xruns;
    stats.droppedEvents = m.dropped_events;
    stats.audioLoad = m.audio_load;
    stats.audioLoadPeak = m.audio_load_peak;
    stats.uiFrameMs = m.ui_frame_ms;
    stats.fullRebuilds = m.full_rebuilds;
    stats.lastRebuild = toJuce (m.last_rebuild);
    stats.rtViolations = rt::getViolationCount();
    stats.sampleRate = dm.getSampleRate();
    stats.blockSize = dm.getBlockSize();
    stats.outputLatencyMs = dm.getOutputLatencySeconds() * 1000.0;

    juce::String text;
    for (auto& line : recent_events (200))
        text << toJuce (redact_text (line)) << "\n";
    if (text != log.getText())
    {
        log.setText (text, false);
        log.moveCaretToEnd();
    }

    repaint();
}

void DiagnosticsPanel::resized()
{
    auto r = getLocalBounds().reduced (Theme::space (2));
    r.removeFromTop (24);
    r.removeFromLeft (360);
    auto buttons = r.removeFromTop (28);
    revealLogs.setBounds (buttons.removeFromRight (110));
    buttons.removeFromRight (Theme::space (1));
    resetPeak.setBounds (buttons.removeFromRight (100));
    r.removeFromTop (Theme::space (1));
    log.setBounds (r);
}

void DiagnosticsPanel::paint (juce::Graphics& g)
{
    g.fillAll (Theme::colour (color::panel));
    g.setColour (Theme::colour (color::line));
    g.fillRect (0, 0, getWidth(), 1);

    auto r = getLocalBounds().reduced (Theme::space (2));
    g.setFont (Theme::ui (Theme::size (2), true));
    g.setColour (Theme::colour (color::text));
    g.drawText ("Diagnostics", r.removeFromTop (24), juce::Justification::centredLeft);

    auto col = r.removeFromLeft (350);
    auto row = [&] (const juce::String& label, const juce::String& value, uint32_t valueColour = color::text)
    {
        auto line = col.removeFromTop (20);
        g.setFont (Theme::ui (Theme::size (1)));
        g.setColour (Theme::colour (color::muted));
        g.drawText (label, line.removeFromLeft (170), juce::Justification::centredLeft);
        g.setFont (Theme::value (Theme::size (2)));
        g.setColour (Theme::colour (valueColour));
        g.drawText (value, line, juce::Justification::centredLeft);
    };

    auto pct = [] (float f) { return juce::String (f * 100.0f, 1) + " %"; };
    row ("Audio thread load", pct (stats.audioLoad), stats.audioLoad > 0.8f ? color::clip : color::signal);
    row ("Peak load", pct (stats.audioLoadPeak), stats.audioLoadPeak > 0.8f ? color::clip : color::text);
    row ("Dropouts (xruns)", juce::String ((juce::int64) stats.xruns), stats.xruns > 0 ? color::clip : color::signal);
    row ("RT violations", juce::String ((juce::int64) stats.rtViolations), stats.rtViolations > 0 ? color::clip : color::signal);
    row ("Dropped log events", juce::String ((juce::int64) stats.droppedEvents));
    row ("UI frame time", juce::String (stats.uiFrameMs, 2) + " ms", stats.uiFrameMs > 16.7f ? color::gr : color::text);
    // Edits that had to build the whole song again (heard as a gap), and why.
    row ("Full rebuilds", juce::String ((juce::int64) stats.fullRebuilds)
                              + (stats.lastRebuild.isEmpty() ? "" : " (" + stats.lastRebuild + ")"));
    row ("Device", stats.deviceName);
    row ("Rate / buffer", juce::String (stats.sampleRate, 0) + " Hz / " + juce::String (stats.blockSize));
    row ("Output latency", juce::String (stats.outputLatencyMs, 2) + " ms");
}

} // namespace bl
