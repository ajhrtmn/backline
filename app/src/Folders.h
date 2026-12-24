// Where Backline keeps its own files.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <juce_core/juce_core.h>

namespace bl
{

inline juce::File getAppDataDirectory()
{
    return juce::File::getSpecialLocation (juce::File::userApplicationDataDirectory).getChildFile ("Backline");
}

inline juce::File getLogDirectory()  { return getAppDataDirectory().getChildFile ("Logs"); }

inline juce::File defaultProjectsFolder()
{
    return juce::File::getSpecialLocation (juce::File::userDocumentsDirectory).getChildFile ("Backline");
}

} // namespace bl
