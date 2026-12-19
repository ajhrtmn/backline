// SPDX-License-Identifier: GPL-3.0-or-later
//
// Replaces global operator new/delete in builds with BL_RT_GUARD=1 so that
// allocations inside a ScopedNoAlloc are caught. This is the C++ side of the
// audio-thread rule; the Rust side keeps `rt_*` bridge functions allocation-free.

#include "RealtimeGuard.h"

#include <atomic>
#include <cstdlib>
#include <new>

#if defined (_MSC_VER)
 #include <intrin.h>
 #define BL_DEBUG_BREAK() __debugbreak()
#else
 #include <csignal>
 #define BL_DEBUG_BREAK() std::raise (SIGTRAP)
#endif

#ifndef BL_RT_GUARD
 #define BL_RT_GUARD 0
#endif

namespace bl::rt
{
namespace
{
    thread_local int noAllocDepth = 0;
    std::atomic<uint64_t> violations { 0 };
    std::atomic<bool> assertOnViolation { false };
}

ScopedNoAlloc::ScopedNoAlloc() noexcept   { if (BL_RT_GUARD) ++noAllocDepth; }
ScopedNoAlloc::~ScopedNoAlloc() noexcept  { if (BL_RT_GUARD) --noAllocDepth; }

uint64_t getViolationCount() noexcept             { return violations.load (std::memory_order_relaxed); }
void setAssertOnViolation (bool b) noexcept       { assertOnViolation.store (b); }
bool isEnabled() noexcept                         { return BL_RT_GUARD != 0; }

static void noteAllocation() noexcept
{
    if (noAllocDepth > 0)
    {
        violations.fetch_add (1, std::memory_order_relaxed);
        if (assertOnViolation.load (std::memory_order_relaxed))
            BL_DEBUG_BREAK();
    }
}

} // namespace bl::rt

#if BL_RT_GUARD

static void* blAlloc (std::size_t n)
{
    bl::rt::noteAllocation();
    if (void* p = std::malloc (n == 0 ? 1 : n))
        return p;
    throw std::bad_alloc();
}

static void* blAllocAligned (std::size_t n, std::align_val_t al)
{
    bl::rt::noteAllocation();
    const auto a = static_cast<std::size_t> (al);
   #if defined (_MSC_VER)
    if (void* p = _aligned_malloc (n == 0 ? 1 : n, a)) return p;
   #else
    void* p = nullptr;
    if (posix_memalign (&p, a < sizeof (void*) ? sizeof (void*) : a, n == 0 ? 1 : n) == 0) return p;
   #endif
    throw std::bad_alloc();
}

static void blFreeAligned (void* p) noexcept
{
   #if defined (_MSC_VER)
    _aligned_free (p);
   #else
    std::free (p);
   #endif
}

void* operator new (std::size_t n)                                     { return blAlloc (n); }
void* operator new[] (std::size_t n)                                   { return blAlloc (n); }
void* operator new (std::size_t n, const std::nothrow_t&) noexcept     { try { return blAlloc (n); } catch (...) { return nullptr; } }
void* operator new[] (std::size_t n, const std::nothrow_t&) noexcept   { try { return blAlloc (n); } catch (...) { return nullptr; } }
void  operator delete (void* p) noexcept                               { std::free (p); }
void  operator delete[] (void* p) noexcept                             { std::free (p); }
void  operator delete (void* p, std::size_t) noexcept                  { std::free (p); }
void  operator delete[] (void* p, std::size_t) noexcept                { std::free (p); }
void* operator new (std::size_t n, std::align_val_t a)                 { return blAllocAligned (n, a); }
void* operator new[] (std::size_t n, std::align_val_t a)               { return blAllocAligned (n, a); }
void  operator delete (void* p, std::align_val_t) noexcept             { blFreeAligned (p); }
void  operator delete[] (void* p, std::align_val_t) noexcept           { blFreeAligned (p); }
void  operator delete (void* p, std::size_t, std::align_val_t) noexcept   { blFreeAligned (p); }
void  operator delete[] (void* p, std::size_t, std::align_val_t) noexcept { blFreeAligned (p); }

#endif
