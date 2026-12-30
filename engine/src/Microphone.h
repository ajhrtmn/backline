// Backline — whether the system lets it hear the microphone (alpha piece 5).
// Only asks and reads: the setting is the person's own, and Backline opens
// the system's page for it, never changes it.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <functional>

namespace bl
{

enum class MayHear { yes, refused, notAsked };

/** Any thread. Yes where the system has no such setting. */
MayHear mayHear();

/** Has the system ask, once: `then` gets the answer, on some thread. Where
    it never asks, the answer comes at once. */
void askToHear (std::function<void (bool)> then);

/** The system's page where Backline is allowed. False if there's none. */
bool openMicrophoneSettings();

} // namespace bl
