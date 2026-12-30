// "Big Pad isn't answering": asked by a small copy of Backline, because the
// window that would ask is the one that's stuck.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include <juce_gui_basics/juce_gui_basics.h>
#include <functional>

namespace bl
{
struct NotAnswering
{
    static constexpr const char* flag = "--not-answering";
    static constexpr int waits = 11, switchOff = 10;

    /** In the copy: the question. `done` gets what it exits with. */
    static void show (const juce::String& title, const juce::String& says, std::function<void (int)> done)
    {
        juce::AlertWindow::showAsync (juce::MessageBoxOptions()
                                          .withIconType (juce::MessageBoxIconType::NoIcon)
                                          .withTitle (title)
                                          .withMessage (says + "\n\nSwitching it off starts Backline again without it. "
                                                               "Your song comes back as it was a few seconds ago, and the plugin's settings stay in it.")
                                          .withButton ("Switch it off")
                                          .withButton ("Wait"), // the last is 0, as Escape is
                                      [done = std::move (done)] (int result) { done (result == 1 ? switchOff : waits); });
        juce::Process::makeForegroundProcess();
    }

    /** In the one that's stuck, on the watch's thread. */
    static bool ask (const juce::String& title, const juce::String& says, const std::function<bool()>& goesOn)
    {
        juce::ChildProcess copy;
        const auto exe = juce::File::getSpecialLocation (juce::File::currentExecutableFile).getFullPathName();
        if (! copy.start (juce::StringArray { exe, flag, title, says }, 0))
            return false;
        while (copy.isRunning())
        {
            if (! goesOn())
            {
                copy.kill();
                return false;
            }
            juce::Thread::sleep (100);
        }
        return copy.getExitCode() == (juce::uint32) switchOff;
    }
};
} // namespace bl
