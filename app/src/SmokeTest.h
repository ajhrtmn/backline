// Backline — `--smoke-test`: the whole app, driven through its own window the
// way a hand would (keys, typed commands, dropped files), with an audio
// device that has no hardware. CI runs it on every system.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineEngine.h"

#include <atomic>
#include <functional>
#include <memory>
#include <vector>

namespace bl
{

class BacklineApplication;

/** To BL_SCREENSHOT_DIR, when that's set. */
void saveImage (const juce::String& name, const juce::Image&);

struct SmokeTest : private juce::Timer
{
    explicit SmokeTest (BacklineApplication&);
    ~SmokeTest() override;

private:
    struct Device;
    /** `--smoke-test` with BL_TOUR=<file>: not a test, but the steps in
        that file, for pictures of the app (Tour.cpp). */
    void addTour (const juce::File&);
    enum class Press { none, click, down, held, up };
    void mouse (juce::Point<float> at, Press);
    juce::CriticalSection playing;
    std::shared_ptr<const juce::AudioBuffer<float>> played; // what the inputs hear
    std::shared_ptr<const juce::AudioBuffer<float>> whatIsPlayed() const
    {
        const juce::ScopedLock lock (playing);
        return played;
    }
    std::atomic<int64_t> playedTo { 0 };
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
    juce::File songFolder, dropped, lost;
    size_t clipsBefore = 0;
    juce::uint32 opened = 0;
    /** The loudest sample played since it was last set to 0. */
    std::atomic<float> loudest { 0.0f };
    /** When a sound was first played since this was last set to 0 (ms). */
    std::atomic<double> soundedAt { -1.0 };
    double pressedAt = 0;
    std::vector<int> typed; // how hard each typed note was hit, 0 for its end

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
    void addCanvasSteps();
    /** An installed plugin's window, and switching it off and on. */
    void addPluginSteps();
    void runCanvasStep();
    /** Do `act`, then wait until it has been drawn and `done` is true. */
    void step (const juce::String& what, std::function<void()> act, std::function<bool()> done, bool keepDrawing = true);
    /** Type a command line into the command bar. */
    void type (const juce::String& line, bool escape = true);
    void picture (const juce::String& name);
    void finish();
};

} // namespace bl
