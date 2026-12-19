// Backline — catches allocations on the audio thread in debug builds.
// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <cstdint>

namespace bl::rt
{

/** While one of these is alive on a thread, any heap allocation on that thread
    is counted as a violation (and asserts in debug builds when
    `setAssertOnViolation (true)`). Put one at the top of every audio callback.

    In release builds (BL_RT_GUARD=0) it compiles to nothing. */
struct ScopedNoAlloc
{
    ScopedNoAlloc() noexcept;
    ~ScopedNoAlloc() noexcept;
    ScopedNoAlloc (const ScopedNoAlloc&) = delete;
    ScopedNoAlloc& operator= (const ScopedNoAlloc&) = delete;
};

/** Total allocations seen inside a ScopedNoAlloc, on any thread, since launch. */
uint64_t getViolationCount() noexcept;

/** Whether a violation also triggers a debugger break. Off in tests that
    check the counter on purpose. */
void setAssertOnViolation (bool) noexcept;

/** True if the guard is compiled in. */
bool isEnabled() noexcept;

} // namespace bl::rt
