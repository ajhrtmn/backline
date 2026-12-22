// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineLookAndFeel.h"

namespace bl
{

/** View ▸ Diagnostics (Ctrl/Cmd+Alt+D): audio-thread load, dropouts, device and
    latency, UI frame time, real-time violations and the live event log. */
class DiagnosticsPanel : public juce::Component, private juce::Timer
{
public:
    explicit DiagnosticsPanel (tracktion::Engine&);

    void paint (juce::Graphics&) override;
    void resized() override;

    /** Pull fresh numbers now (the panel also refreshes 10 times a second). */
    void refresh();

    struct Stats
    {
        uint64_t xruns = 0, droppedEvents = 0, rtViolations = 0, fullRebuilds = 0;
        float audioLoad = 0, audioLoadPeak = 0, uiFrameMs = 0;
        double sampleRate = 0, outputLatencyMs = 0;
        int blockSize = 0;
        juce::String deviceName, lastRebuild;
    };

    const Stats& getStats() const noexcept { return stats; }

private:
    tracktion::Engine& engine;
    Stats stats;
    int lastDeviceXruns = 0;
    juce::TextEditor log;
    juce::TextButton resetPeak { "Reset peak" }, revealLogs { "Reveal logs" };

    void timerCallback() override { refresh(); }
};

} // namespace bl
