// SPDX-License-Identifier: GPL-3.0-or-later
#include "Usage.h"
#include "Microphone.h"

#if JUCE_MAC
 #include <mach/mach.h>
 #include <sys/sysctl.h>
#elif JUCE_WINDOWS
 #ifndef NOMINMAX
  #define NOMINMAX
 #endif
 #include <windows.h>
 #include <psapi.h>
#else
 #include <fstream>
 #include <string>
#endif

namespace bl
{

//==============================================================================
int DropoutCount::more (juce::AudioDeviceManager& dm)
{
    auto* device = dm.getCurrentAudioDevice();
    const int driver = device != nullptr ? device->getXRunCount() : -1;
    const bool now = driver >= 0;
    const int count = now ? driver : dm.getXRunCount();
    // A device that starts again counts from nothing.
    if (now != byDriver || count < counted)
        counted = 0;
    byDriver = now;
    return count - std::exchange (counted, count);
}

void LoadReader::countDropouts()  { dropouts += (juce::uint64) late.more (devices.deviceManager); }

std::optional<LoadReader::Reading> LoadReader::read (bool playing, double nowMs)
{
    if (! playing && ! wasPlaying)
        return {};
    if (playing && ! wasPlaying)
    {
        // What was lost while nothing played was never heard.
        const auto before = dropouts;
        countDropouts();
        dropouts = before;
        devices.restCPUStatistics();
    }
    else if (playing && nowMs - lastAt < 100.0)
        return {};
    else
        countDropouts();

    Reading r;
    r.playing = playing;
    r.dropouts = dropouts;
    if (playing && wasPlaying)
    {
        r.load = devices.getCpuUsage();
        const auto length = devices.getBlockSizeMs() / 1000.0;
        r.worst = length > 0 ? (float) (devices.getCPUStatistics().maximumSeconds / length) : 0.0f;
        devices.restCPUStatistics();
    }
    wasPlaying = playing;
    lastAt = nowMs;
    return r;
}

//==============================================================================
/** Short under a twelfth of it left: about 1.3 of 16 GB. */
static bool littleLeft (juce::uint64 left, juce::uint64 total) { return total > 0 && left < total / 12; }

#if JUCE_MAC
MemoryReading readMemory()
{
    MemoryReading m;
    // The footprint is what Activity Monitor shows and what the system goes
    // by. The resident size also counts what's shared and what was given
    // back but not yet taken.
    task_vm_info_data_t info {};
    mach_msg_type_number_t count = TASK_VM_INFO_COUNT;
    if (task_info (mach_task_self(), TASK_VM_INFO, reinterpret_cast<task_info_t> (&info), &count) == KERN_SUCCESS)
        m.used = (juce::uint64) info.phys_footprint;
    juce::uint64 total = 0;
    size_t size = sizeof (total);
    if (sysctlbyname ("hw.memsize", &total, &size, nullptr, 0) == 0)
        m.total = total;
    // Free memory says little on a Mac, which fills it on purpose. The
    // system's own word: 1 is fine, 2 a warning, 4 critical.
    int pressure = 1;
    size = sizeof (pressure);
    if (sysctlbyname ("kern.memorystatus_vm_pressure_level", &pressure, &size, nullptr, 0) == 0)
        m.isShort = pressure >= 2;
    return m;
}
#elif JUCE_WINDOWS
MemoryReading readMemory()
{
    MemoryReading m;
    PROCESS_MEMORY_COUNTERS_EX counters {};
    counters.cb = sizeof (counters);
    if (GetProcessMemoryInfo (GetCurrentProcess(), reinterpret_cast<PROCESS_MEMORY_COUNTERS*> (&counters), sizeof (counters)))
        m.used = (juce::uint64) counters.PrivateUsage;
    MEMORYSTATUSEX all {};
    all.dwLength = sizeof (all);
    if (GlobalMemoryStatusEx (&all))
    {
        m.total = (juce::uint64) all.ullTotalPhys;
        m.isShort = littleLeft (all.ullAvailPhys, all.ullTotalPhys);
    }
    return m;
}
#else
/** The number after `name` in one of Linux's lists, in bytes. */
static juce::uint64 kilobytesOf (const std::string& line, const char* name)
{
    const std::string start (name);
    if (line.compare (0, start.size(), start) != 0)
        return 0;
    return (juce::uint64) juce::String (line.substr (start.size())).trim().getLargeIntValue() * 1024;
}

MemoryReading readMemory()
{
    MemoryReading m;
    std::string line;
    // Its own pages, in memory or swapped out; not what it shares with
    // others (libraries) or what's only a copy of a file.
    for (std::ifstream status ("/proc/self/status"); std::getline (status, line);)
        for (auto* what : { "RssAnon:", "RssShmem:", "VmSwap:" })
            m.used += kilobytesOf (line, what);
    juce::uint64 left = 0;
    for (std::ifstream info ("/proc/meminfo"); std::getline (info, line);)
    {
        m.total += kilobytesOf (line, "MemTotal:");
        left += kilobytesOf (line, "MemAvailable:");
    }
    m.isShort = left > 0 && littleLeft (left, m.total);
    return m;
}
#endif

//==============================================================================
void MemoryWatch::watch (bool on)
{
    if (wanted.exchange (on) == on)
        return;
    if (on && ! isThreadRunning())
        startThread (juce::Thread::Priority::low);
    notify();
}

std::optional<MemoryReading> MemoryWatch::take()
{
    const juce::ScopedLock sl (lock);
    return std::exchange (newest, std::nullopt);
}

void MemoryWatch::run()
{
    while (! threadShouldExit())
    {
        if (wanted)
        {
            const auto now = readMemory();
            const juce::ScopedLock sl (lock);
            newest = now;
        }
        wait (wanted ? 1000 : -1);
    }
}

//==============================================================================
void AroundWatch::watch (const juce::File& folder, bool recording)
{
    {
        const juce::ScopedLock sl (lock);
        if (where == folder && often == recording)
            return;
        if (where != folder)
            newest.reset();
        where = folder;
        often = recording;
    }
    if (folder != juce::File() && ! isThreadRunning())
        startThread (juce::Thread::Priority::low);
    notify();
}

std::optional<AroundWatch::Reading> AroundWatch::take()
{
    const juce::ScopedLock sl (lock);
    return std::exchange (newest, std::nullopt);
}

AroundWatch::Reading AroundWatch::read (const juce::File& folder)
{
    Reading r;
    // Asked for one that's gone, JUCE answers for the drive it was on.
    if (folder.isDirectory())
        r.free = juce::jmax ((juce::int64) 0, folder.getBytesFreeOnVolume());
    r.refused = mayHear() == MayHear::refused;
    return r;
}

void AroundWatch::run()
{
    while (! threadShouldExit())
    {
        juce::File folder;
        {
            const juce::ScopedLock sl (lock);
            folder = where;
        }
        int pause = -1;
        if (folder != juce::File())
        {
            const auto now = read (folder);
            const juce::ScopedLock sl (lock);
            if (where == folder)
                newest = now;
            pause = often ? 2000 : 20000;
        }
        wait (pause);
    }
}

} // namespace bl
