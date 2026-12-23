// Backline — `--smoke-test`: the whole app, driven through its own window the
// way a hand would (keys, typed commands, dropped files), with an audio
// device that has no hardware. CI runs it on every system.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineEngine.h"

#include <functional>
#include <memory>
#include <vector>

namespace bl
{

class BacklineApplication;

struct SmokeTest : private juce::Timer
{
    explicit SmokeTest (BacklineApplication&);
    ~SmokeTest() override;

private:
    struct Device;
    struct Step
    {
        juce::String what;
        std::function<void()> act;
        std::function<bool()> done;
        bool keepDrawing;
    };

    BacklineApplication& app;
    std::unique_ptr<Device> device;
    juce::StringArray failures;
    juce::File songFolder, dropped;

    std::vector<Step> steps;
    size_t at = 0;
    bool acting = false, noGl = false;
    double since = 0, idleSince = 0;
    juce::uint64 frameMark = 0, idleFrames = 0;
    /** The cycle: how often it has gone round, and where it was last. */
    int rounds = 0;
    int64_t lastPlace = 0;

    void timerCallback() override;
    void expect (bool ok, const juce::String& what);
    void checkShell();
    void checkClassic();
    void addCanvasSteps();
    void runCanvasStep();
    /** Do `act`, then wait until it has been drawn and `done` is true. */
    void step (const juce::String& what, std::function<void()> act, std::function<bool()> done, bool keepDrawing = true);
    /** Type a command line into the command bar. */
    void type (const juce::String& line, bool escape = true);
    void picture (const juce::String& name);
    void finish();
};

} // namespace bl
