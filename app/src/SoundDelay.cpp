// SPDX-License-Identifier: GPL-3.0-or-later
#include "SoundDelay.h"

#include <algorithm>
#include <vector>

#if JUCE_LINUX
 #include <alsa/asoundlib.h>
#endif

namespace bl
{

/** What WSL's bridge adds to the device's own, in ms. */
static constexpr double bridgeMs = 225.0;

SoundDelay::SoundDelay()
    : juce::Thread ("sound delay"), wsl (juce::File ("/proc/version").loadFileAsString().containsIgnoreCase ("microsoft")) {}

SoundDelay::~SoundDelay()
{
    // A block of silence and a look at the clock: never long.
    stopThread (4000);
}

void SoundDelay::follow (juce::AudioIODevice* d)
{
    // What JUCE calls the ways into a sound server; anything else is a card.
    juce::String to;
   #if JUCE_LINUX
    if (d != nullptr && d->getTypeName() == "ALSA")
        to = d->getName().containsIgnoreCase ("pulse") ? "pulse" : d->getName().containsIgnoreCase ("default") ? "default" : "";
   #endif
    const auto name = d != nullptr ? d->getName() : juce::String();
    const int r = d != nullptr ? juce::roundToInt (d->getCurrentSampleRate()) : 0;
    const int b = d != nullptr ? d->getCurrentBufferSizeSamples() : 0;
    if (name == device && to == server && r == rate && b == block)
        return;
    stopThread (4000);
    device = name;
    server = to;
    rate = r;
    block = b;
    measured = -1.0;
    if (server.isNotEmpty() && wsl)
        measured = bridgeMs + 1000.0 * d->getOutputLatencyInSamples() / juce::jmax (1, rate);
    else if (server.isNotEmpty() && rate > 0 && block > 0)
        startThread (juce::Thread::Priority::low);
}

SoundDelay::Found SoundDelay::get (juce::AudioIODevice& d) const
{
    Found f;
    const auto own = 1000.0 * d.getOutputLatencyInSamples() / juce::jmax (1.0, d.getCurrentSampleRate());
    f.outputMs = own;
    if (const auto all = measured.load(); all > own)
    {
        f.outputMs = all;
        f.heldMs = all - own;
        f.by = wsl ? "the bridge between Linux and Windows" : "the system's sound server";
    }
    return f;
}

#if JUCE_LINUX
/** Plays silence for about a second: the usual wait in ms, or -1 if there's
    no server to ask (yet). */
static double measure (const char* pcmName, int rate, int block, const juce::Thread& t)
{
    snd_pcm_t* pcm = nullptr;
    if (snd_pcm_open (&pcm, pcmName, SND_PCM_STREAM_PLAYBACK, 0) < 0)
        return -1.0;
    const std::unique_ptr<snd_pcm_t, int (*) (snd_pcm_t*)> closer (pcm, snd_pcm_close);
    // As JUCE opens it: four blocks.
    if (snd_pcm_set_params (pcm, SND_PCM_FORMAT_S32_LE, SND_PCM_ACCESS_RW_INTERLEAVED, 2, (unsigned) rate, 1,
                            (unsigned) (4.0e6 * block / rate)) < 0)
        return -1.0;
    const std::vector<juce::int32> silence ((size_t) block * 2, 0);
    std::vector<double> waits;
    const auto from = juce::Time::getMillisecondCounterHiRes();
    for (;;)
    {
        const auto passed = juce::Time::getMillisecondCounterHiRes() - from;
        if (t.threadShouldExit() || passed > 1300.0)
            break;
        if (const auto n = snd_pcm_writei (pcm, silence.data(), (snd_pcm_uframes_t) block); n < 0 && snd_pcm_recover (pcm, (int) n, 1) < 0)
            return -1.0;
        // The server settles first.
        snd_pcm_sframes_t wait = 0;
        if (passed > 500.0 && snd_pcm_delay (pcm, &wait) == 0 && wait > 0)
            waits.push_back (1000.0 * (double) wait / rate);
    }
    snd_pcm_drop (pcm);
    if (waits.empty())
        return -1.0;
    std::nth_element (waits.begin(), waits.begin() + (std::ptrdiff_t) (waits.size() / 2), waits.end());
    return waits[waits.size() / 2];
}
#endif

void SoundDelay::run()
{
   #if JUCE_LINUX
    // A server that has just been started refuses for some seconds.
    for (int tries = 0; tries < 8 && ! threadShouldExit(); ++tries)
    {
        if (const auto ms = measure (server.toRawUTF8(), rate, block, *this); ms >= 0)
        {
            measured = ms;
            return;
        }
        wait (2000);
    }
   #endif
}

} // namespace bl
