// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "BacklineLookAndFeel.h"

#include <deque>

namespace bl
{

/** View ▸ Show Actions on Screen (plan §2i): a strip in the corner that
    shows each action as it happens ("fader.set "Lead Vox" -3.5", "undo
    Ctrl+Z"), so stream viewers and students can follow along. Lines fade
    after a few seconds; it never takes clicks. Text is passed through the
    stream-safe filter before it's drawn. */
class ActionOverlay : public juce::Component, private juce::Timer
{
public:
    ActionOverlay();

    /** `what` is the command; `keys` the shortcut that ran it, if any. */
    void add (const juce::String& what, const juce::String& keys = {});
    void clear();

    int getNumShown() const { return (int) items.size(); }
    juce::String getLatest() const { return items.empty() ? juce::String() : items.back().what; }

    void paint (juce::Graphics&) override;

    static constexpr int maxLines = 5;
    static constexpr double showSeconds = 6.0, fadeSeconds = 1.5;

private:
    struct Item { juce::String what, keys; double at = 0; };
    std::deque<Item> items;

    static double now() { return juce::Time::getMillisecondCounterHiRes() / 1000.0; }
    void timerCallback() override;
};

} // namespace bl
